//! Device runtime: one session task per connected device, the command broker, the cell
//! supervisor and the device log.
//!
//! Safety rules implemented here (see `docs/product-brief.md` §6.4):
//! 1. one command in flight per device; FIFO with an owner; replies only to the owner,
//! 2. timeout or lost link mid-command → queue cancelled, device **quarantined** until a new
//!    session, cell Faulted,
//! 3. a motion command is never resent,
//! 4. Stop has priority and cancels queued work,
//! 5. manual / MCP / API motion is refused while the cell is Auto (`cellAuto`),
//! 6. resetting a fault needs the operator's explicit confirmation,
//! 7. motion before homing is refused (the check itself is the protocol's, at admission),
//! 10. hold-to-jog stops when the heartbeat is late (450 ms) and after 30 s.
//!
//! How it is built:
//!
//! ```text
//!  API (any thread) ──admission──▶ queue ┐                       ┌─▶ Bus: device / command /
//!  cell supervisor ──stop / fault──▶ flags ├─ device lock ─ session task ─▶ link     log / cell
//!  hold-to-jog task ──one segment──▶ queue ┘   (one per connected device, the only writer)
//! ```
//!
//! - `broker`  — queue, admission, completion, cancellation, the synchronous half of Stop,
//! - `session` — the task that owns a link: connect sequence, broker loop, timeouts, probe,
//! - `cell`    — Ready / AutoRunning / Stopping / Faulted / Recovering and who may send what,
//! - `jog`     — hold-to-jog leases,
//! - `logbook`, `history` — the device log ring and recent commands.
//!
//! OWNER: core-device. Public signatures below are the contract with `deltax-core`; change
//! them only through the lead ("contract issue").

mod belt_model;
mod broker;
mod cell;
mod encoder;
mod follow;
mod history;
mod jog;
mod logbook;
mod session;
mod shared;
mod tuning;

#[cfg(test)]
mod tests;

use async_trait::async_trait;
pub use broker::ElbotReview;
use broker::{Dev, Work};
use deltax_contract::*;
pub use jog::JogReadout;
use shared::Shared;
use std::sync::Arc;
use tokio::task::JoinSet;
use tokio::time::timeout;
use tuning::{SHUTDOWN_CLOSE_WAIT, SHUTDOWN_STOP_WAIT, STOP_WAIT};

pub struct DeviceManager {
    shared: Arc<Shared>,
}

/// A kind of device as a sentence calls it.
fn kind_word(kind: DeviceKind) -> &'static str {
    match kind {
        DeviceKind::Robot => "robot",
        DeviceKind::Conveyor => "conveyor",
        DeviceKind::Encoder => "encoder",
        DeviceKind::Slider => "slider",
        DeviceKind::Io => "PLC or I/O module",
        DeviceKind::Generic => "plain device",
    }
}

impl DeviceManager {
    /// Must be called inside a tokio runtime.
    pub fn new(
        bus: Bus,
        links: Arc<dyn LinkOpener>,
        profiles: Arc<dyn ProfileSource>,
    ) -> Arc<Self> {
        Arc::new(Self {
            shared: Shared::new(bus, links, profiles),
        })
    }

    /// The device clock: seconds since the manager started (tokio time). Conveyor tracking
    /// plans on it, and `SYNC … AT t` takes a moment on it.
    pub fn clock_s(&self) -> f64 {
        self.shared.clock_s()
    }

    /// The device clock at `instant` (seconds; before the start, negative).
    pub fn clock_at(&self, instant: tokio::time::Instant) -> f64 {
        let now = tokio::time::Instant::now();
        let clock = self.shared.clock_s();
        if instant <= now {
            clock - (now - instant).as_secs_f64()
        } else {
            clock + (instant - now).as_secs_f64()
        }
    }

    /// The state of simulated device `id` as its simulator holds it (where its tool truly is,
    /// its outputs), read without a command; `None` for a real device or one not connected.
    pub fn simulated_snapshot(&self, id: &str) -> Option<serde_json::Value> {
        let dev = self.shared.find(id).ok()?;
        let probe = dev.core.lock().live.as_ref()?.simulated.clone()?;
        Some(probe.snapshot())
    }

