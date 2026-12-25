//! Hold-to-jog (safety rule 10): the machine moves only while the caller keeps pulsing.
//!
//! A hold is a task that queues one short relative move at a time (`DeviceAction::Jog`,
//! through the normal broker and its admission) and queues the next one only when the
//! previous one completed. It stops queuing as soon as
//! - the heartbeat is late (more than 450 ms since the last pulse),
//! - the button is released (`jog_stop`),
//! - the hold is 30 s old,
//! - a move is refused, rejected, times out or is cancelled,
//! - anything about the cell changes (a program starts, a stop, a fault).
//!
//! No stop command is needed: a segment lasts about 0.1 s at the jog feed, and at most one
//! segment is on the wire, so the machine comes to rest right after the last one.
//!
//! A device whose firmware jogs by itself while a heartbeat comes (Elbot) gets that jog
//! instead: one start line, a heartbeat as often as the profile asks while the caller keeps
//! pulsing, and a stop line when anything above ends the hold. The firmware also stops on
//! its own soon after the last heartbeat, so a lost app stops the arm too.

use crate::broker::{Dev, Ticket, Work};
use crate::shared::Shared;
use crate::tuning::{
    FIRMWARE_JOG_LOOK_MS, JOG_FALLBACK_FEED, JOG_HEARTBEAT_MS, JOG_MAX_MS, JOG_SEGMENT_MAX_MM,
    JOG_SEGMENT_SECONDS, JOINT_JOG_DEG_S,
};
use deltax_contract::{
    CommandOrigin, CommandState, DeviceAction, DeviceId, DeviceState, Error, ErrorCode,
    FirmwareJog, JogHoldRequest, JogLease, LogDir, Position, Result,
};
use parking_lot::Mutex;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{watch, Notify};
use tokio::time::{timeout, Instant};

/// Last successful position and angle query on this firmware hold.
#[derive(Clone, Copy)]
pub struct JogReadout {
    pub position: Position,
    pub joints: Option<[f64; 6]>,
    pub sampled: Instant,
}

/// One active hold.
pub(crate) struct JogHold {
    id: u64,
    device: DeviceId,
    last_pulse: Mutex<Instant>,
    readout: Mutex<Option<JogReadout>>,
    /// Set once: no further move is queued.
    ended: AtomicBool,
    stop: Notify,
    /// `true` when the task is gone.
    finished: watch::Sender<bool>,
}

/// Holds and follows; their leases share one numbering.
#[derive(Default)]
pub(crate) struct JogTable {
    pub(crate) next_id: u64,
    holds: HashMap<u64, Arc<JogHold>>,
    /// Holds the robot ended by itself, and why: the next pulse of one says so.
    ended_by_robot: HashMap<u64, Error>,
    pub(crate) follows: HashMap<u64, Arc<crate::follow::Follow>>,
}

impl JogTable {
    pub(crate) fn any(&self) -> bool {
        !self.holds.is_empty() || !self.follows.is_empty()
    }
}

impl crate::DeviceManager {
    /// A quiet sample between two segments is still part of a hold or follow.
    pub fn has_motion_lease(&self, device: &str) -> bool {
        let table = self.shared.jogs.lock();
        table.holds.values().any(|h| h.device == device)
            || table.follows.values().any(|f| f.device == device)
    }
}

impl JogHold {
    fn end(&self) {
        self.ended.store(true, Ordering::SeqCst);
        self.stop.notify_one();
    }

    fn expired(&self, now: Instant) -> bool {
        now.duration_since(*self.last_pulse.lock()) > Duration::from_millis(JOG_HEARTBEAT_MS)
    }

