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
//!
//! On a robot that turns its tool (a six-axis arm) a target may also give the tool's
//! direction. The turn is planned the same way, in degrees, about the tool's own axes: from
//! the direction it has to the one asked, at most [`FOLLOW_TURN_TOP`] and changing its speed
//! by at most [`FOLLOW_TURN_ACCEL`]. A segment carries both; its speeds are the larger of
//! the move's (mm/s) and the turn's (degrees/s), as the arm counts a turn's degrees as mm.

use crate::broker::{Dev, Ticket, Work};
use crate::shared::Shared;
use crate::tuning::{
    FOLLOW_ACCEL, FOLLOW_SEGMENT_SECONDS, FOLLOW_TURN_ACCEL, FOLLOW_TURN_MIN, FOLLOW_TURN_TOP,
    JOG_FALLBACK_FEED, JOG_HEARTBEAT_MS, JOG_MAX_MS,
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

/// A rotation: its rows, in the robot's base frame.
type Rot = [[f64; 3]; 3];

fn mul(a: &Rot, b: &Rot) -> Rot {
    let mut out = [[0.0; 3]; 3];
    for (i, row) in out.iter_mut().enumerate() {
        for (j, cell) in row.iter_mut().enumerate() {
            *cell = (0..3).map(|k| a[i][k] * b[k][j]).sum();
        }
    }
    out
}

fn transpose(a: &Rot) -> Rot {
    [0, 1, 2].map(|i| [a[0][i], a[1][i], a[2][i]])
}

/// `R = Rz(V) · Ry(U) · Rx(W)` of `[W, U, V]` in degrees (the arm's convention).
fn rot_of(turn: V3) -> Rot {
    let (sw, cw) = turn[0].to_radians().sin_cos();
    let (su, cu) = turn[1].to_radians().sin_cos();
    let (sv, cv) = turn[2].to_radians().sin_cos();
    [
        [cv * cu, cv * su * sw - sv * cw, cv * su * cw + sv * sw],
        [sv * cu, sv * su * sw + cv * cw, sv * su * cw - cv * sw],
        [-su, cu * sw, cu * cw],
    ]
}

/// `[W, U, V]` in degrees of a rotation, `U` within ±90, `W` and `V` the nearest to `near`
/// (a turn past half a turn goes on, 181 rather than −179: never the long way round).
fn turn_of(r: &Rot, near: V3) -> V3 {
    let u = (-r[2][0]).atan2(r[2][1].hypot(r[2][2])).to_degrees();
    let w = r[2][1].atan2(r[2][2]).to_degrees();
    let v = r[1][0].atan2(r[0][0]).to_degrees();
    let unwrap = |a: f64, near: f64| a + 360.0 * ((near - a) / 360.0).round();
    [unwrap(w, near[0]), u, unwrap(v, near[2])]
}

/// The rotation of a rotation vector (degrees; its length is the angle).
fn exp(k: V3) -> Rot {
    let angle = norm(k).to_radians();
    if angle < 1e-12 {
        return [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    }
    let [x, y, z] = scale(k, 1.0 / norm(k));
    let (s, c) = angle.sin_cos();
    let t = 1.0 - c;
    [
        [t * x * x + c, t * x * y - s * z, t * x * z + s * y],
        [t * x * y + s * z, t * y * y + c, t * y * z - s * x],
        [t * x * z - s * y, t * y * z + s * x, t * z * z + c],
    ]
}

/// The rotation vector (degrees) of a rotation.
fn log(r: &Rot) -> V3 {
    let cos = ((r[0][0] + r[1][1] + r[2][2] - 1.0) / 2.0).clamp(-1.0, 1.0);
    let angle = cos.acos();
    if angle < 1e-9 {
        return [0.0; 3];
    }
    let axis = if std::f64::consts::PI - angle < 1e-6 {
        // Half a turn: the column of `R + I` with the largest length.
        let k = (0..3)
            .max_by(|&a, &b| r[a][a].total_cmp(&r[b][b]))
            .unwrap_or(0);
        [0, 1, 2].map(|i| r[i][k] + if i == k { 1.0 } else { 0.0 })
    } else {
        [r[2][1] - r[1][2], r[0][2] - r[2][0], r[1][0] - r[0][1]]
    };
    scale(axis, angle.to_degrees() / norm(axis))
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
    /// Who started it: its caller is asked again at every target.
    pub(crate) origin: CommandOrigin,
    last_pulse: Mutex<Instant>,
    target: Mutex<V3>,
    /// The tool's direction asked for; `None` on a robot that does not turn its tool.
    turn: Mutex<Option<Rot>>,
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
    t.x.is_finite()
        && t.y.is_finite()
        && t.z.is_finite()
        && t.turn.is_none_or(|w| w.iter().all(|v| v.is_finite()))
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
        let turn_at = match (at.w, at.u, at.v) {
            (Some(w), Some(u), Some(v)) => Some([w, u, v]),
            _ => None,
        };
        let at = [at.x, at.y, at.z];
        let planner = self.follow_planner(&dev, &request);
        let turner = Planner {
            dt: planner.dt,
            top: FOLLOW_TURN_TOP.min(planner.top),
            accel: FOLLOW_TURN_ACCEL,
            min_step: FOLLOW_TURN_MIN,
        };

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
                origin: origin.clone(),
                last_pulse: Mutex::new(Instant::now()),
                target: Mutex::new(at),
                turn: Mutex::new(turn_at.map(rot_of)),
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
            &match turn_at {
                Some(_) => format!(
                    "follow started: up to {} mm/s, {} mm/s²; the tool turns up to {} °/s",
                    planner.top, planner.accel, turner.top
                ),
                None => format!(
                    "follow started: up to {} mm/s, {} mm/s²",
                    planner.top, planner.accel
                ),
            },
            Some(&origin),
            None,
        );
        self.rt.spawn(run_follow(
            shared,
            dev,
            follow,
            planner,
            turner,
            origin,
            (at, turn_at),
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

    /// Who started a follow that is still known.
    pub(crate) fn follow_origin(&self, lease: u64) -> Option<CommandOrigin> {
        self.jogs
            .lock()
            .follows
            .get(&lease)
            .map(|follow| follow.origin.clone())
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
        if let Some(turn) = target.turn {
            let mut asked = follow.turn.lock();
            if asked.is_none() {
                return Err(Error::invalid(format!(
                    "{} does not turn its tool: follow a position only",
                    follow.device
                )));
            }
            *asked = Some(rot_of(turn));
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
    turner: Planner,
    origin: CommandOrigin,
    (mut at, mut sent_turn): (V3, Option<V3>),
    mut cell_changes: watch::Receiver<u64>,
    start: DeviceState,
    _turn: tokio::sync::OwnedMutexGuard<()>,
) {
    let max_at = Instant::now() + Duration::from_millis(JOG_MAX_MS);
    let mut v: V3 = [0.0; 3];
    // The tool's direction and its turning speed (degrees/s about the tool's own axes).
    let mut turn_at: Option<Rot> = sent_turn.map(rot_of);
    let mut w: V3 = [0.0; 3];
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
        // Let go: brake along the way the robot is going (and turning), to where it can stop.
        let (target, turn_error) = if released {
            let (speed, turning) = (norm(v), norm(w));
            if speed < 1e-9 && turning < 1e-9 {
                break "released".to_string();
            }
            (
                add(at, scale(v, speed / (2.0 * planner.accel))),
                scale(w, turning / (2.0 * turner.accel)),
            )
        } else {
            let error = match (turn_at, *follow.turn.lock()) {
                (Some(now), Some(asked)) => log(&mul(&transpose(&now), &asked)),
                _ => [0.0; 3],
            };
            (*follow.target.lock(), error)
        };
        let next = planner.next(at, v, target);
        let turned = turn_at.and_then(|_| turner.next([0.0; 3], w, turn_error));
        if next.is_none() {
            v = [0.0; 3];
        }
        if turned.is_none() {
            w = [0.0; 3];
        }
        if next.is_none() && turned.is_none() {
            if released {
                break "released".to_string();
            }
            continue;
        }
        let speeds =
            |step: &Option<Step>| step.map_or((0.0, 0.0), |s| (s.start_speed, s.end_speed));
        let (move_speeds, turn_speeds) = (speeds(&next), speeds(&turned));
        let to = next.map_or(at, |s| s.to);
        let new_turn = match (turn_at, turned) {
            (Some(now), Some(step)) => Some(mul(&now, &exp(step.to))),
            _ => None,
        };
        let turn_words = new_turn.map(|r| turn_of(&r, sent_turn.unwrap_or([0.0; 3])));
        let segment = FollowSegment {
            x: to[0],
            y: to[1],
            z: to[2],
            start_speed: move_speeds.0.max(turn_speeds.0),
            end_speed: move_speeds.1.max(turn_speeds.1),
            top_speed: planner.top.max(turner.top),
            turn: turn_words,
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
                at = to;
                if let Some(step) = next {
                    v = step.velocity;
                }
                if let (Some(r), Some(step)) = (new_turn, turned) {
                    turn_at = Some(r);
                    w = step.velocity;
                    sent_turn = turn_words;
                }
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
    fn a_turn_goes_through_its_rotation_vector_and_never_the_long_way() {
        let a = rot_of([180.0, 0.0, 0.0]);
        let b = rot_of([-170.0, 5.0, 30.0]);
        let k = log(&mul(&transpose(&a), &b));
        // About 31.6° in all, not a turn of 350.
        assert!(norm(k) < 35.0, "{k:?}");
        let back = mul(&a, &exp(k));
        let turn = turn_of(&back, [180.0, 0.0, 0.0]);
        assert!((turn[0] - 190.0).abs() < 1e-6, "{turn:?}");
        assert!((turn[1] - 5.0).abs() < 1e-6 && (turn[2] - 30.0).abs() < 1e-6);
        // Near −180 it stays there.
        let turn = turn_of(&rot_of([-179.0, 0.0, 0.0]), [-178.0, 0.0, 0.0]);
        assert!((turn[0] + 179.0).abs() < 1e-6, "{turn:?}");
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