    /// Set input `name` of simulated device `id` as a sensor wired to it would (see
    /// [`deltax_contract::SimulatedDevice::set_input`]). `notConnected` for a device that is
    /// not a connected simulator.
    pub fn simulated_set_input(&self, id: &str, name: &str, value: f64) -> Result<()> {
        let dev = self.shared.find(id)?;
        let probe = dev
            .core
            .lock()
            .live
            .as_ref()
            .and_then(|live| live.simulated.clone())
            .ok_or_else(|| {
                Error::new(
                    ErrorCode::NotConnected,
                    format!("{id} is not a connected simulated device"),
                )
            })?;
        probe.set_input(name, value)
    }

    /// When input `name` of device `id` (a PLC's signal, or a robot's `I<n>`) took the
    /// value it has now, on the device clock: as the line that told it came in.
    pub fn input_changed_at(&self, id: &str, name: &str) -> Option<f64> {
        let dev = self.shared.find(id).ok()?;
        let core = dev.core.lock();
        core.input_changes
            .get(&name.trim().to_ascii_lowercase())
            .map(|(_, at)| *at)
    }

    /// Where encoder `id` was at device-clock moment `at` (its own unit, usually mm), from
    /// its recent reports. `None` when it has not reported near that moment.
    pub fn encoder_at(&self, id: &str, at: f64) -> Option<f64> {
        let dev = self.shared.find(id).ok()?;
        let core = dev.core.lock();
        core.encoder_track.at(at)
    }

    /// How far the belt of conveyor `id` had run at device-clock moment `at` (mm), worked
    /// out from the speeds the app gave it: for a belt without an encoder. `None` while the
    /// app does not know its speed.
    pub fn conveyor_run_at(&self, id: &str, at: f64) -> Option<f64> {
        let dev = self.shared.find(id).ok()?;
        let core = dev.core.lock();
        core.belt_model.run_at(at)
    }

    /// The speed of conveyor `id`'s belt at `at` (mm/s), as [`Self::conveyor_run_at`].
    pub fn conveyor_speed_at(&self, id: &str, at: f64) -> Option<f64> {
        let dev = self.shared.find(id).ok()?;
        let core = dev.core.lock();
        core.belt_model.speed_at(at)
    }

    /// How fast encoder `id` counted around device-clock moment `at`, units per second.
    pub fn encoder_speed(&self, id: &str, at: f64) -> Option<f64> {
        let dev = self.shared.find(id).ok()?;
        let core = dev.core.lock();
        core.encoder_track.speed(at)
    }

    /// Safety settings used for new commands (timeouts, homing gate, cautious motion).
    pub fn set_safety(&self, safety: SafetySettings) {
        *self.shared.safety.write() = safety;
    }

    // ── configuration ──

    /// The persisted part of every device, in creation order.
    pub fn configs(&self) -> Vec<DeviceConfig> {
        self.shared.configs()
    }

    /// Replace every device (a project was opened): disconnects and forgets the current
    /// ones, loads `configs` as Disconnected. Emits `deviceRemoved` / `device` events.
    pub async fn replace_all(&self, configs: Vec<DeviceConfig>) {
        let shared = &self.shared;
        let old: Vec<Arc<Dev>> = std::mem::take(&mut *shared.devices.lock());
        shared.end_holds(None);
        let mut closing = JoinSet::new();
        for dev in &old {
            // From here on the old device is silent and cannot start a new session.
            dev.core.lock().removed = true;
            let shared = shared.clone();
            let dev = dev.clone();
            closing.spawn(async move { shared.close_session(&dev).await });
        }
        while closing.join_next().await.is_some() {}
        shared.cell_update(|cell| {
            for dev in &old {
                cell.set_quarantined(&dev.id, false);
            }
        });
        for dev in &old {
            shared
                .bus
                .emit(CoreEvent::DeviceRemoved { id: dev.id.clone() });
        }

        let mut added = Vec::new();
        for config in configs {
            if config.id.trim().is_empty() {
                tracing::warn!("ignoring a device without an id");
                continue;
            }
            let state = shared
                .profiles
                .get(&config.profile)
                .map(|protocol| protocol.initial_state())
                .unwrap_or_default();
            let dev = Dev::new(config);
            dev.core.lock().state = state;
            let mut devices = shared.devices.lock();
            if devices.iter().any(|d| d.id == dev.id) {
                tracing::warn!(device = %dev.id, "ignoring a duplicate device id");
                continue;
            }
            devices.push(dev.clone());
            added.push(dev);
        }
        for dev in added {
            let mut core = dev.core.lock();
            shared.touch(&dev, &mut core, true);
        }
    }

