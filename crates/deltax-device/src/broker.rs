//! The command broker: per device a FIFO of commands with an owner and exactly one command
//! in flight (safety rule 1), admission (rules 5 and 7), completion, cancellation and the
//! priority stop (rule 4).
//!
//! Everything here is synchronous and runs under the device's lock. The session task
//! (`session.rs`) is the only writer to the link: it takes the next command with
//! [`Shared::begin_flight`], feeds received lines to [`Shared::on_line`] and enforces the
//! deadlines.

use crate::shared::Shared;
use crate::tuning::{QUEUE_LIMIT, SETTLE_QUIET};
use deltax_contract::{
    now_ms, CellFault, CommandClass, CommandId, CommandOrigin, CommandRecord, CommandState,
    Completion, ConnectionState, ConveyorMode, DeviceAction, DeviceConfig, DeviceId,
    DeviceIdentity, DeviceInfo, DeviceState, EncodeCtx, Error, ErrorCode, LineClass, LinkConfig,
    LogDir, Outgoing, Protocol, QueueInfo, Result, SafetySettings,
};
use parking_lot::Mutex;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{oneshot, watch, Notify};
use tokio::task::AbortHandle;
use tokio::time::Instant;

/// One device of the project.
pub(crate) struct Dev {
    pub(crate) id: DeviceId,
    pub(crate) core: Mutex<Core>,
    /// Wakes the session task: the queue, a stop request or a close request changed.
    pub(crate) wake: Notify,
    /// The turn of typed actions (a jog step, Go to, Home…): one at a time, from the moment
    /// it is turned into lines until its last line is done. An action's lines are worked
    /// out from the state the device is in, and lines still waiting in the queue are not in
    /// that state yet: a step pressed while the one before is still moving was written
    /// without its `G91 … G90` (the robot looked relative between the two) and ran as an
    /// absolute move. A hold-to-jog keeps the turn for as long as it lasts.
    pub(crate) actions: Arc<tokio::sync::Mutex<()>>,
    /// Stops requested so far: an action that waited for its turn across a stop is dropped.
    pub(crate) stops: AtomicU64,
}

impl Dev {
    pub(crate) fn new(config: DeviceConfig) -> Arc<Self> {
        Arc::new(Self {
            id: config.id.clone(),
            core: Mutex::new(Core::new(config)),
            wake: Notify::new(),
            actions: Arc::new(tokio::sync::Mutex::new(())),
            stops: AtomicU64::new(0),
        })
    }

    /// Wait for the turn of typed actions. Fails, `cancelled`, when the device was stopped
    /// while waiting: what was asked before the stop does not run after it.
    pub(crate) async fn action_turn(&self) -> Result<tokio::sync::OwnedMutexGuard<()>> {
        let stops = self.stops.load(Ordering::SeqCst);
        let turn = self.actions.clone().lock_owned().await;
        if self.stops.load(Ordering::SeqCst) != stops {
            return Err(cancelled("cancelled: the device was stopped"));
        }
        Ok(turn)
    }
}

/// Everything known about a device. The session task is the only one that changes
/// `state`, `in_flight` and the connection while a session lives; the API reads snapshots,
/// appends to `queue` and raises the request flags in `live`.
pub(crate) struct Core {
    pub(crate) config: DeviceConfig,
    pub(crate) connection: ConnectionState,
    pub(crate) last_error: Option<Error>,
    pub(crate) identity: Option<DeviceIdentity>,
    pub(crate) state: DeviceState,
    /// `Some(reason)` = isolated until a new session reaches Connected (rule 2).
    pub(crate) quarantine: Option<String>,
    pub(crate) queue: VecDeque<Pending>,
    pub(crate) in_flight: Option<InFlight>,
    /// Present while a session task exists (from Connecting until the link is closed).
    pub(crate) live: Option<Live>,
    /// The device was removed from the project: no more events.
    pub(crate) removed: bool,
    // -- `device` event coalescing
    pub(crate) last_emitted: Option<DeviceInfo>,
    pub(crate) last_emit_at: Option<Instant>,
    pub(crate) flush_scheduled: bool,
    /// Recent encoder reports, stamped on the device clock.
    pub(crate) encoder_track: crate::encoder::EncoderTrack,
    /// A conveyor's run, worked out from the speeds the app gave it.
    pub(crate) belt_model: crate::belt_model::BeltModel,
    /// Each input's last value (a PLC's signal by its name, a robot's digital input as
    /// `i<n>`, lower case) and when it took it, on the device clock: when a line brought it,
    /// before any event about it goes out.
    pub(crate) input_changes: std::collections::HashMap<String, (f64, f64)>,
}

impl Core {
    fn new(config: DeviceConfig) -> Self {
        Self {
            config,
            connection: ConnectionState::Disconnected,
            last_error: None,
            identity: None,
            state: DeviceState::default(),
            quarantine: None,
            queue: VecDeque::new(),
            in_flight: None,
            live: None,
            removed: false,
            last_emitted: None,
            last_emit_at: None,
            flush_scheduled: false,
            encoder_track: Default::default(),
            belt_model: Default::default(),
            input_changes: Default::default(),
        }
    }