    /// Resolves when the heartbeat is late.
    async fn heartbeat_lost(&self) {
        loop {
            let deadline = *self.last_pulse.lock() + Duration::from_millis(JOG_HEARTBEAT_MS);
            if Instant::now() > deadline {
                return;
            }
            // One tick past the deadline: a pulse exactly on time still counts.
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

impl Shared {
    pub(crate) async fn jog_start(
        &self,
        request: JogHoldRequest,
        origin: CommandOrigin,
    ) -> Result<JogLease> {
        if request.direction != 1 && request.direction != -1 {
            return Err(Error::invalid("jog direction must be +1 or -1"));
        }
        if let Some(feed) = request.feed {
            if !feed.is_finite() || feed <= 0.0 {
                return Err(Error::invalid("jog feed must be a positive number"));
            }
        }
        let shared = self
            .arc()
            .ok_or_else(|| Error::internal("the device manager is gone"))?;
        let dev = self.find(&request.device)?;
        // One hold per device: a new one replaces the old one.
        self.end_holds(Some(&request.device));

        // The hold keeps the turn of typed actions until it ends: a step or a Go to asked
        // meanwhile is worked out after its last segment (see `Dev::actions`).
        let turn = dev.action_turn().await?;
        // What the hold's end puts back (the working speed its segments set).
        let start = dev.core.lock().state.clone();

        // Subscribe before the first move is admitted, so that no cell change is missed.
        let mut cell_changes = self.cell_epoch.subscribe();
        cell_changes.borrow_and_update();

        let firmware_beat = dev
            .core
            .lock()
            .live
            .as_ref()
            .and_then(|live| live.protocol.firmware_jog_heartbeat_ms());
        if let Some(every_ms) = firmware_beat {
            return self
                .firmware_jog_start(shared, dev, request, origin, every_ms, cell_changes, turn)
                .await;
        }
        if request.joint.is_some() {
            return Err(Error::unsupported(format!(
                "{} does not jog its joints",
                request.device
            )));
        }
        if request.tool_frame {
            return Err(Error::unsupported(format!(
                "{} does not jog in its tool's frame",
                request.device
            )));
        }

        let distance = self.jog_segment(&dev, &request) * f64::from(request.direction);
        let action = DeviceAction::Jog {
            axis: request.axis,
            distance,
            feed: request.feed,
        };
        // Admitted like any motion of this origin: `cellAuto`, `notHomed`, `quarantined`…
        let group = self.new_group();
        let (_, tickets) = self.enqueue(
            &request.device,
            Work::HoldSegment(&action),
            &origin,
            true,
            Some(group),
        )?;
        if tickets.is_empty() {
            return Err(Error::unsupported(format!(
                "{} has no jog move for this axis",
                request.device
            )));
        }

        let (finished, _) = watch::channel(false);
        let hold = {
            let mut table = self.jogs.lock();
            table.next_id += 1;
            let hold = Arc::new(JogHold {
                id: table.next_id,
                device: request.device.clone(),
                last_pulse: Mutex::new(Instant::now()),
                readout: Mutex::new(None),
                ended: AtomicBool::new(false),
                stop: Notify::new(),
                finished,
            });
            table.holds.insert(hold.id, hold.clone());
            hold
        };
        let lease = JogLease {
            id: hold.id,
            device: request.device.clone(),
            heartbeat_ms: JOG_HEARTBEAT_MS,
            max_ms: JOG_MAX_MS,
        };
        self.log(
            Some(&request.device),
            LogDir::Info,
            &format!(
                "hold-to-jog started: {:?}{} in steps of {} mm",
                request.axis,
                if request.direction > 0 { "+" } else { "-" },
                distance.abs()
            ),
            Some(&origin),
            None,
        );
        self.rt.spawn(run_hold(
            shared,
            dev,
            hold,
            action,
            origin,
            tickets,
            group,
            cell_changes,
            start,
            turn,
        ));
        Ok(lease)
    }

    /// Start the firmware's jog: wait for it to start, then keep it going from a task.
    #[allow(clippy::too_many_arguments)]
    async fn firmware_jog_start(
        &self,
        shared: Arc<Shared>,
        dev: Arc<Dev>,
        request: JogHoldRequest,
        origin: CommandOrigin,
        every_ms: u64,
        cell_changes: watch::Receiver<u64>,
        turn: tokio::sync::OwnedMutexGuard<()>,
    ) -> Result<JogLease> {
        // The jog speed is the one a segment would move at (mm/s, or degrees/s about W U V);
        // the protocol keeps it within the firmware's limits and the speed cap.
        let (start, speed) = match request.joint {
            // A joint turns at the caller's speed (degrees/s), else slowly.
            Some(joint) => {
                let speed = request.feed.unwrap_or(JOINT_JOG_DEG_S) * f64::from(request.direction);
                (FirmwareJog::Joint { joint, speed }, speed)
            }
            None => {
                let speed = self.jog_feed(&dev, &request) * f64::from(request.direction);
                let axis = request.axis;
                let step = if request.tool_frame {
                    FirmwareJog::Tool { axis, speed }
                } else {
                    FirmwareJog::Start { axis, speed }
                };
                (step, speed)
            }
        };
        let (_, tickets) = self.enqueue(
            &request.device,
            Work::FirmwareJog(start),
            &origin,
            true,
            None,
        )?;
        for ticket in tickets {
            let record = ticket.wait().await?;
            if record.state != CommandState::Done {
                return Err(record.error.unwrap_or_else(|| {
                    Error::internal(format!("{} did not start its jog", request.device))
                }));
            }
        }
        let (finished, _) = watch::channel(false);
        let hold = {
            let mut table = self.jogs.lock();
            table.next_id += 1;
            let hold = Arc::new(JogHold {
                id: table.next_id,
                device: request.device.clone(),
                last_pulse: Mutex::new(Instant::now()),
                readout: Mutex::new(None),
                ended: AtomicBool::new(false),
                stop: Notify::new(),
                finished,
            });
            table.holds.insert(hold.id, hold.clone());
            hold
        };
        let lease = JogLease {
            id: hold.id,
            device: request.device.clone(),
            heartbeat_ms: JOG_HEARTBEAT_MS,
            max_ms: JOG_MAX_MS,
        };
        self.log(
            Some(&request.device),
            LogDir::Info,
            &format!(
                "hold-to-jog started: {}{} with the firmware's jog at {}",
                request
                    .joint
                    .map_or_else(|| format!("{:?}", request.axis), |j| format!("J{j}")),
                if request.direction > 0 { "+" } else { "-" },
                speed.abs()
            ),
            Some(&origin),
            None,
        );
        self.rt.spawn(run_firmware_hold(
            shared,
            dev.clone(),
            hold,
            origin,
            every_ms,
            cell_changes,
            turn,
        ));
        let _ = dev;
        Ok(lease)
    }

    /// The speed of a jog: the caller's, the robot's working speed, the cautious or default
    /// speed of its profile, in that order.
    fn jog_feed(&self, dev: &Arc<Dev>, request: &JogHoldRequest) -> f64 {
        let usable = |v: &f64| v.is_finite() && *v > 0.0;
        let core = dev.core.lock();
        let caps = core
            .live
            .as_ref()
            .and_then(|live| live.protocol.info().motion.clone());
        let known = core.state.robot.as_ref().and_then(|r| r.motion.feed);
        request
            .feed
            .or(known)
            .or(caps.as_ref().and_then(|c| c.cautious.feed))
            .or(caps.as_ref().and_then(|c| c.default.feed))
            .filter(usable)
            .unwrap_or(JOG_FALLBACK_FEED)
    }

    /// Length of one jog segment (mm): about [`JOG_SEGMENT_SECONDS`] of travel at the jog
    /// feed, never below the smallest move the firmware executes.
    fn jog_segment(&self, dev: &Arc<Dev>, request: &JogHoldRequest) -> f64 {
        let usable = |v: &f64| v.is_finite() && *v > 0.0;
        let feed = self.jog_feed(dev, request);
        let caps = dev
            .core
            .lock()
            .live
            .as_ref()
            .and_then(|live| live.protocol.info().motion.clone());
        let min_step = caps
            .as_ref()
            .map(|c| c.min_step)
            .filter(usable)
            .unwrap_or(0.1);
        let segment = (feed * JOG_SEGMENT_SECONDS)
            .min(JOG_SEGMENT_MAX_MM)
            .max(min_step);
        (segment * 1000.0).round() / 1000.0
    }

    pub(crate) fn jog_readout(&self, lease: u64) -> Option<JogReadout> {
        let hold = self.jogs.lock().holds.get(&lease).cloned()?;
        let sample = *hold.readout.lock();
        sample
    }

    pub(crate) fn jog_pulse(&self, lease: u64) -> Result<()> {
        let hold = self.jogs.lock().holds.get(&lease).cloned();
        let now = Instant::now();
        match hold {
            Some(hold) if !hold.ended.load(Ordering::SeqCst) && !hold.expired(now) => {
                *hold.last_pulse.lock() = now;
                Ok(())
            }
            Some(hold) => {
                // Too late: an expired hold is never resumed.
                hold.end();
                Err(Error::not_found(format!("jog lease {lease}")))
            }
            None => Err(self
                .jogs
                .lock()
                .ended_by_robot
                .remove(&lease)
                .unwrap_or_else(|| Error::not_found(format!("jog lease {lease}")))),
        }
    }

    /// Stop a hold and wait (briefly) until its task has let go. Unknown and expired leases
    /// are fine: releasing a button twice is not an error.
    pub(crate) async fn jog_stop(&self, lease: u64) {
        let hold = {
            let mut table = self.jogs.lock();
            table.ended_by_robot.remove(&lease);
            table.holds.remove(&lease)
        };
        let Some(hold) = hold else {
            return;
        };
        hold.end();
        let mut finished = hold.finished.subscribe();
        let _ = timeout(Duration::from_millis(500), finished.wait_for(|done| *done)).await;
    }

    /// End the holds and follows of one device, or all of them. Does not wait.
    pub(crate) fn end_holds(&self, device: Option<&str>) {
        let (holds, follows) = {
            let table = self.jogs.lock();
            let holds: Vec<Arc<JogHold>> = table
                .holds
                .values()
                .filter(|hold| device.is_none_or(|d| hold.device == d))
                .cloned()
                .collect();
            let follows: Vec<Arc<crate::follow::Follow>> = table
                .follows
                .values()
                .filter(|f| device.is_none_or(|d| f.device == d))
                .cloned()
                .collect();
            (holds, follows)
        };
        for hold in holds {
            hold.end();
        }
        for follow in follows {
            follow.end();
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn run_hold(
    shared: Arc<Shared>,
    dev: Arc<Dev>,
    hold: Arc<JogHold>,
    action: DeviceAction,
    origin: CommandOrigin,
    mut tickets: Vec<Ticket>,
    mut group: u64,
    mut cell_changes: watch::Receiver<u64>,
    start: DeviceState,
    // Let go when the hold ends.
    _turn: tokio::sync::OwnedMutexGuard<()>,
) {
    let max_at = Instant::now() + Duration::from_millis(JOG_MAX_MS);
    let reason: String = loop {
        // `Ok` = the segment completed; `Err` = stop queuing, with the reason.
        let step: std::result::Result<(), &str> = tokio::select! {
            biased;
            _ = hold.stop.notified() => Err("released"),
            _ = cell_changes.changed() => Err("the cell changed"),
            _ = tokio::time::sleep_until(max_at) => Err("the 30 s limit of one hold was reached"),
            _ = hold.heartbeat_lost() => Err("the heartbeat was late"),
            done = segment_done(&mut tickets) => {
                if done { Ok(()) } else { Err("a move did not complete") }
            }
        };
        if let Err(reason) = step {
            // A segment that is still waiting in the queue is taken back; one that is on
            // the wire finishes (it is short).
            shared.cancel_group_if_unstarted(&dev, group, "cancelled: the jog ended");
            break reason.to_string();
        }
        if hold.ended.load(Ordering::SeqCst) {
            break "released".to_string();
        }
        group = shared.new_group();
        match shared.enqueue(
            &hold.device,
            Work::HoldSegment(&action),
            &origin,
            true,
            Some(group),
        ) {
            Ok((_, next)) if !next.is_empty() => tickets = next,
            Ok(_) => break "the device has no jog move".to_string(),
            Err(e) => break e.message,
        }
    };
    hold.ended.store(true, Ordering::SeqCst);
    shared.jogs.lock().holds.remove(&hold.id);
    // The turn is given back once the last segment is settled (done, or taken back): its
    // closing `G90` may still be waiting behind the move on the wire.
    for ticket in &mut tickets {
        if let Some(done) = ticket.done.as_mut() {
            let _ = done.await;
        }
    }
    // Then the working speed goes back to what it was before the hold. After a stop this
    // is refused, and Home sets the motion up again anyway.
    match shared.enqueue(&hold.device, Work::HoldEnd(&start), &origin, true, None) {
        Ok((_, end)) => {
            for ticket in end {
                let _ = ticket.wait().await;
            }
        }
        Err(e) => tracing::debug!(device = %hold.device, error = %e.message, "hold end not sent"),
    }
    shared.log(
        Some(&hold.device),
        LogDir::Info,
        &format!("hold-to-jog ended: {reason}"),
        Some(&origin),
        None,
    );
    hold.finished.send_replace(true);
}

/// Keep a firmware jog going while the hold lasts, then stop it and read where it stopped.
async fn run_firmware_hold(
    shared: Arc<Shared>,
    dev: Arc<Dev>,
    hold: Arc<JogHold>,
    origin: CommandOrigin,
    every_ms: u64,
    mut cell_changes: watch::Receiver<u64>,
    // Let go when the hold ends.
    _turn: tokio::sync::OwnedMutexGuard<()>,
) {
    let max_at = Instant::now() + Duration::from_millis(JOG_MAX_MS);
    let every = Duration::from_millis(every_ms.max(10));
    let look_every = Duration::from_millis(FIRMWARE_JOG_LOOK_MS);
    let mut looked = Instant::now();
    let reason: String = loop {
        let step: std::result::Result<(), &str> = tokio::select! {
            biased;
            _ = hold.stop.notified() => Err("released"),
            _ = cell_changes.changed() => Err("the cell changed"),
            _ = tokio::time::sleep_until(max_at) => Err("the 30 s limit of one hold was reached"),
            _ = hold.heartbeat_lost() => Err("the heartbeat was late"),
            _ = tokio::time::sleep(every) => Ok(()),
        };
        if let Err(reason) = step {
            break reason.to_string();
        }
        if hold.ended.load(Ordering::SeqCst) {
            break "released".to_string();
        }
        match shared.enqueue(
            &hold.device,
            Work::FirmwareJog(FirmwareJog::Beat),
            &origin,
            true,
            None,
        ) {
            Ok((_, beats)) => {
                let mut sent = true;
                for beat in beats {
                    sent &= matches!(beat.wait().await, Ok(r) if r.state == CommandState::Done);
                }
                if !sent {
                    break "a heartbeat was not sent".to_string();
                }
            }
            Err(e) => break e.message,
        }
        // The robot ended the jog itself: an arm whose tool cannot go on that way, a joint
        // at its limit. Say so to the one holding the button.
        let by_robot = dev
            .core
            .lock()
            .state
            .robot
            .as_ref()
            .and_then(|r| r.jog_ended.clone());
        if let Some(why) = by_robot {
            let error = robot_ended_jog(&hold.device, &why);
            let reason = error.message.clone();
            shared.jogs.lock().ended_by_robot.insert(hold.id, error);
            break reason;
        }
        // Where it is now: a question the firmware answers while it jogs. A failed one only
        // leaves the readout behind until the next.
        if looked.elapsed() >= look_every {
            looked = Instant::now();
            if let Ok((_, looks)) = shared.enqueue(
                &hold.device,
                Work::FirmwareJog(FirmwareJog::Look),
                &CommandOrigin::System,
                true,
                None,
            ) {
                let mut ok = !looks.is_empty();
                for look in looks {
                    ok &= matches!(look.wait().await, Ok(r) if r.state == CommandState::Done);
                }
                // Never give an old pose a fresh timestamp when a query failed.
                let sample = dev.core.lock().state.robot.as_ref().and_then(|r| {
                    if !ok || !r.position_trusted {
                        return None;
                    }
                    Some(JogReadout {
                        position: r.position?,
                        joints: r.joints,
                        sampled: looked,
                    })
                });
                *hold.readout.lock() = sample;
            }
        }
    };
    hold.ended.store(true, Ordering::SeqCst);
    shared.jogs.lock().holds.remove(&hold.id);
    // Stop the jog (the firmware would after its own deadman time) and read the position.
    match shared.enqueue(
        &hold.device,
        Work::FirmwareJog(FirmwareJog::End),
        &CommandOrigin::System,
        true,
        None,
    ) {
        Ok((_, end)) => {
            for ticket in end {
                let _ = ticket.wait().await;
            }
        }
        Err(e) => tracing::debug!(device = %hold.device, error = %e.message, "jog end not sent"),
    }
    shared.log(
        Some(&hold.device),
        LogDir::Info,
        &format!("hold-to-jog ended: {reason}"),
        Some(&origin),
        None,
    );
    hold.finished.send_replace(true);
}

/// What the robot's own end of a jog means to the operator.
fn robot_ended_jog(device: &DeviceId, why: &str) -> Error {
    match why {
        "IK" | "IK_JUMP" | "LIMIT" => Error::new(
            ErrorCode::OutOfWorkspace,
            format!("{device} cannot go on that way from where it is ({why})"),
        ),
        _ => Error::new(
            ErrorCode::DeviceRejected,
            format!("{device} stopped the jog itself ({why})"),
        ),
    }
}