    // Check restored projects at connect time too, before opening any link.
    fn check_simulator(profile: &str, link: &LinkConfig) -> Result<()> {
        let welder =
            matches!(link, LinkConfig::Simulated { model } if model == signal_lines::WELDER_SIM);
        if (profile == signal_lines::WELDER_SIM) != welder {
            return Err(Error::invalid(
                "Weld Simulator only accepts its own simulated link",
            ));
        }
        Ok(())
    }

    /// Add a device; assigns the next free id for its kind (`robot0`, `robot1`, …).
    pub fn add(&self, new: NewDevice) -> Result<DeviceInfo> {
        Self::check_simulator(&new.profile, &new.link)?;
        let mut options = DeviceOptions::default();
        if new.profile == signal_lines::WELDER_SIM {
            options.signals = Some(signal_lines::welder_signals());
        }
        let shared = &self.shared;
        let protocol = shared
            .profiles
            .get(&new.profile)
            .ok_or_else(|| Error::not_found(format!("profile {}", new.profile)))?;
        // The profile decides the kind: a config whose kind and profile disagree would
        // show one device and speak to another.
        let kind = protocol.info().kind;
        let name = new
            .name
            .map(|name| name.trim().to_string())
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| protocol.info().name.clone());
        let dev = {
            let mut devices = shared.devices.lock();
            let prefix = kind.id_prefix();
            let id = (0..=devices.len())
                .map(|n| format!("{prefix}{n}"))
                .find(|id| !devices.iter().any(|d| d.id == *id))
                .unwrap_or_else(|| format!("{prefix}{}", devices.len()));
            let dev = Dev::new(DeviceConfig {
                id,
                name,
                kind,
                profile: new.profile,
                link: new.link,
                // A device of the project connects again when the project opens; the
                // operator turns this off per device.
                auto_connect: true,
                options,
                usb: None,
            });
            devices.push(dev.clone());
            dev
        };
        let mut core = dev.core.lock();
        core.state = protocol.initial_state();
        shared.touch(&dev, &mut core, true);
        Ok(core.snapshot())
    }

    /// Change name / link / profile / options. Link and profile only while disconnected
    /// (`busy` otherwise).
    pub fn update(&self, config: DeviceConfig) -> Result<DeviceInfo> {
        let shared = &self.shared;
        let dev = shared.find(&config.id)?;
        let protocol = shared.profiles.get(&config.profile);
        let mut core = dev.core.lock();
        Self::check_simulator(&config.profile, &config.link)?;
        if (config.profile == signal_lines::WELDER_SIM
            || core.config.profile == signal_lines::WELDER_SIM)
            && (config.profile != core.config.profile
                || config.options.signals != Some(signal_lines::welder_signals()))
        {
            return Err(Error::invalid(
                "Weld Simulator has a fixed model and signal table",
            ));
        }
        let rewired = core.config.link != config.link || core.config.profile != config.profile;
        if rewired {
            if core.live.is_some() {
                return Err(Error::new(
                    ErrorCode::Busy,
                    format!(
                        "disconnect {} before changing its link or profile",
                        config.id
                    ),
                ));
            }
            if protocol.is_none() {
                return Err(Error::not_found(format!("profile {}", config.profile)));
            }
            // A simulator plays the model it was started as.
            if let LinkConfig::Simulated { model } = &config.link {
                if *model != config.profile {
                    return Err(Error::invalid(format!(
                        "{} is a simulated {model}: remove it and start a simulator of the other model",
                        config.id
                    )));
                }
            }
        }
        let retyped = core.config.profile != config.profile;
        // Programs know a device by its id, and the id says what it is: `robot0` stays a robot.
        if let Some(kind) = protocol.as_ref().map(|p| p.info().kind) {
            let old = core.config.kind;
            if retyped && kind != old && ![kind, old].contains(&DeviceKind::Generic) {
                return Err(Error::invalid(format!(
                    "{} is a {}: remove it and add the other device",
                    config.id,
                    kind_word(old)
                )));
            }
        }
        let mut config = config;
        if retyped {
            // What was set for the old model (a tighter workspace, a safe Z, the tool) does
            // not fit another one: the new model starts from its own limits. The signal
            // table of a PLC stays, it belongs to the wiring.
            let signals = config.options.signals.take();
            config.options = DeviceOptions {
                signals,
                ..DeviceOptions::default()
            };
        }
        config.kind = match &protocol {
            Some(protocol) => protocol.info().kind,
            None => core.config.kind,
        };
        if config.name.trim().is_empty() {
            config.name = core.config.name.clone();
        }
        core.config = config;
        if rewired {
            core.identity = None;
            core.last_error = None;
            core.state = protocol
                .map(|protocol| protocol.initial_state())
                .unwrap_or_default();
        }
        shared.touch(&dev, &mut core, true);
        Ok(core.snapshot())
    }

    /// Disconnect if needed, then forget the device.
    pub async fn remove(&self, id: &str) -> Result<()> {
        let shared = &self.shared;
        let dev = shared.find(id)?;
        shared.end_holds(Some(id));
        shared.close_session(&dev).await;
        shared.devices.lock().retain(|d| !Arc::ptr_eq(d, &dev));
        dev.core.lock().removed = true;
        // A connect that slipped in between is closed as well.
        shared.close_session(&dev).await;
        shared.cell_update(|cell| cell.set_quarantined(id, false));
        shared
            .bus
            .emit(CoreEvent::DeviceRemoved { id: id.to_string() });
        Ok(())
    }

    // ── sessions ──

    /// Open `link`, try the registry's handshakes, read the identity, close. Never sends
    /// anything but handshake and identity queries.
    pub async fn probe(&self, link: &LinkConfig) -> Result<ProbeResult> {
        self.shared.probe(link).await
    }

    /// Open the link, handshake, identify, run the profile's connect lines. Starts a new
    /// session: clears a quarantine. `alreadyConnected` when connected.
    pub async fn connect(&self, id: &str) -> Result<DeviceInfo> {
        self.shared.connect(id).await
    }

    /// Cancel queued commands and close the link.
    pub async fn disconnect(&self, id: &str) -> Result<DeviceInfo> {
        self.shared.end_holds(Some(id));
        self.shared.disconnect(id).await
    }

    /// Reconnect a quarantined or lost device (disconnect + connect) while the cell is
    /// Faulted. The cell shows Recovering meanwhile and stays Faulted afterwards until
    /// `reset_fault`.
    pub async fn recover(&self, id: &str) -> Result<DeviceInfo> {
        let shared = &self.shared;
        let dev = shared.find(id)?;
        let _recovering = Recovering::begin(shared.clone());
        shared.log(
            Some(id),
            LogDir::Info,
            "recovering: reconnecting",
            None,
            None,
        );
        shared.end_holds(Some(id));
        shared.close_session(&dev).await;
        shared.connect(id).await
    }

    /// Review is read-only. An active jog or other action must not make this wait.
    pub fn review_elbot(
        &self,
        device: &str,
        operation: deltax_contract::ElbotOperation,
        expected_fault: Option<&str>,
        origin: CommandOrigin,
    ) -> Result<ElbotReview> {
        let dev = self.shared.find(device)?;
        let _turn = dev
            .actions
            .try_lock()
            .map_err(|_| Error::new(ErrorCode::Busy, "Elbot is busy"))?;
        let cell = self.shared.cell.lock();
        cell.admit(&origin, CommandClass::Change)?;
        let core = dev.core.lock();
        core.review_elbot(operation, expected_fault, &origin)
    }

    /// Consume the review once. Never queue behind another operation or retry this write.
    pub async fn confirm_elbot(
        &self,
        review: ElbotReview,
        origin: CommandOrigin,
    ) -> Result<CommandRecord> {
        let dev = self.shared.find(&review.device)?;
        let _turn = dev
            .actions
            .try_lock()
            .map_err(|_| Error::new(ErrorCode::Busy, "Elbot is busy"))?;
        let (target, mut tickets) = self.shared.enqueue(
            &review.device,
            Work::ConfirmedElbot(&review),
            &origin,
            true,
            None,
        )?;
        let ticket = tickets
            .pop()
            .ok_or_else(|| Error::internal("No Elbot command queued"))?;
        let mut take_back = TakeBack {
            shared: self.shared.clone(),
            dev: target,
            ids: vec![ticket.id],
            group: None,
            armed: true,
        };
        let record = ticket.wait().await?;
        take_back.armed = false;
        done_or_error(record)
    }

    // ── hold-to-jog ──

    /// Start moving along an axis while the caller keeps pulsing. Refused like any manual
    /// motion (`cellAuto`, `notHomed`, `quarantined`).
    pub async fn jog_start(
        &self,
        request: JogHoldRequest,
        origin: CommandOrigin,
    ) -> Result<JogLease> {
        self.shared.jog_start(request, origin).await
    }

    /// Keep the hold alive. `notFound` when the lease expired or was stopped.
    pub fn jog_pulse(&self, lease: u64) -> Result<()> {
        self.shared.jog_pulse(lease)
    }

    /// Last firmware readout for this hold, without issuing another command.
    pub fn jog_readout(&self, lease: u64) -> Option<JogReadout> {
        self.shared.jog_readout(lease)
    }

    /// Stop the hold now (button released).
    pub async fn jog_stop(&self, lease: u64) -> Result<()> {
        self.shared.jog_stop(lease).await;
        Ok(())
    }

    // ── follow (the robot after the mouse) ──

    /// Start following a target. Refused like any manual motion; needs a homed robot at a
    /// known position. Send targets at least every `lease.heartbeat_ms`.
    pub async fn follow_start(
        &self,
        request: FollowRequest,
        origin: CommandOrigin,
    ) -> Result<JogLease> {
        self.shared.follow_start(request, origin).await
    }

    /// Who started a follow; `None` once it has ended.
    pub fn follow_origin(&self, lease: u64) -> Option<CommandOrigin> {
        self.shared.follow_origin(lease)
    }

    /// Where to go now; also the heartbeat. `notFound` once the follow has ended.
    pub fn follow_target(&self, lease: u64, target: FollowTarget) -> Result<()> {
        self.shared.follow_target(lease, target)
    }

    /// Let go: the robot slows down and stops.
    pub async fn follow_stop(&self, lease: u64) -> Result<()> {
        self.shared.follow_stop(lease).await;
        Ok(())
    }

    // ── log ──

    pub fn log_query(&self, query: &LogQuery) -> LogPage {
        self.shared.log.lock().query(query)
    }

    /// Forget log lines of one device, or of all devices.
    pub fn log_clear(&self, device: Option<&str>) {
        self.shared.log.lock().clear(device);
    }

    // ── cell ──

    /// The cell supervisor as the script runtime sees it.
    pub fn cell(&self) -> Arc<dyn CellGate> {
        self.shared.clone()
    }

    pub fn cell_state(&self) -> CellState {
        CellGate::state(&*self.shared)
    }

    /// Faulted → Ready. Needs `confirm_safe == true` (`confirmRequired` otherwise) and no
    /// quarantined device left (`quarantined`). The caller decides who may confirm.
    pub fn reset_fault(&self, confirm_safe: bool) -> Result<CellState> {
        self.shared.reset_fault(confirm_safe)
    }

    /// Lock the cell: nothing moves or switches, whoever asks, until this is called with
    /// `None`. Pressed emergency stop, or a signal lost while something moves: the cell also
    /// faults and everything stops (returned). Only the watch of the emergency stop calls
    /// this; it is not in the [`CellGate`] port, so a program cannot unlock the cell.
    pub fn set_interlock(&self, next: Option<deltax_contract::CellInterlock>) -> bool {
        self.shared.set_interlock(next)
    }

    /// Stop everything and close every link (app exit). Bounded: returns within ~2 s.
    pub async fn shutdown(&self) {
        let shared = &self.shared;
        shared.end_holds(None);
        let stops =
            shared.stop_every_device(&CommandOrigin::System, "cancelled: the app is closing");
        let _ = timeout(SHUTDOWN_STOP_WAIT, async {
            for stop in stops {
                stop.written().await;
            }
        })
        .await;

        let devices = shared.all();
        let mut closing = JoinSet::new();
        for dev in &devices {
            let shared = shared.clone();
            let dev = dev.clone();
            closing.spawn(async move { shared.close_session(&dev).await });
        }
        let closed = timeout(SHUTDOWN_CLOSE_WAIT, async {
            while closing.join_next().await.is_some() {}
        })
        .await;
        if closed.is_err() {
            // A link that will not close must not keep the app from exiting.
            for dev in &devices {
                let abort = dev.core.lock().live.as_ref().and_then(|l| l.abort.clone());
                if let Some(abort) = abort {
                    abort.abort();
                }
            }
        }
    }
}