    /// Bring the belt model up to date with what the conveyor state says now.
    pub(crate) fn observe_belt(&mut self, clock: f64) {
        let Some(conveyor) = &self.state.conveyor else {
            return;
        };
        let target = match conveyor.mode {
            // A velocity run heads for the speed acknowledged last; a stopped belt for 0.
            ConveyorMode::Velocity | ConveyorMode::Input | ConveyorMode::Unknown => conveyor.speed,
            // Position moves and the other modes are not followed.
            _ => None,
        };
        self.belt_model.heads_for(clock, target, conveyor.accel);
    }

    /// Whether the device moves, or has something to do that is not a question.
    pub(crate) fn moves(&self) -> bool {
        self.state.moves()
            || self
                .queue
                .iter()
                .chain(self.in_flight.iter().map(|f| &f.pending))
                .any(|p| {
                    p.out.class != CommandClass::Query && p.record.origin != CommandOrigin::System
                })
    }

    pub(crate) fn snapshot(&self) -> DeviceInfo {
        DeviceInfo {
            config: self.config.clone(),
            connection: self.connection,
            last_error: self.last_error.clone(),
            identity: self.identity.clone(),
            queue: QueueInfo {
                pending: self.queue.len() as u32,
                in_flight: self.in_flight.as_ref().map(|f| f.pending.record.id),
                quarantined: self.quarantine.is_some(),
                quarantine_reason: self.quarantine.clone(),
            },
            state: self.state.clone(),
        }
    }
}

/// A command waiting in the queue (or, inside [`InFlight`], on the wire).
pub(crate) struct Pending {
    pub(crate) record: CommandRecord,
    pub(crate) out: Outgoing,
    /// Resolved with the final record (`execute`, `act`, hold-to-jog).
    pub(crate) waiter: Option<oneshot::Sender<CommandRecord>>,
    /// `(group, index)`: the lines of one typed action, or of one raw line the protocol sent
    /// as several. When a line does not complete, the later lines of its group are cancelled
    /// with it.
    pub(crate) group: Option<(u64, u32)>,
    /// Queued from a raw line (a script, the console, AI), not from a typed action.
    pub(crate) raw: bool,
    /// Pre-admitted once, only on the first line of a typed Home.
    pub(crate) queue_alternative: Option<(&'static str, Outgoing)>,
}

pub(crate) struct InFlight {
    pub(crate) pending: Pending,
    pub(crate) deadline: Instant,
    /// The data lines received so far (without the final acknowledgement).
    pub(crate) data: Vec<String>,
    /// The protocol's beat while this command runs (`Protocol::keep_alive`).
    pub(crate) beat: Option<Beat>,
}

/// A line written every `every` while a command is in flight; the next one is due at `due`.
pub(crate) struct Beat {
    pub(crate) line: String,
    pub(crate) every: Duration,
    pub(crate) due: Instant,
}

/// A command that just became final.
pub(crate) struct Finished {
    pub(crate) record: CommandRecord,
    pub(crate) data: Vec<String>,
}

/// The session side of a device: request flags raised by the API, progress reported back.
pub(crate) struct Live {
    /// Invalidates a pending Home review even if a move has already finished.
    changes: u64,
    pub(crate) epoch: u64,
    pub(crate) protocol: Arc<dyn Protocol>,
    pub(crate) close_requested: bool,
    /// Number of stops asked for / picked up by the session / completely settled.
    pub(crate) stop_requested: u64,
    pub(crate) stop_taken: u64,
    pub(crate) stop_settled: u64,
    pub(crate) stop_origin: CommandOrigin,
    /// A command was on the wire when the stop came: its reply may still arrive.
    pub(crate) stop_needs_settle: bool,
    pub(crate) settle: Option<Settle>,
    pub(crate) progress: watch::Sender<Progress>,
    pub(crate) abort: Option<AbortHandle>,
    /// A simulated device's state, from its link (`None` for a real one).
    pub(crate) simulated: Option<Arc<dyn deltax_contract::SimulatedDevice>>,
}

impl Live {
    pub(crate) fn new(epoch: u64, protocol: Arc<dyn Protocol>) -> Self {
        let (progress, _) = watch::channel(Progress::default());
        Self {
            changes: 0,
            epoch,
            protocol,
            close_requested: false,
            stop_requested: 0,
            stop_taken: 0,
            stop_settled: 0,
            stop_origin: CommandOrigin::System,
            stop_needs_settle: false,
            settle: None,
            progress,
            abort: None,
            simulated: None,
        }
    }

    /// A stop was requested and its settle window is not over: nothing new is accepted.
    pub(crate) fn stopping(&self) -> bool {
        self.stop_requested > self.stop_settled
    }
}

/// The quiet time after a stop during which received lines belong to nobody.
pub(crate) struct Settle {
    pub(crate) seq: u64,
    pub(crate) quiet_until: Instant,
    pub(crate) hard_until: Instant,
}

/// What a session reports to whoever waits for it.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Progress {
    pub(crate) stop_written: u64,
    pub(crate) stop_settled: u64,
    pub(crate) ended: bool,
}

/// Waits for one stop request to take effect.
pub(crate) struct StopWait {
    seq: u64,
    progress: watch::Receiver<Progress>,
}

