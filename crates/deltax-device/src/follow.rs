//! Follow: the robot goes after a target the caller keeps moving (the mouse dragged over
//! the workspace view), smoothly and close to real time.
//!
//! Like a hold-to-jog (safety rule 10) it is a dead-man: every target is a pulse, and the
//! follow stops queuing when the pulses stop (450 ms), after 30 s, when anything about the
//! cell changes, or when a move does not complete. Letting go (`follow_stop`) is the gentle
//! end: the robot slows down at the follow's acceleration and stops.
//!
//! The path is planned here, one short segment (≈ 0.1 s) at a time, and only one segment
//! is queued at once, so the robot is never more than a segment ahead of the caller. Each
//! segment changes the speed by at most the follow acceleration × its duration, and its
//! start speed is the previous segment's end speed: the speed has no steps the firmware
//! would turn into jerks (see [`Protocol::encode_follow_segment`]). The speed toward the
//! target is never more than the robot can still brake from before reaching it, so it
//! stops on the target without overshooting.

use crate::broker::{Dev, Ticket, Work};
use crate::shared::Shared;
use crate::tuning::{
    FOLLOW_ACCEL, FOLLOW_SEGMENT_SECONDS, JOG_FALLBACK_FEED, JOG_HEARTBEAT_MS, JOG_MAX_MS,
};
use deltax_contract::{
    CommandClass, CommandOrigin, CommandState, ConnectionState, DeviceState, Error, ErrorCode,
    FollowRequest, FollowSegment, FollowTarget, JogLease, LogDir, Result,
};
use parking_lot::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{watch, Notify};
use tokio::time::{timeout, Instant};

type V3 = [f64; 3];

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn scale(a: V3, k: f64) -> V3 {
    [a[0] * k, a[1] * k, a[2] * k]
}
fn norm(a: V3) -> f64 {
    (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt()
}

/// How the path is planned.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Planner {
    /// Duration of one segment (s).
    pub(crate) dt: f64,
    /// Top speed (mm/s).
    pub(crate) top: f64,
    /// Acceleration (mm/s²).
    pub(crate) accel: f64,
    /// Shortest move the firmware makes (mm).
    pub(crate) min_step: f64,
}

/// The next segment: where it ends and the velocity there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Step {
    pub(crate) to: V3,
    pub(crate) velocity: V3,
    pub(crate) start_speed: f64,
    pub(crate) end_speed: f64,
}

impl Planner {
    /// From `at` with velocity `v` toward `target`. `None`: nothing to do (the robot is on
    /// the target, or as close as the firmware's shortest move allows) — it is at rest.
    pub(crate) fn next(&self, at: V3, v: V3, target: V3) -> Option<Step> {
        let error = sub(target, at);
        let d = norm(error);
        let speed = norm(v);
        let dv_max = self.accel * self.dt;
        // Slow enough to stop where it is (its next segment would be too short anyway).
        let creeping = speed * self.dt / 2.0 < self.min_step;
        if d < self.min_step && creeping {
            return None;
        }
        // The end speed toward the target from which the robot can still stop on it, the
        // way this segment travels included: v₁² ≤ 2·a·(d − (v + v₁)·dt/2).
        let room = d - speed * self.dt / 2.0;
        let reachable = if room > 0.0 {
            ((dv_max * dv_max + 8.0 * self.accel * room).sqrt() - dv_max) / 2.0
        } else {
            0.0
        };
        let wanted = if d > 1e-9 {
            scale(error, self.top.min(reachable) / d)
        } else {
            [0.0; 3]
        };
        let mut dv = sub(wanted, v);
        let n = norm(dv);
        if n > dv_max {
            dv = scale(dv, dv_max / n);
        }
        let mut v1 = add(v, dv);
        // A turn back comes to rest first: the speed never flips inside one segment.
        let dot = v[0] * v1[0] + v[1] * v1[1] + v[2] * v1[2];
        if dot < 0.0 {
            v1 = [0.0; 3];
        }
        let travel = scale(add(v, v1), self.dt / 2.0);
        let length = norm(travel);
        let toward = travel[0] * error[0] + travel[1] * error[1] + travel[2] * error[2] > 0.0;
        // The last segment: it ends on the target, and the robot comes to rest there.
        if toward && length >= d - self.min_step && norm(v1) <= dv_max / 2.0 {
            if d < self.min_step {
                return None;
            }
            return Some(Step {
                to: target,
                velocity: [0.0; 3],
                start_speed: speed,
                end_speed: 0.0,
            });
        }
        if length < self.min_step {
            if norm(v1) < 1e-9 {
                // Comes to rest within less than the shortest move: rest here, then go on
                // from rest.
                return self.next(at, [0.0; 3], target).map(|step| Step {
                    start_speed: speed,
                    ..step
                });
            }
            // Too short for the firmware: the shortest move, the same way.
            let stretched = scale(travel, self.min_step / length.max(1e-9));
            return Some(Step {
                to: add(at, stretched),
                velocity: v1,
                start_speed: speed,
                end_speed: norm(v1),
            });
        }
        Some(Step {
            to: add(at, travel),
            velocity: v1,
            start_speed: speed,
            end_speed: norm(v1),
        })
    }
}