/// Keeps the cell in `Recovering` (when it is faulted) while a recover runs, also when the
/// call is dropped half-way.
struct Recovering(Arc<Shared>);

impl Recovering {
    fn begin(shared: Arc<Shared>) -> Self {
        shared.cell_update(|cell| cell.recovering += 1);
        Self(shared)
    }
}

impl Drop for Recovering {
    fn drop(&mut self) {
        self.0
            .cell_update(|cell| cell.recovering = cell.recovering.saturating_sub(1));
    }
}

/// Keeps the cell in `Stopping` while a stop-all runs. It always ends: the wait inside is
/// bounded and the guard also releases when the call is dropped.
struct Stopping(Arc<Shared>);

impl Stopping {
    fn begin(shared: Arc<Shared>) -> Self {
        shared.cell_update(|cell| cell.stopping += 1);
        Self(shared)
    }
}

impl Drop for Stopping {
    fn drop(&mut self) {
        self.0
            .cell_update(|cell| cell.stopping = cell.stopping.saturating_sub(1));
    }
}

/// Takes queued work back when its submitter stops waiting for it (the future of `execute`
/// or `act` was dropped): a command nobody waits for must not start later on its own.
struct TakeBack {
    shared: Arc<Shared>,
    dev: Arc<Dev>,
    ids: Vec<CommandId>,
    group: Option<u64>,
    armed: bool,
}