impl StopWait {
    /// The stop lines are on the wire (or the session ended).
    pub(crate) async fn written(mut self) {
        let seq = self.seq;
        let _ = self
            .progress
            .wait_for(|p| p.ended || p.stop_written >= seq)
            .await;
    }

    /// The settle window is over: the device accepts commands again (or the session ended).
    pub(crate) async fn settled(mut self) {
        let seq = self.seq;
        let _ = self
            .progress
            .wait_for(|p| p.ended || p.stop_settled >= seq)
            .await;
    }
}

#[derive(PartialEq)]
struct HomePose {
    position: Option<deltax_contract::Position>,
    joints: Option<[f64; 6]>,
    trusted: bool,
}

/// Bound to one quiet connection. Never serialized or reconstructed from client data.
pub struct ElbotReview {
    operation: deltax_contract::ElbotOperation,
    origin: CommandOrigin,
    pose: Option<HomePose>,
    pub(crate) device: DeviceId,
    fault: Option<String>,
    epoch: u64,
    changes: u64,
    stops: u64,
    expires: Instant,
}

impl ElbotReview {
    pub fn operation(&self) -> deltax_contract::ElbotOperation {
        self.operation
    }
}

impl Core {
    pub(crate) fn review_elbot(
        &self,
        operation: deltax_contract::ElbotOperation,
        expected_fault: Option<&str>,
        origin: &CommandOrigin,
    ) -> Result<ElbotReview> {
        let live = self
            .live
            .as_ref()
            .filter(|l| !l.close_requested && self.connection == ConnectionState::Connected)
            .ok_or_else(|| Error::new(ErrorCode::NotConnected, "Elbot is not connected"))?;
        if self.config.profile != "elbot" || live.protocol.info().id != "elbot" {
            return Err(Error::unsupported("Select an Elbot"));
        }
        let robot = self
            .state
            .robot
            .as_ref()
            .ok_or_else(|| Error::invalid("No arm state"))?;
        let drives = robot
            .drives
            .as_ref()
            .ok_or_else(|| Error::invalid("No Elbot drive status"))?;
        use deltax_contract::ElbotOperation;
        if operation == ElbotOperation::ReleaseMotors
            && (robot.motors_enabled == Some(false)
                || !robot.position_trusted
                || robot.homed != deltax_contract::HomeState::Homed
                || robot.position.is_none()
                || drives.status_words.iter().any(Option::is_none))
        {
            return Err(Error::invalid(
                "Review a homed, powered Elbot before releasing its motors",
            ));
        }
        if (operation == ElbotOperation::ResetDrive) != expected_fault.is_some() {
            return Err(Error::invalid("Wrong Elbot review"));
        }
        if let ElbotOperation::SetOutputMode(target) = operation {
            if robot.output_mode.is_none()
                || robot.output_mode == Some(target)
                || robot.path_output_fault
            {
                return Err(Error::new(
                    ErrorCode::ConfirmRequired,
                    "Read and review the current output mode",
                ));
            }
        }
        if drives.estop_pressed
            || drives.motion_stop
            || (expected_fault.is_none()
                && (robot.stopped
                    || drives.fault.is_some()
                    || drives
                        .status_words
                        .iter()
                        .flatten()
                        .any(|word| word & 8 != 0)))
        {
            return Err(Error::new(
                ErrorCode::Stopped,
                "Elbot stop or drive fault prevents this operation",
            ));
        }
        if expected_fault != drives.fault.as_deref() {
            return Err(Error::new(
                ErrorCode::ConfirmRequired,
                "Review the current drive fault",
            ));
        }
        if live.stopping()
            || self.quarantine.is_some()
            || self.in_flight.is_some()
            || !self.queue.is_empty()
            || robot.moving
            || robot.tracking.is_some()
            || robot.homed == deltax_contract::HomeState::Homing
        {
            return Err(Error::new(ErrorCode::Busy, "Elbot must be idle"));
        }
        Ok(ElbotReview {
            operation,
            origin: origin.clone(),
            // A read can reveal a changed pose without an intervening motion command.
            pose: matches!(
                operation,
                ElbotOperation::SaveHome | ElbotOperation::ReleaseMotors
            )
            .then_some(HomePose {
                position: robot.position,
                joints: robot.joints,
                trusted: robot.position_trusted,
            }),
            fault: drives.fault.clone(),
            device: self.config.id.clone(),
            epoch: live.epoch,
            changes: live.changes,
            stops: live.stop_requested,
            expires: Instant::now() + Duration::from_secs(30),
        })
    }
}