/// One active follow.
pub(crate) struct Follow {
    pub(crate) id: u64,
    pub(crate) device: String,
    last_pulse: Mutex<Instant>,
    target: Mutex<V3>,
    /// A new target came.
    moved: Notify,
    /// Let go: slow down and stop.
    released: AtomicBool,
    /// Set once: no further move is queued.
    ended: AtomicBool,
    stop: Notify,
    finished: watch::Sender<bool>,
}

impl Follow {
    pub(crate) fn end(&self) {
        self.ended.store(true, Ordering::SeqCst);
        self.stop.notify_one();
    }

    fn expired(&self, now: Instant) -> bool {
        now.duration_since(*self.last_pulse.lock()) > Duration::from_millis(JOG_HEARTBEAT_MS)
    }

    async fn heartbeat_lost(&self) {
        loop {
            let deadline = *self.last_pulse.lock() + Duration::from_millis(JOG_HEARTBEAT_MS);
            if Instant::now() > deadline {
                return;
            }
            tokio::time::sleep_until(deadline + Duration::from_millis(1)).await;
        }
    }
}

/// Wait for every line of one segment. `false` when one did not complete.
async fn segment_done(tickets: &mut Vec<Ticket>) -> bool {
    while let Some(ticket) = tickets.first_mut() {
        let done = match ticket.done.as_mut() {
            Some(done) => matches!(done.await, Ok(record) if record.state == CommandState::Done),
            None => false,
        };
        tickets.remove(0);
        if !done {
            return false;
        }
    }
    true
}

fn finite(t: &FollowTarget) -> bool {
    t.x.is_finite() && t.y.is_finite() && t.z.is_finite()
}