impl Drop for TakeBack {
    fn drop(&mut self) {
        if !self.armed {
            return;
        }
        let reason = "cancelled: the caller stopped waiting";
        match self.group {
            Some(group) => self
                .shared
                .cancel_group_if_unstarted(&self.dev, group, reason),
            None => {
                for id in &self.ids {
                    self.shared.cancel_queued(&self.dev, *id, reason);
                }
            }
        }
    }
}

/// `Ok` only for a command that is `done`; otherwise its error (`deviceRejected`,
/// `timeout`, `cancelled`, `disconnected`).
fn done_or_error(record: CommandRecord) -> Result<CommandRecord> {
    if record.state == CommandState::Done {
        return Ok(record);
    }
    Err(record.error.unwrap_or_else(|| {
        Error::internal(format!(
            "command {} ended as {:?} without an error",
            record.id, record.state
        ))
    }))
}

#[async_trait]
impl DeviceGateway for DeviceManager {
    fn devices(&self) -> Vec<DeviceInfo> {
        self.shared
            .all()
            .iter()
            .map(|dev| dev.core.lock().snapshot())
            .collect()
    }

    fn device(&self, id: &str) -> Result<DeviceInfo> {
        let dev = self.shared.find(id)?;
        let info = dev.core.lock().snapshot();
        Ok(info)
    }