/// What to queue.
pub(crate) enum Work<'a> {
    Raw {
        text: &'a str,
        timeout_ms: Option<u64>,
    },
    ConfirmedElbot(&'a ElbotReview),
    Action(&'a DeviceAction),
    /// One segment of a hold-to-jog ([`Protocol::encode_hold_segment`]).
    HoldSegment(&'a DeviceAction),
    /// The end of a hold-to-jog that started in this state ([`Protocol::encode_hold_end`]).
    HoldEnd(&'a DeviceState),
    /// One segment of a follow ([`Protocol::encode_follow_segment`]).
    FollowSegment(&'a deltax_contract::FollowSegment),
    /// One step of a firmware jog ([`Protocol::encode_firmware_jog`]).
    FirmwareJog(deltax_contract::FirmwareJog),
}

/// A queued command as its submitter sees it.
pub(crate) struct Ticket {
    pub(crate) class: CommandClass,
    pub(crate) id: CommandId,
    pub(crate) done: Option<oneshot::Receiver<CommandRecord>>,
}

impl Ticket {
    /// The final record. A lost waiter cannot happen (every path finalizes the command),
    /// but it must not hang or panic if it does.
    pub(crate) async fn wait(self) -> Result<CommandRecord> {
        match self.done {
            Some(done) => done
                .await
                .map_err(|_| Error::internal("the command was dropped by the broker")),
            None => Err(Error::internal("the command was queued without a waiter")),
        }
    }
}

pub(crate) fn cancelled(reason: &str) -> Error {
    Error::new(ErrorCode::Cancelled, reason)
}

pub(crate) fn origin_name(origin: &CommandOrigin) -> String {
    match origin {
        CommandOrigin::Manual => "the operator".to_string(),
        CommandOrigin::Script { program } => format!("program {program}"),
        CommandOrigin::Mcp => "an AI client".to_string(),
        CommandOrigin::Api => "a remote client".to_string(),
        CommandOrigin::System => "the app".to_string(),
        CommandOrigin::Plugin { plugin } => format!("plugin {plugin}"),
    }
}

/// Time limit for a line whose protocol did not give one.
fn default_timeout(safety: &SafetySettings, class: CommandClass) -> u64 {
    match class {
        CommandClass::Motion => safety.motion_timeout_ms,
        CommandClass::Query | CommandClass::Change => safety.command_timeout_ms,
    }
    .max(1)
}

impl Shared {
    // ── admission ──

    /// Check and queue one raw line or the lines of one typed action, atomically.
    ///
    /// Order of the checks: the device exists (`notFound`), is connected (`notConnected`),
    /// is not quarantined (`quarantined`), is not inside a stop's settle window (`busy`,
    /// `cancelled` for a program), the protocol accepts the line (`invalidArgument`,
    /// `unsupported`, `notHomed`, `outOfWorkspace`), the cell allows this origin and class
    /// (`cellAuto`, `cellFaulted`, `busy`, `cancelled`), the queue has room (`busy`).
    ///
    /// The cell lock is held until the lines are queued: a fault raised concurrently either
    /// refuses them here or finds them in the queue and cancels them.
    pub(crate) fn enqueue(
        &self,
        device: &str,
        work: Work<'_>,
        origin: &CommandOrigin,
        wait: bool,
        group: Option<u64>,
    ) -> Result<(Arc<Dev>, Vec<Ticket>)> {
        let dev = self.find(device)?;
        let safety = self.safety.read().clone();
        let tickets = {
            let cell = self.cell.lock();
            let mut guard = dev.core.lock();
            let core = &mut *guard;

            let protocol = match (&core.live, core.connection) {
                (Some(live), ConnectionState::Connected) if !live.close_requested => {
                    if let Some(reason) = &core.quarantine {
                        return Err(Error::new(
                            ErrorCode::Quarantined,
                            format!("{device} is quarantined ({reason}): reconnect it first"),
                        ));
                    }
                    if live.stopping() {
                        return Err(match origin {
                            CommandOrigin::Script { .. } => {
                                cancelled("cancelled: the device was stopped")
                            }
                            _ => Error::new(
                                ErrorCode::Busy,
                                format!("{device} is stopping; try again in a moment"),
                            ),
                        });
                    }
                    live.protocol.clone()
                }
                _ => {
                    return Err(Error::new(
                        ErrorCode::NotConnected,
                        format!("{device} is not connected"),
                    ));
                }
            };

            // Do not queue behind motors off, a Home write, a drive reset or an output mode change.
            if core.config.profile == "elbot"
                && core
                    .queue
                    .iter()
                    .chain(core.in_flight.iter().map(|f| &f.pending))
                    .any(|p| {
                        deltax_contract::ElbotOperation::ALL
                            .iter()
                            .any(|o| p.out.line.eq_ignore_ascii_case(o.line()))
                    })
            {
                return Err(Error::new(ErrorCode::Busy, "Elbot operation in progress"));
            }

            let ctx = EncodeCtx {
                state: &core.state,
                safety: &safety,
                options: &core.config.options,
                origin,
                now_s: self.clock_s(),
                baud: match &core.config.link {
                    LinkConfig::Serial { baud, .. } => Some(*baud),
                    _ => None,
                },
            };
            // The state a raw line leaves behind once it is queued (a robot that starts
            // following a conveyor, the moves it planned).
            let mut admitted = None;
            let encoded = match &work {
                Work::Raw { text, .. } => {
                    let text = text.trim();
                    if text.is_empty() {
                        Err(Error::invalid("the command is empty"))
                    } else if text.contains(['\n', '\r']) {
                        Err(Error::invalid("a command is one line"))
                    } else {
                        let mut next = core.state.clone();
                        let outs = protocol.admit_raw(text, &ctx, &mut next);
                        admitted = Some(next);
                        outs
                    }
                }
                Work::ConfirmedElbot(review) => {
                    let current =
                        core.review_elbot(review.operation, review.fault.as_deref(), origin)?;
                    if review.origin != current.origin
                        || review.pose != current.pose
                        || review.device != current.device
                        || review.epoch != current.epoch
                        || review.stops != current.stops
                        || review.changes != current.changes
                        || Instant::now() >= review.expires
                    {
                        return Err(Error::new(ErrorCode::ConfirmRequired, "Review Elbot again"));
                    }
                    protocol
                        .encode_confirmed_elbot(review.operation, &ctx)
                        .map(|out| vec![out])
                }
                Work::Action(action) => protocol.encode(action, &ctx),
                Work::HoldSegment(action) => protocol.encode_hold_segment(action, &ctx),
                Work::HoldEnd(start) => protocol.encode_hold_end(start, &ctx),
                Work::FollowSegment(segment) => protocol.encode_follow_segment(segment, &ctx),
                Work::FirmwareJog(step) => protocol.encode_firmware_jog(step, &ctx),
            };
            let mut outs = match encoded {
                Ok(outs) => outs,
                Err(e) => {
                    // A move the protocol refuses is still a move: when the cell would not
                    // have allowed it anyway, say that (it is the reason that matters).
                    if matches!(e.code, ErrorCode::NotHomed | ErrorCode::OutOfWorkspace) {
                        cell.admit(origin, CommandClass::Motion)?;
                    }
                    // "Press Home" is no advice while the emergency stop is pressed.
                    if e.is(ErrorCode::Stopped) && !matches!(origin, CommandOrigin::System) {
                        cell.ensure_unlocked()?;
                    }
                    return Err(e);
                }
            };
            for out in &outs {
                cell.admit(origin, out.class)?;
            }
            let mut queue_alternative = None;
            if let (Work::Action(DeviceAction::Home), Some(first)) = (&work, outs.first()) {
                if let Some((reply, out)) = protocol.home_queue_alternative(&first.line, &ctx) {
                    if first.class == CommandClass::Change
                        && out.class == CommandClass::Change
                        && first.completion == Completion::Ack
                        && out.completion == Completion::Ack
                    {
                        cell.admit(origin, out.class)?;
                        queue_alternative = Some((reply, out));
                    }
                }
            }
            if core.queue.len() + outs.len() > QUEUE_LIMIT {
                return Err(Error::new(
                    ErrorCode::Busy,
                    format!("{device} already has {QUEUE_LIMIT} commands waiting"),
                ));
            }

            if outs.iter().any(|out| out.class != CommandClass::Query) {
                if let Some(live) = &mut core.live {
                    live.changes += 1;
                }
            }
            if let Some(next) = admitted {
                core.state = next;
            }
            let mut tickets = Vec::with_capacity(outs.len());
            for (index, mut out) in outs.drain(..).enumerate() {
                if let Work::Raw {
                    timeout_ms: Some(limit),
                    ..
                } = &work
                {
                    if *limit > 0 {
                        out.timeout_ms = *limit;
                    }
                }
                if out.timeout_ms == 0 {
                    out.timeout_ms = default_timeout(&safety, out.class);
                }
                let record = self
                    .history
                    .lock()
                    .create(&dev.id, &out.line, origin.clone());
                self.publish(&record);
                let (waiter, done) = if wait {
                    let (tx, rx) = oneshot::channel();
                    (Some(tx), Some(rx))
                } else {
                    (None, None)
                };
                tickets.push(Ticket {
                    class: out.class,
                    id: record.id,
                    done,
                });
                core.queue.push_back(Pending {
                    record,
                    out,
                    waiter,
                    group: group.map(|g| (g, index as u32)),
                    raw: matches!(work, Work::Raw { .. }),
                    queue_alternative: queue_alternative.take(),
                });
            }
            self.touch(&dev, core, false);
            tickets
        };
        dev.wake.notify_one();
        Ok((dev, tickets))
    }

    // ── one command on the wire ──

    /// `pending` goes on the wire now: it becomes the command in flight. The caller writes
    /// the line right after releasing the device lock.
    pub(crate) fn begin_flight(&self, dev: &Arc<Dev>, core: &mut Core, mut pending: Pending) {
        let now = Instant::now();
        if let Some(protocol) = core.live.as_ref().map(|live| live.protocol.clone()) {
            let before = core.state.clone();
            let safety = self.safety.read().clone();
            let ctx = EncodeCtx {
                state: &before,
                safety: &safety,
                options: &core.config.options,
                origin: &pending.record.origin,
                now_s: self.clock_s(),
                baud: match &core.config.link {
                    LinkConfig::Serial { baud, .. } => Some(*baud),
                    _ => None,
                },
            };
            protocol.on_write(&mut core.state, &mut pending.out, &ctx);
            pending.record.text = pending.out.line.clone();
        }
        pending.record.state = CommandState::Sent;
        pending.record.sent_at = Some(now_ms());
        self.log(
            Some(&dev.id),
            LogDir::Tx,
            &pending.out.line,
            Some(&pending.record.origin),
            Some(pending.record.id),
        );
        if let Some(live) = core.live.as_ref() {
            live.protocol.on_sent(&mut core.state, &pending.out.line);
        }
        self.publish(&pending.record);
        let deadline = now + Duration::from_millis(pending.out.timeout_ms.max(1));
        let beat = core
            .live
            .as_ref()
            .and_then(|live| live.protocol.keep_alive(&pending.out.line))
            .map(|(line, ms)| {
                let every = Duration::from_millis(ms.max(20));
                Beat {
                    line,
                    every,
                    due: now + every,
                }
            });
        core.in_flight = Some(InFlight {
            pending,
            deadline,
            data: Vec::new(),
            beat,
        });
        self.touch(dev, core, false);
    }

    /// A line arrived. Classifies it against the command in flight, updates the device
    /// state and returns the command when this line completed it.
    ///
    /// Inside a stop's settle window, or when nothing is in flight, the line belongs to
    /// nobody: it only updates state and the log. That is what keeps a late reply from being
    /// credited to a later command. (A quarantined device has nothing in flight and is sent
    /// nothing, until the connect lines of its next session.)
    pub(crate) fn on_line(
        &self,
        dev: &Arc<Dev>,
        core: &mut Core,
        text: &str,
        at: u64,
    ) -> Option<Finished> {
        let before = drive_fault(&core.state).is_some();
        let finished = self.read_line(dev, core, text, at);
        if let (false, Some(fault)) = (before, drive_fault(&core.state)) {
            self.raise_drive_fault(dev, fault.to_string());
        }
        finished
    }

    /// A robot reported that a drive faulted (Elbot): every drive stopped on its own. The
    /// cell faults as it does for a timeout, so everything else stops too and only the
    /// operator resets it. The device is not quarantined: the operator clears the drive
    /// fault through it. Raised from a task, because faulting the cell stops every device
    /// and this one's lock is held here.
    fn raise_drive_fault(&self, dev: &Arc<Dev>, fault: String) {
        let Some(shared) = self.arc() else {
            return;
        };
        let device = dev.id.clone();
        self.rt.spawn(async move {
            shared.fault(
                CellFault {
                    code: ErrorCode::DriveFault,
                    message: format!("{device} reports a drive fault: {fault}"),
                    device: Some(device.clone()),
                    program: None,
                    at: now_ms(),
                },
                None,
                false,
            );
        });
    }

    fn read_line(&self, dev: &Arc<Dev>, core: &mut Core, text: &str, at: u64) -> Option<Finished> {
        let Some(live) = core.live.as_mut() else {
            self.log_at(at, Some(&dev.id), LogDir::Rx, text, None, None);
            return None;
        };
        let protocol = live.protocol.clone();
        if let Some(settle) = live.settle.as_mut() {
            settle.quiet_until = (Instant::now() + SETTLE_QUIET).min(settle.hard_until);
        }
        let owned = live.settle.is_none();
        let flight = match core.in_flight.as_ref() {
            Some(flight) if owned => Some((
                flight.pending.out.line.clone(),
                flight.pending.record.id,
                flight.pending.record.origin.clone(),
            )),
            _ => None,
        };
        let Some((command, id, origin)) = flight else {
            self.log_at(at, Some(&dev.id), LogDir::Rx, text, None, None);
            let _ = protocol.on_line(&mut core.state, None, text);
            self.stamp_encoder(core);
            self.stamp_inputs(core);
            self.touch(dev, core, false);
            return None;
        };

        let class = protocol.on_line(&mut core.state, Some(&command), text);
        self.stamp_encoder(core);
        self.stamp_inputs(core);
        let finished = match class {
            LineClass::Unsolicited => {
                self.log_at(at, Some(&dev.id), LogDir::Rx, text, None, None);
                None
            }
            LineClass::Ack => {
                self.log_at(at, Some(&dev.id), LogDir::Rx, text, Some(&origin), Some(id));
                self.add_reply(core, text, false);
                self.finish_flight(core, CommandState::Done, None, Some(true))
            }
            LineClass::Data { done } => {
                self.log_at(at, Some(&dev.id), LogDir::Rx, text, Some(&origin), Some(id));
                self.add_reply(core, text, true);
                if done {
                    self.finish_flight(core, CommandState::Done, None, Some(true))
                } else {
                    None
                }
            }
            LineClass::Error { message } => {
                self.log_at(at, Some(&dev.id), LogDir::Rx, text, Some(&origin), Some(id));
                self.add_reply(core, text, false);
                let detail = if message.trim().is_empty() {
                    text
                } else {
                    message.as_str()
                };
                let error = Error::new(
                    protocol.refusal(detail),
                    format!("{} rejected `{command}`: {detail}", dev.id),
                );
                if self.try_queue_alternative(core, text, &error) {
                    None
                } else {
                    tracing::warn!(device = %dev.id, command = %command, reply = %text, "device rejected a command");
                    self.finish_flight(core, CommandState::Failed, Some(error), Some(false))
                }
            }
        };
        self.touch(dev, core, false);
        finished
    }

    /// An explicit rejection is the only case in which the other spelling can be
    /// tried. Keep both attempts in history, but keep the same Home group and waiter.
    fn try_queue_alternative(&self, core: &mut Core, text: &str, error: &Error) -> bool {
        let (Some(live), Some(flight)) = (&core.live, &core.in_flight) else {
            return false;
        };
        let Some((rejection, out)) = &flight.pending.queue_alternative else {
            return false;
        };
        if text.trim() != *rejection
            || live.stopping()
            || live.close_requested
            || core.quarantine.is_some()
            || !flight.data.is_empty()
        {
            return false;
        }
        let out = out.clone();
        let mut pending = core.in_flight.take().expect("checked above").pending;
        let group = pending.group;
        let waiter = pending.waiter.take();
        let origin = pending.record.origin.clone();
        let device = pending.record.device.clone();
        live.protocol
            .on_complete(&mut core.state, &pending.out.line, false);
        self.finalize(pending, CommandState::Failed, Some(error.clone()));
        let record = self.history.lock().create(&device, &out.line, origin);
        self.publish(&record);
        core.queue.push_front(Pending {
            record,
            out,
            waiter,
            group,
            raw: false,
            queue_alternative: None,
        });
        true
    }

    /// A protocol marks a fresh encoder report by leaving `updated_at` empty: stamp it and
    /// keep it in the device's encoder track.
    fn stamp_encoder(&self, core: &mut Core) {
        let Some(encoder) = core.state.encoder.as_mut() else {
            return;
        };
        if encoder.updated_at.is_some() {
            return;
        }
        let Some(value) = encoder.position else {
            return;
        };
        encoder.updated_at = Some(now_ms());
        core.encoder_track.push(self.clock_s(), value);
    }

    /// Note when each input took the value it has now.
    fn stamp_inputs(&self, core: &mut Core) {
        let mut now = None;
        let mut note = |changes: &mut std::collections::HashMap<String, (f64, f64)>,
                        name: String,
                        value: f64| {
            if changes.get(&name).is_none_or(|(was, _)| *was != value) {
                let at = *now.get_or_insert_with(|| self.clock_s());
                changes.insert(name, (value, at));
            }
        };
        if let Some(signals) = &core.state.signals {
            for (name, value) in &signals.values {
                note(&mut core.input_changes, name.to_ascii_lowercase(), *value);
            }
        }
        if let Some(robot) = &core.state.robot {
            for point in robot.inputs.iter().filter(|p| !p.analog) {
                if let Some(value) = point.value {
                    note(&mut core.input_changes, format!("i{}", point.index), value);
                }
            }
        }
    }

    fn add_reply(&self, core: &mut Core, text: &str, data: bool) {
        if let Some(flight) = core.in_flight.as_mut() {
            flight.pending.record.replies.push(text.to_string());
            if data {
                flight.data.push(text.to_string());
            }
        }
    }

    /// The command in flight is final. `protocol_ok`: tell the protocol it completed
    /// (`Some(true)`), was rejected (`Some(false)`), or nothing because the outcome is
    /// unknown (`None`; the caller follows up with `on_uncertain`).
    pub(crate) fn finish_flight(
        &self,
        core: &mut Core,
        state: CommandState,
        error: Option<Error>,
        protocol_ok: Option<bool>,
    ) -> Option<Finished> {
        let flight = core.in_flight.take()?;
        let mut follow_up = Vec::new();
        if let (Some(ok), Some(live)) = (protocol_ok, core.live.as_ref()) {
            live.protocol
                .on_complete(&mut core.state, &flight.pending.out.line, ok);
            // A raw line can leave the app not knowing something only a query tells (the
            // position after a program's own homing line). Typed actions carry their own
            // queries, and the app's own lines are never followed up (no loops).
            let raw = flight.pending.raw;
            let own = flight.pending.record.origin == CommandOrigin::System;
            if ok && raw && !own && !live.stopping() && !live.close_requested {
                let safety = self.safety.read().clone();
                follow_up = live
                    .protocol
                    .follow_up(&core.state, &flight.pending.out.line, &safety);
            }
        }
        let clock = self.clock_s();
        core.observe_belt(clock);
        self.queue_follow_up(core, follow_up);
        let group = flight.pending.group;
        let record = self.finalize(flight.pending, state, error);
        if state != CommandState::Done {
            if let Some((group, _)) = group {
                self.cancel_where(
                    core,
                    |p| p.group.is_some_and(|(g, _)| g == group),
                    "cancelled: an earlier line of the same action did not complete",
                );
            }
        }
        Some(Finished {
            record,
            data: flight.data,
        })
    }

    /// Put the protocol's follow-up lines at the head of the queue, in order, as the app's
    /// own commands: they go out before whatever was already waiting, so the next line of
    /// a program finds the state they establish. A follow-up never moves the machine.
    fn queue_follow_up(&self, core: &mut Core, lines: Vec<Outgoing>) {
        if lines.is_empty() {
            return;
        }
        let safety = self.safety.read().clone();
        let device = core.config.id.clone();
        for mut out in lines.into_iter().rev() {
            if out.class == CommandClass::Motion {
                tracing::warn!(device = %device, line = %out.line, "follow-up dropped: it would move the machine");
                continue;
            }
            if out.timeout_ms == 0 {
                out.timeout_ms = default_timeout(&safety, out.class);
            }
            let record = self
                .history
                .lock()
                .create(&device, &out.line, CommandOrigin::System);
            self.publish(&record);
            core.queue.push_front(Pending {
                record,
                out,
                waiter: None,
                group: None,
                raw: false,
                queue_alternative: None,
            });
        }
    }

    /// Give a command its final state: history, `command` event, the waiter.
    pub(crate) fn finalize(
        &self,
        mut pending: Pending,
        state: CommandState,
        error: Option<Error>,
    ) -> CommandRecord {
        pending.record.state = state;
        pending.record.error = error;
        pending.record.finished_at = Some(now_ms());
        self.publish(&pending.record);
        if let Some(waiter) = pending.waiter.take() {
            // The submitter may have gone away; the record is in the history either way.
            let _ = waiter.send(pending.record.clone());
        }
        pending.record
    }

    // ── cancellation ──

    /// Cancel every queued command. Returns how many there were.
    pub(crate) fn cancel_queue(&self, core: &mut Core, reason: &str) -> usize {
        self.cancel_where(core, |_| true, reason)
    }

    fn cancel_where(
        &self,
        core: &mut Core,
        matches: impl Fn(&Pending) -> bool,
        reason: &str,
    ) -> usize {
        let (cancel, keep): (VecDeque<Pending>, VecDeque<Pending>) =
            core.queue.drain(..).partition(|p| matches(p));
        core.queue = keep;
        let count = cancel.len();
        for pending in cancel {
            self.finalize(pending, CommandState::Cancelled, Some(cancelled(reason)));
        }
        count
    }

    /// Cancel one command if it is still waiting (its submitter went away).
    pub(crate) fn cancel_queued(&self, dev: &Arc<Dev>, id: CommandId, reason: &str) {
        let mut core = dev.core.lock();
        if self.cancel_where(&mut core, |p| p.record.id == id, reason) > 0 {
            self.touch(dev, &mut core, false);
        }
    }

    /// Cancel the lines of an action if none of them was written yet. A started action is
    /// left to finish: cutting it in the middle could leave the device in another modal
    /// state (relative mode, a changed feed) than the protocol believes.
    pub(crate) fn cancel_group_if_unstarted(&self, dev: &Arc<Dev>, group: u64, reason: &str) {
        let mut core = dev.core.lock();
        let unstarted = core.queue.iter().any(|p| p.group == Some((group, 0)));
        if unstarted
            && self.cancel_where(
                &mut core,
                |p| p.group.is_some_and(|(g, _)| g == group),
                reason,
            ) > 0
        {
            self.touch(dev, &mut core, false);
        }
    }

    // ── stop (rule 4) ──

    /// The synchronous half of a stop: when this returns, the device's queue is empty, the
    /// command in flight is final (`cancelled`) and the session task has been told to write
    /// the stop lines before anything else. `None` when the device has no connected
    /// session (nothing to stop).
    pub(crate) fn request_stop(
        &self,
        dev: &Arc<Dev>,
        origin: &CommandOrigin,
        reason: &str,
    ) -> Option<StopWait> {
        dev.stops.fetch_add(1, Ordering::SeqCst);
        let wait = {
            let mut guard = dev.core.lock();
            let core = &mut *guard;
            if core.connection != ConnectionState::Connected {
                return None;
            }
            let protocol = match core.live.as_ref() {
                Some(live) if !live.close_requested => live.protocol.clone(),
                _ => return None,
            };
            let had_flight = core.in_flight.is_some();
            let mut count = self.cancel_queue(core, reason);
            if self
                .finish_flight(core, CommandState::Cancelled, Some(cancelled(reason)), None)
                .is_some()
            {
                count += 1;
            }
            protocol.on_uncertain(&mut core.state);
            let clock = self.clock_s();
            core.observe_belt(clock);
            let live = core.live.as_mut()?;
            live.stop_requested += 1;
            live.stop_origin = origin.clone();
            live.stop_needs_settle |= had_flight;
            let wait = StopWait {
                seq: live.stop_requested,
                progress: live.progress.subscribe(),
            };
            self.log(
                Some(&dev.id),
                LogDir::Info,
                &format!(
                    "stop requested by {}: {count} command(s) cancelled",
                    origin_name(origin)
                ),
                Some(origin),
                None,
            );
            self.touch(dev, core, true);
            wait
        };
        dev.wake.notify_one();
        Some(wait)
    }

    /// Request a stop of every connected device. Synchronous (see [`Self::request_stop`]).
    pub(crate) fn stop_every_device(&self, origin: &CommandOrigin, reason: &str) -> Vec<StopWait> {
        self.all()
            .iter()
            .filter_map(|dev| self.request_stop(dev, origin, reason))
            .collect()
    }
}

/// How a line that needs no reply is treated by the session task.
pub(crate) fn is_immediate(out: &Outgoing) -> bool {
    out.completion == Completion::Immediate
}

/// The drive fault a robot reports, if any.
fn drive_fault(state: &DeviceState) -> Option<&str> {
    state
        .robot
        .as_ref()
        .and_then(|robot| robot.drives.as_ref())
        .and_then(|drives| drives.fault.as_deref())
}