impl Shared {
    pub(crate) async fn follow_start(
        &self,
        request: FollowRequest,
        origin: CommandOrigin,
    ) -> Result<JogLease> {
        if let Some(feed) = request.feed {
            if !feed.is_finite() || feed <= 0.0 {
                return Err(Error::invalid("the follow speed must be a positive number"));
            }
        }
        let shared = self
            .arc()
            .ok_or_else(|| Error::internal("the device manager is gone"))?;
        let dev = self.find(&request.device)?;
        // One hold or follow per device: a new one replaces the old one.
        self.end_holds(Some(&request.device));

        let turn = dev.action_turn().await?;
        let start = dev.core.lock().state.clone();
        let robot = start
            .robot
            .as_ref()
            .filter(|r| r.position_trusted && r.absolute && r.tracking.is_none());
        let Some(at) = robot.and_then(|r| r.position) else {
            return Err(Error::new(
                ErrorCode::NotHomed,
                format!(
                    "{} must be homed and at a known position to follow the mouse",
                    request.device
                ),
            ));
        };
        let at = [at.x, at.y, at.z];
        let planner = self.follow_planner(&dev, &request);

        let mut cell_changes = self.cell_epoch.subscribe();
        cell_changes.borrow_and_update();
        // Refused like any motion of this origin before a lease is given (every segment is
        // admitted again when it is queued).
        self.cell.lock().admit(&origin, CommandClass::Motion)?;
        {
            let core = dev.core.lock();
            if core.connection != ConnectionState::Connected {
                return Err(Error::new(
                    ErrorCode::NotConnected,
                    format!("{} is not connected", request.device),
                ));
            }
            if let Some(reason) = &core.quarantine {
                return Err(Error::new(
                    ErrorCode::Quarantined,
                    format!(
                        "{} is quarantined ({reason}): reconnect it first",
                        request.device
                    ),
                ));
            }
        }

        let (finished, _) = watch::channel(false);
        let follow = {
            let mut table = self.jogs.lock();
            table.next_id += 1;
            let follow = Arc::new(Follow {
                id: table.next_id,
                device: request.device.clone(),
                last_pulse: Mutex::new(Instant::now()),
                target: Mutex::new(at),
                moved: Notify::new(),
                released: AtomicBool::new(false),
                ended: AtomicBool::new(false),
                stop: Notify::new(),
                finished,
            });
            table.follows.insert(follow.id, follow.clone());
            follow
        };
        let lease = JogLease {
            id: follow.id,
            device: request.device.clone(),
            heartbeat_ms: JOG_HEARTBEAT_MS,
            max_ms: JOG_MAX_MS,
        };
        self.log(
            Some(&request.device),
            LogDir::Info,
            &format!(
                "follow started: up to {} mm/s, {} mm/s²",
                planner.top, planner.accel
            ),
            Some(&origin),
            None,
        );
        self.rt.spawn(run_follow(
            shared,
            dev,
            follow,
            planner,
            origin,
            at,
            cell_changes,
            start,
            turn,
        ));
        Ok(lease)
    }

    fn follow_planner(&self, dev: &Arc<Dev>, request: &FollowRequest) -> Planner {
        let usable = |v: &f64| v.is_finite() && *v > 0.0;
        let core = dev.core.lock();
        let caps = core
            .live
            .as_ref()
            .and_then(|live| live.protocol.info().motion.clone());
        let known = core.state.robot.as_ref().and_then(|r| r.motion.feed);
        let mut top = request
            .feed
            .or(known)
            .or(caps.as_ref().and_then(|c| c.cautious.feed))
            .filter(usable)
            .unwrap_or(JOG_FALLBACK_FEED);
        if let Some(max) = caps.as_ref().and_then(|c| c.max.feed).filter(usable) {
            top = top.min(max);
        }
        if let Some(cap) = self.safety.read().speed_cap() {
            top = top.min(cap);
        }
        let min_step = caps
            .as_ref()
            .map(|c| c.min_step)
            .filter(usable)
            .unwrap_or(0.1);
        Planner {
            dt: FOLLOW_SEGMENT_SECONDS,
            top,
            accel: FOLLOW_ACCEL,
            min_step,
        }
    }

    /// A new target, also the heartbeat. `notFound` when the follow has ended.
    pub(crate) fn follow_target(&self, lease: u64, target: FollowTarget) -> Result<()> {
        if !finite(&target) {
            return Err(Error::invalid("the follow target must be numbers"));
        }
        let follow = self.jogs.lock().follows.get(&lease).cloned();
        let now = Instant::now();
        let Some(follow) = follow else {
            return Err(Error::not_found(format!("follow lease {lease}")));
        };
        if follow.ended.load(Ordering::SeqCst)
            || follow.released.load(Ordering::SeqCst)
            || follow.expired(now)
        {
            follow.end();
            return Err(Error::not_found(format!("follow lease {lease}")));
        }
        let clamped = self.follow_clamped(&follow.device, target);
        *follow.last_pulse.lock() = now;
        *follow.target.lock() = [clamped.x, clamped.y, clamped.z];
        follow.moved.notify_one();
        Ok(())
    }