    async fn execute(&self, request: CommandRequest) -> Result<CommandRecord> {
        // One raw line may go out as several (a robot following a conveyor cuts an arc into
        // short moves): they travel as a group, so the first that fails cancels the rest.
        let group = self.shared.new_group();
        let (dev, tickets) = self.shared.enqueue(
            &request.device,
            Work::Raw {
                text: &request.text,
                timeout_ms: request.timeout_ms,
            },
            &request.origin,
            true,
            Some(group),
        )?;
        if tickets.is_empty() {
            return Err(Error::internal("nothing was queued"));
        }
        let mut take_back = TakeBack {
            shared: self.shared.clone(),
            dev,
            ids: tickets.iter().map(|ticket| ticket.id).collect(),
            group: Some(group),
            armed: true,
        };
        // The answer is the last line's; the first failure is the command's error.
        let mut last = None;
        let mut failure = None;
        for ticket in tickets {
            let record = ticket.wait().await?;
            if failure.is_none() {
                if let Err(e) = done_or_error(record.clone()) {
                    failure = Some(e);
                }
            }
            last = Some(record);
        }
        take_back.armed = false;
        if let Some(e) = failure {
            return Err(e);
        }
        last.ok_or_else(|| Error::internal("nothing was queued"))
    }

    fn submit(&self, request: CommandRequest) -> Result<CommandId> {
        let (_, tickets) = self.shared.enqueue(
            &request.device,
            Work::Raw {
                text: &request.text,
                timeout_ms: request.timeout_ms,
            },
            &request.origin,
            false,
            None,
        )?;
        tickets
            .first()
            .map(|ticket| ticket.id)
            .ok_or_else(|| Error::internal("nothing was queued"))
    }