    fn follow_clamped(&self, device: &str, target: FollowTarget) -> FollowTarget {
        let Ok(dev) = self.find(device) else {
            return target;
        };
        let core = dev.core.lock();
        match core.live.as_ref() {
            Some(live) => live.protocol.follow_clamp(target, &core.config.options),
            None => target,
        }
    }

    /// Let go: the robot slows down and stops. Waits (briefly) until it has. Unknown and
    /// ended leases are fine.
    pub(crate) async fn follow_stop(&self, lease: u64) {
        let follow = self.jogs.lock().follows.get(&lease).cloned();
        let Some(follow) = follow else {
            return;
        };
        follow.released.store(true, Ordering::SeqCst);
        follow.moved.notify_one();
        let mut finished = follow.finished.subscribe();
        let _ = timeout(
            Duration::from_millis(1_500),
            finished.wait_for(|done| *done),
        )
        .await;
    }
}

#[allow(clippy::too_many_arguments)]
async fn run_follow(
    shared: Arc<Shared>,
    dev: Arc<Dev>,
    follow: Arc<Follow>,
    planner: Planner,
    origin: CommandOrigin,
    mut at: V3,
    mut cell_changes: watch::Receiver<u64>,
    start: DeviceState,
    _turn: tokio::sync::OwnedMutexGuard<()>,
) {
    let max_at = Instant::now() + Duration::from_millis(JOG_MAX_MS);
    let mut v: V3 = [0.0; 3];
    let mut tickets: Vec<Ticket> = Vec::new();
    let mut group = 0;
    let mut segments = 0u64;
    let reason: String = loop {
        let busy = !tickets.is_empty();
        let step: std::result::Result<(), &str> = tokio::select! {
            biased;
            _ = follow.stop.notified() => Err("stopped"),
            _ = cell_changes.changed() => Err("the cell changed"),
            _ = tokio::time::sleep_until(max_at) => Err("the 30 s limit of one follow was reached"),
            _ = follow.heartbeat_lost(), if !follow.released.load(Ordering::SeqCst) => {
                Err("the heartbeat was late")
            }
            done = segment_done(&mut tickets), if busy => {
                if done { Ok(()) } else { Err("a move did not complete") }
            }
            _ = follow.moved.notified(), if !busy => Ok(()),
        };
        if let Err(reason) = step {
            shared.cancel_group_if_unstarted(&dev, group, "cancelled: the follow ended");
            break reason.to_string();
        }
        if follow.ended.load(Ordering::SeqCst) {
            break "stopped".to_string();
        }
        let released = follow.released.load(Ordering::SeqCst);
        // Let go: brake along the way the robot is going, to where it can stop.
        let target = if released {
            let speed = norm(v);
            if speed < 1e-9 {
                break "released".to_string();
            }
            add(at, scale(v, speed / (2.0 * planner.accel)))
        } else {
            *follow.target.lock()
        };
        let Some(next) = planner.next(at, v, target) else {
            v = [0.0; 3];
            if released {
                break "released".to_string();
            }
            continue;
        };
        let segment = FollowSegment {
            x: next.to[0],
            y: next.to[1],
            z: next.to[2],
            start_speed: next.start_speed,
            end_speed: next.end_speed,
            top_speed: planner.top,
        };
        group = shared.new_group();
        match shared.enqueue(
            &follow.device,
            Work::FollowSegment(&segment),
            &origin,
            true,
            Some(group),
        ) {
            Ok((_, queued)) if !queued.is_empty() => {
                tickets = queued;
                at = next.to;
                v = next.velocity;
                segments += 1;
            }
            Ok(_) => break "the device has no follow move".to_string(),
            Err(e) => break e.message,
        }
    };
    follow.ended.store(true, Ordering::SeqCst);
    shared.jogs.lock().follows.remove(&follow.id);
    for ticket in &mut tickets {
        if let Some(done) = ticket.done.as_mut() {
            let _ = done.await;
        }
    }
    match shared.enqueue(&follow.device, Work::HoldEnd(&start), &origin, true, None) {
        Ok((_, end)) => {
            for ticket in end {
                let _ = ticket.wait().await;
            }
        }
        Err(e) => {
            tracing::debug!(device = %follow.device, error = %e.message, "follow end not sent")
        }
    }
    shared.log(
        Some(&follow.device),
        LogDir::Info,
        &format!("follow ended after {segments} segments: {reason}"),
        Some(&origin),
        None,
    );
    follow.finished.send_replace(true);
}

#[cfg(test)]
mod tests {
    use super::*;

    const P: Planner = Planner {
        dt: 0.1,
        top: 100.0,
        accel: 400.0,
        min_step: 0.2,
    };

    /// Run the planner to rest; the speeds of every segment.
    fn run(from: V3, target: V3) -> Vec<Step> {
        let (mut at, mut v) = (from, [0.0; 3]);
        let mut steps = Vec::new();
        while let Some(s) = P.next(at, v, target) {
            at = s.to;
            v = s.velocity;
            steps.push(s);
            assert!(steps.len() < 1000, "never arrives");
        }
        steps
    }

    #[test]
    fn it_arrives_on_the_target_without_overshoot_or_speed_steps() {
        let steps = run([0.0, 0.0, -300.0], [120.0, 0.0, -300.0]);
        let last = steps.last().unwrap();
        assert_eq!(last.to, [120.0, 0.0, -300.0]);
        assert_eq!(last.end_speed, 0.0);
        let mut prev_end = 0.0;
        for s in &steps {
            assert!(s.to[0] <= 120.0 + 1e-9, "overshoot to {}", s.to[0]);
            assert!(s.end_speed <= 100.0 + 1e-9);
            // Each segment starts at the speed the one before ended at…
            assert!((s.start_speed - prev_end).abs() < 1e-9);
            // …and changes it by at most a·dt.
            assert!((s.end_speed - s.start_speed).abs() <= 40.0 + 1e-9);
            prev_end = s.end_speed;
        }
        // Cruises at the top speed in the middle.
        assert!(steps.iter().any(|s| (s.end_speed - 100.0).abs() < 1e-9));
    }

    #[test]
    fn a_near_target_is_one_short_move_and_a_tiny_one_none() {
        let steps = run([0.0; 3], [0.5, 0.0, 0.0]);
        assert_eq!(steps.len(), 1);
        assert_eq!(steps[0].to, [0.5, 0.0, 0.0]);
        assert!(P.next([0.0; 3], [0.0; 3], [0.1, 0.0, 0.0]).is_none());
    }

    #[test]
    fn a_turn_back_slows_down_through_zero_without_a_jump() {
        // Going +X at full speed, the target jumps behind.
        let (mut at, mut v) = ([0.0, 0.0, -300.0], [100.0, 0.0, 0.0]);
        let target = [-50.0, 0.0, -300.0];
        let mut prev = 100.0;
        let mut max_x: f64 = 0.0;
        for _ in 0..200 {
            let Some(s) = P.next(at, v, target) else {
                break;
            };
            assert!((s.start_speed - prev).abs() < 1e-9);
            assert!(norm(sub(s.velocity, v)) <= 40.0 + 1e-6, "velocity jump");
            at = s.to;
            v = s.velocity;
            prev = s.end_speed;
            max_x = max_x.max(at[0]);
        }
        assert_eq!(at, target);
        // It ran on for about v²/2a = 12.5 mm before turning.
        assert!(max_x > 10.0 && max_x < 20.0, "turned at {max_x}");
    }
}