    fn command(&self, id: CommandId) -> Option<CommandRecord> {
        self.shared.history.lock().get(id)
    }

    async fn act(
        &self,
        device: &str,
        action: DeviceAction,
        origin: CommandOrigin,
    ) -> Result<ActionOutcome> {
        // Worked out only once the action before it is done (see `Dev::actions`).
        let _turn = self.shared.find(device)?.action_turn().await?;
        let group = self.shared.new_group();
        let (dev, tickets) =
            self.shared
                .enqueue(device, Work::Action(&action), &origin, true, Some(group))?;
        let mut take_back = TakeBack {
            shared: self.shared.clone(),
            dev: dev.clone(),
            ids: tickets.iter().map(|ticket| ticket.id).collect(),
            group: Some(group),
            armed: true,
        };
        // The broker cancels the later lines of the action the moment one fails, so every
        // ticket resolves; the first failure is the action's error.
        let mut commands = Vec::with_capacity(tickets.len());
        let mut failure = None;
        let mut home_confirmed = false;
        for ticket in tickets {
            let class = ticket.class;
            let record = ticket.wait().await?;
            if failure.is_none() {
                if let Err(e) = done_or_error(record.clone()) {
                    // Keep the original cause in the command log and the cell fault.
                    failure = Some(
                        if home_confirmed
                            && class == CommandClass::Query
                            && matches!(e.code, ErrorCode::Timeout | ErrorCode::DeviceRejected)
                        {
                            Error::new(
                                ErrorCode::HomeReadbackFailed,
                                format!("Home completed but the readback failed: {e}"),
                            )
                        } else {
                            e
                        },
                    );
                } else if matches!(action, DeviceAction::Home) && class == CommandClass::Motion {
                    home_confirmed = true;
                }
            }
            commands.push(record);
        }
        take_back.armed = false;
        if let Some(e) = failure {
            return Err(e);
        }
        let device = dev.core.lock().snapshot();
        Ok(ActionOutcome { commands, device })
    }

    async fn stop_device(&self, device: &str, origin: CommandOrigin) -> Result<()> {
        let shared = &self.shared;
        let dev = shared.find(device)?;
        shared.end_holds(Some(device));
        let stop = shared.request_stop(&dev, &origin, "cancelled: the device was stopped");
        if let Some(stop) = stop {
            // Returns once the device accepts commands again (stop lines written, line
            // quiet), so that the caller's next command is not refused.
            let _ = timeout(STOP_WAIT, stop.settled()).await;
        }
        Ok(())
    }

    async fn stop_all(&self, origin: CommandOrigin) {
        let shared = &self.shared;
        let _stopping = Stopping::begin(shared.clone());
        shared.end_holds(None);
        let stops = shared.stop_every_device(&origin, "cancelled: everything was stopped");
        let _ = timeout(STOP_WAIT, async {
            for stop in stops {
                stop.settled().await;
            }
        })
        .await;
    }
}
