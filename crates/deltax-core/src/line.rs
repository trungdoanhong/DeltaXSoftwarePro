//! The line connection: what else, besides the people at the app, may run and stop the cell.
//!
//! - **Buttons**: a signal of a PLC or I/O module (`io0.Start`) or a digital input of a robot
//!   (`robot0.I2`) runs or stops the cell when it goes from 0 to 1.
//! - **Emergency stop**: a signal watched all the time. Pressed: everything stops and the
//!   cell faults. Pressed or unreadable: nothing may run.
//! - **PLC door**: the app answers as a Modbus TCP server. A PLC writes Run, Stop and Home
//!   and reads the state of the cell (the register map is [`plc`]).
//!
//! The buttons and the emergency stop belong to the project (`line.json`); the PLC door is a
//! setting of this computer, off by default. This file holds the setup, what was last read
//! and the register bank; the engine (`lib.rs`) does what a command asks, through the same
//! methods the operator screen calls.
//!
//! A signal in software is not a safety circuit: the emergency-stop button must also cut the
//! power of the drives by itself. What is here makes the app follow it.

use deltax_contract::*;
use deltax_link::modbus::codec::Exception;
use deltax_link::modbus::server::{Bank, BankResult, ModbusServer};
use parking_lot::Mutex;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock, Weak};
use tokio::sync::mpsc;

const FILE: &str = "line.json";
/// Commands kept for the screen.
const MAX_COMMANDS: usize = 20;

/// The register map of the PLC door. Addresses count from 0 (a PLC that counts from 1 adds
/// one: coil 0 is `00001`, input register 0 is `30001`).
pub mod plc {
    /// Coils the PLC writes: the command is given when the coil goes from 0 to 1.
    pub const COIL_RUN: u16 = 0;
    pub const COIL_STOP: u16 = 1;
    pub const COIL_HOME: u16 = 2;
    /// Discrete inputs the PLC reads.
    pub const BIT_READY: u16 = 0;
    pub const BIT_RUNNING: u16 = 1;
    pub const BIT_FAULT: u16 = 2;
    pub const BIT_NEEDS_HOME: u16 = 3;
    pub const BIT_ESTOP: u16 = 4;
    /// Holding register: the product the next Run makes, counted from 1 in the order of the
    /// operator screen (0: the project has no products).
    pub const WORD_PRODUCT: u16 = 0;
    /// Input registers the PLC reads.
    pub const WORD_STATE: u16 = 0;
    /// The count of the project, 32 bits, high word first.
    pub const WORD_COUNT: u16 = 1;
    pub const WORD_PRODUCT_NOW: u16 = 3;
    /// Seconds the app has been running, to see that it is alive.
    pub const WORD_HEARTBEAT: u16 = 6;
    /// `STATE_*`: what [`WORD_STATE`] holds.
    pub const STATE_NOT_READY: u16 = 0;
    pub const STATE_READY: u16 = 1;
    pub const STATE_RUNNING: u16 = 2;
    pub const STATE_FAULT: u16 = 3;
    /// 16 free bits and words each way, as variables of the project: coil `16 + n` is
    /// `#PLC.In<n>`, discrete input `16 + n` is `#PLC.Out<n>`, holding register `16 + n` is
    /// `#PLC.InWord<n>`, input register `16 + n` is `#PLC.OutWord<n>`.
    pub const FREE_FIRST: u16 = 16;
    pub const FREE_COUNT: u16 = 16;
    /// Addresses the door answers, in every area.
    pub const SIZE: u16 = 64;
}

/// What a program can do with the line, for the in-app reference.
pub(crate) fn reference() -> Vec<ReferenceItem> {
    let item = |name: &str, signature: &str, summary: &str, example: &str| ReferenceItem {
        summary_vi: None,
        name: name.to_string(),
        category: ReferenceCategory::Keyword,
        signature: signature.to_string(),
        summary: summary.to_string(),
        example: Some(example.to_string()),
        profile: None,
    };
    vec![
        item(
            "#io0.Signal",
            "#<io device>.<signal>",
            "The value of a signal of a PLC or I/O module, as last read (bits are 0 or 1). It has no value while the device is not connected: a condition on it stops the program.",
            "waitUntil(#io0.PartReady == 1, 60000)",
        ),
        item(
            "io0 Signal=value",
            "<io device> <signal>=<value>",
            "Write a signal of a PLC or I/O module and wait until the device has it. The value may be an expression in brackets. A signal that is read only stops the program.",
            "io0 Picked=1\nio0 Made=[#made]",
        ),
        item(
            "#device0.Text",
            "#<text device>.Text | .Value | .Count",
            "The last line a text device sent by itself (a barcode reader, a scale): the line, the first number in it, and how many lines have come since it connected.",
            "#n = #device0.Count\nwaitUntil(#device0.Count > #n, 10000)\n#code = #device0.Text",
        ),
        item(
            "#robot0.I0",
            "#<robot>.I<n> | .A<n>",
            "A digital or analog input of a robot, as last read (M07) or reported by the robot.",
            "M07 I0\nIF #robot0.I0 == 1 THEN logMessage(\"part there\")",
        ),
        item(
            "#PLC.In0",
            "#PLC.In<0-15> | #PLC.InWord<0-15> | #PLC.Out<0-15> | #PLC.OutWord<0-15>",
            "Free bits and words of the PLC door: the PLC writes In and InWord, the program writes Out and OutWord for the PLC to read.",
            "#PLC.Out0 = 1\nwaitUntil(#PLC.In0 == 1, 60000)",
        ),
    ]
}

/// What a PLC or a button asks for.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum LineAsk {
    Run,
    Stop,
    Home,
    /// Counted from 1.
    Product(u16),
    /// Not a command: read the inputs again.
    Look,
}

impl LineAsk {
    pub(crate) fn text(&self) -> String {
        match self {
            LineAsk::Run => "run".into(),
            LineAsk::Stop => "stop".into(),
            LineAsk::Home => "home".into(),
            LineAsk::Product(n) => format!("product {n}"),
            LineAsk::Look => "look".into(),
        }
    }
}

/// What the PLC door shows of the cell, computed by the engine when a PLC reads.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct CellView {
    pub ready: bool,
    pub running: bool,
    pub fault: bool,
    pub needs_home: bool,
    pub estop: bool,
    pub count: u32,
    /// Counted from 1; 0 without products.
    pub product: u16,
    pub heartbeat: u16,
}

/// What the register bank needs from the engine.
pub(crate) trait LineHost: Send + Sync {
    fn cell_view(&self) -> CellView;
    fn var_number(&self, name: &str) -> f64;
    fn set_var_number(&self, name: &str, value: f64);
}

#[derive(Default)]
struct Stored {
    dir: Option<PathBuf>,
    setup: LineSetup,
}

#[derive(Default)]
struct State {
    status: LineStatus,
    /// The buttons as last read, to see them go from 0 to 1.
    start: Option<f64>,
    stop: Option<f64>,
    /// Robots whose input reports were asked for in this connection, with what went wrong.
    armed: HashMap<String, Option<String>>,
    /// The command coils as the PLC last wrote them.
    coils: [bool; 3],
}

/// What a look at the inputs found to do.
#[derive(Default, Debug, PartialEq)]
pub(crate) struct Look {
    pub start: bool,
    pub stop: bool,
    /// The emergency stop went from fine to pressed or unreadable.
    pub estop: Option<LineInput>,
    /// Robot inputs whose reports must be turned on: device, pins.
    pub arm: Vec<(DeviceId, Vec<u8>)>,
    pub changed: bool,
}

pub(crate) struct Line {
    stored: Mutex<Stored>,
    state: Mutex<State>,
    asks: mpsc::UnboundedSender<(Door, LineAsk)>,
    asked: Mutex<Option<mpsc::UnboundedReceiver<(Door, LineAsk)>>>,
    host: OnceLock<Weak<dyn LineHost>>,
    server: tokio::sync::Mutex<Option<ModbusServer>>,
}

impl Line {
    pub(crate) fn new() -> Self {
        let (asks, asked) = mpsc::unbounded_channel();
        Self {
            stored: Mutex::default(),
            state: Mutex::default(),
            asks,
            asked: Mutex::new(Some(asked)),
            host: OnceLock::new(),
            server: tokio::sync::Mutex::new(None),
        }
    }

    /// The engine, once it exists. The commands of the PLC door come out of the returned
    /// receiver.
    pub(crate) fn bind(
        &self,
        host: Weak<dyn LineHost>,
    ) -> Option<mpsc::UnboundedReceiver<(Door, LineAsk)>> {
        let _ = self.host.set(host);
        self.asked.lock().take()
    }

    // ───────────────────────────── setup (line.json) ─────────────────────────────

    /// Read the setup of the project in `dir` (none yet: nothing is set up). A file that
    /// cannot be read is kept aside as `line.json.bad`.
    pub(crate) fn open(&self, dir: &Path) {
        let path = dir.join(FILE);
        let setup = match std::fs::read(&path) {
            Ok(bytes) => match serde_json::from_slice::<LineSetup>(&bytes) {
                Ok(setup) => checked(setup).unwrap_or_default(),
                Err(e) => {
                    tracing::warn!(error = %e, "line.json cannot be read; nothing is set up");
                    let _ = std::fs::rename(&path, dir.join(format!("{FILE}.bad")));
                    LineSetup::default()
                }
            },
            Err(_) => LineSetup::default(),
        };
        *self.stored.lock() = Stored {
            dir: Some(dir.to_path_buf()),
            setup,
        };
        // Another project: nothing read yet, nobody armed.
        let mut state = self.state.lock();
        state.start = None;
        state.stop = None;
        state.armed.clear();
        state.status.start = None;
        state.status.stop = None;
        state.status.estop = None;
        state.status.estop_active = false;
    }

    pub(crate) fn setup(&self) -> LineSetup {
        self.stored.lock().setup.clone()
    }

    pub(crate) fn set_setup(&self, setup: LineSetup) -> Result<LineSetup> {
        let setup = checked(setup)?;
        let mut stored = self.stored.lock();
        if let Some(dir) = &stored.dir {
            let bytes = serde_json::to_vec_pretty(&setup)
                .map_err(|e| Error::internal(format!("cannot write {FILE} ({e})")))?;
            // Write beside, then swap: a crash never leaves half a file.
            let tmp = dir.join(format!("{FILE}.tmp"));
            std::fs::write(&tmp, bytes)?;
            std::fs::rename(&tmp, dir.join(FILE))?;
        }
        stored.setup = setup.clone();
        drop(stored);
        // The buttons are read anew: a button held now is not a press.
        let mut state = self.state.lock();
        state.start = None;
        state.stop = None;
        Ok(setup)
    }

    // ───────────────────────────── inputs ─────────────────────────────

    /// Read the buttons and the emergency stop from `devices` and say what follows.
    /// `has_reports(profile)`: the robot model can report its inputs by itself.
    pub(crate) fn look(&self, devices: &[DeviceInfo], has_reports: &dyn Fn(&str) -> bool) -> Look {
        let setup = self.setup();
        let mut state = self.state.lock();
        let mut look = Look::default();

        // A robot that left (or reconnected) must be asked again.
        state.armed.retain(|id, _| {
            devices
                .iter()
                .any(|d| d.config.id == *id && d.connection == ConnectionState::Connected)
        });
        let mut wanted: HashMap<DeviceId, Vec<u8>> = HashMap::new();
        for signal in [&setup.start, &setup.stop, &setup.estop]
            .into_iter()
            .flatten()
        {
            let Some((device, pin)) = robot_pin(devices, signal) else {
                continue;
            };
            if device.connection != ConnectionState::Connected {
                continue;
            }
            let id = device.config.id.clone();
            if !has_reports(&device.config.profile) {
                state.armed.entry(id).or_insert_with(|| {
                    Some(format!(
                        "{} cannot report its inputs by itself: wire this signal to an I/O module",
                        device.config.name
                    ))
                });
            } else if !state.armed.contains_key(&id) {
                wanted.entry(id).or_default().push(pin);
            }
        }
        for (id, pins) in wanted {
            state.armed.insert(id.clone(), None);
            look.arm.push((id, pins));
        }

        let read = |signal: &Option<String>, state: &State| {
            signal.as_ref().map(|signal| {
                let mut input = read_signal(devices, signal);
                if input.problem.is_none() {
                    if let Some((device, _)) = robot_pin(devices, signal) {
                        if let Some(Some(problem)) = state.armed.get(&device.config.id) {
                            input.value = None;
                            input.problem = Some(problem.clone());
                        }
                    }
                }
                input
            })
        };
        let start = read(&setup.start, &state);
        let stop = read(&setup.stop, &state);
        let estop = read(&setup.estop, &state);
        let estop_active = estop
            .as_ref()
            .is_some_and(|input| pressed(input, setup.estop_ok_high));

        let value = |input: &Option<LineInput>| input.as_ref().and_then(|i| i.value);
        look.start = rising(state.start, value(&start));
        look.stop = rising(state.stop, value(&stop));
        state.start = value(&start);
        state.stop = value(&stop);
        if estop_active && !state.status.estop_active {
            look.estop = estop.clone();
        }
        look.changed = state.status.start != start
            || state.status.stop != stop
            || state.status.estop != estop
            || state.status.estop_active != estop_active;
        state.status.start = start;
        state.status.stop = stop;
        state.status.estop = estop;
        state.status.estop_active = estop_active;
        look
    }

    /// Turning on the input reports of `device` failed.
    pub(crate) fn arm_failed(&self, device: &str, problem: String) {
        if let Some(slot) = self.state.lock().armed.get_mut(device) {
            *slot = Some(problem);
        }
        self.look_again();
    }

    /// Have the engine read the inputs again soon.
    pub(crate) fn look_again(&self) {
        let _ = self.asks.send((Door::System, LineAsk::Look));
    }

    /// `Err` while the emergency stop is pressed or cannot be read.
    pub(crate) fn ensure_no_estop(&self) -> Result<()> {
        let state = self.state.lock();
        if !state.status.estop_active {
            return Ok(());
        }
        Err(Error::new(
            ErrorCode::EmergencyStop,
            match &state.status.estop {
                Some(input) => estop_message(input),
                None => "The emergency stop is pressed.".to_string(),
            },
        ))
    }

    // ───────────────────────────── status ─────────────────────────────

    pub(crate) fn status(&self) -> LineStatus {
        self.state.lock().status.clone()
    }

    /// Write down a command a PLC or a button gave.
    pub(crate) fn note(&self, door: Door, what: String, error: Option<Error>) {
        let mut state = self.state.lock();
        state.status.commands.insert(
            0,
            LineCommand {
                at: now_ms(),
                door,
                what,
                error,
            },
        );
        state.status.commands.truncate(MAX_COMMANDS);
    }

    // ───────────────────────────── PLC door ─────────────────────────────

    /// Open, move or close the door as `settings` say. Returns whether anything changed.
    pub(crate) async fn apply(self: &Arc<Self>, settings: &LineSettings, bus: &Bus) {
        let mut server = self.server.lock().await;
        let want = settings.plc_door.then_some(settings.plc_port);
        let only_from = settings
            .plc_only_from
            .as_deref()
            .and_then(|a| a.parse::<std::net::IpAddr>().ok());
        // Always reopened: the address filter may have changed.
        *server = None;
        {
            let mut state = self.state.lock();
            state.status.plc_listening = false;
            state.status.plc_port = settings.plc_port;
            state.status.plc_error = None;
            state.status.plc_clients.clear();
            state.coils = [false; 3];
        }
        if let Some(port) = want {
            let bank = Arc::new(PlcBank {
                line: Arc::downgrade(self),
            });
            let line = Arc::downgrade(self);
            let events = bus.clone();
            let options = deltax_link::modbus::server::ServerOptions {
                only_from,
                on_clients: Some(Arc::new(move |clients: &[String]| {
                    let Some(line) = line.upgrade() else {
                        return;
                    };
                    let mut state = line.state.lock();
                    state.status.plc_clients = clients.to_vec();
                    // A PLC that comes back starts from released buttons.
                    if clients.is_empty() {
                        state.coils = [false; 3];
                    }
                    drop(state);
                    events.emit(CoreEvent::Line {});
                })),
            };
            match ModbusServer::bind(port, bank, options).await {
                Ok(opened) => {
                    let mut state = self.state.lock();
                    state.status.plc_listening = true;
                    state.status.plc_port = opened.port();
                    drop(state);
                    *server = Some(opened);
                }
                Err(e) => {
                    tracing::warn!(error = %e, port, "the PLC door did not open");
                    self.state.lock().status.plc_error = Some(e.message);
                }
            }
        }
        bus.emit(CoreEvent::Line {});
    }

    /// Close the door (the app ends).
    pub(crate) async fn close(&self) {
        *self.server.lock().await = None;
        let mut state = self.state.lock();
        state.status.plc_listening = false;
        state.status.plc_clients.clear();
    }

    fn host(&self) -> Option<Arc<dyn LineHost>> {
        self.host.get()?.upgrade()
    }
}

/// The emergency-stop input says "pressed", or says nothing.
fn pressed(input: &LineInput, ok_high: bool) -> bool {
    match input.value {
        None => true,
        Some(value) => (value != 0.0) != ok_high,
    }
}

/// 0 → not 0. A value that could not be read before is not a press.
fn rising(before: Option<f64>, now: Option<f64>) -> bool {
    before == Some(0.0) && now.is_some_and(|v| v != 0.0)
}

pub(crate) fn estop_message(input: &LineInput) -> String {
    match &input.problem {
        Some(problem) => format!(
            "The emergency-stop signal {} cannot be read: {problem}.",
            input.signal
        ),
        None => format!("The emergency stop is pressed ({}).", input.signal),
    }
}

/// `<device>.<name>`: both parts, the device in lower case.
fn split_signal(signal: &str) -> Option<(String, &str)> {
    let (device, name) = signal.split_once('.')?;
    let (device, name) = (device.trim(), name.trim());
    (!device.is_empty() && !name.is_empty()).then(|| (device.to_ascii_lowercase(), name))
}

/// `I2` → 2.
fn pin_of(name: &str) -> Option<u8> {
    let digits = name.strip_prefix(['I', 'i'])?;
    (!digits.is_empty() && digits.len() <= 3 && digits.bytes().all(|b| b.is_ascii_digit()))
        .then(|| digits.parse().ok())
        .flatten()
}

/// The robot and pin behind `signal`, when it names a digital input of a robot.
fn robot_pin<'a>(devices: &'a [DeviceInfo], signal: &str) -> Option<(&'a DeviceInfo, u8)> {
    let (id, name) = split_signal(signal)?;
    let device = devices.iter().find(|d| d.config.id == id)?;
    device.state.robot.as_ref()?;
    Some((device, pin_of(name)?))
}

/// What `signal` reads now.
pub(crate) fn read_signal(devices: &[DeviceInfo], signal: &str) -> LineInput {
    let problem = |text: String| LineInput {
        signal: signal.to_string(),
        value: None,
        problem: Some(text),
    };
    let Some((id, name)) = split_signal(signal) else {
        return problem("write it as device.signal, for example io0.Start".into());
    };
    let Some(device) = devices.iter().find(|d| d.config.id == id) else {
        return problem(format!("the project has no device {id}"));
    };
    if device.connection != ConnectionState::Connected {
        return problem(format!("{} is not connected", device.config.name));
    }
    let value = if let Some(signals) = &device.state.signals {
        match signals
            .values
            .iter()
            .find(|(known, _)| known.eq_ignore_ascii_case(name))
        {
            Some((_, value)) => Some(*value),
            None => {
                return problem(format!("{} has no signal {name}", device.config.name));
            }
        }
    } else if let Some(robot) = &device.state.robot {
        let Some(pin) = pin_of(name) else {
            return problem(format!(
                "an input of {} is written I0, I1…",
                device.config.name
            ));
        };
        match robot.inputs.iter().find(|p| !p.analog && p.index == pin) {
            None => {
                return problem(format!("{} has no input I{pin}", device.config.name));
            }
            Some(point) => match point.value {
                Some(value) => Some(value),
                None => return problem(format!("I{pin} was not read yet")),
            },
        }
    } else {
        return problem(format!("{} has no signals", device.config.name));
    };
    LineInput {
        signal: signal.to_string(),
        value,
        problem: None,
    }
}

/// A setup as it is kept: empty names are none, and no signal does two jobs.
fn checked(setup: LineSetup) -> Result<LineSetup> {
    let tidy = |signal: Option<String>, what: &str| -> Result<Option<String>> {
        let Some(signal) = signal else {
            return Ok(None);
        };
        let signal = signal.trim().trim_start_matches('#').to_string();
        if signal.is_empty() {
            return Ok(None);
        }
        let Some((device, name)) = split_signal(&signal) else {
            return Err(Error::invalid(format!(
                "The {what} signal \"{signal}\" must be written as device.signal, for example io0.Start."
            )));
        };
        Ok(Some(format!("{device}.{name}")))
    };
    let setup = LineSetup {
        start: tidy(setup.start, "Start")?,
        stop: tidy(setup.stop, "Stop")?,
        estop: tidy(setup.estop, "emergency-stop")?,
        estop_ok_high: setup.estop_ok_high,
    };
    let mut seen = HashSet::new();
    for signal in [&setup.start, &setup.stop, &setup.estop]
        .into_iter()
        .flatten()
    {
        if !seen.insert(signal.to_ascii_lowercase()) {
            return Err(Error::invalid(format!(
                "{signal} is used twice: Start, Stop and the emergency stop each need a signal of their own."
            )));
        }
    }
    Ok(setup)
}

// ───────────────────────────── the register bank ─────────────────────────────

struct PlcBank {
    line: Weak<Line>,
}

impl PlcBank {
    fn range(address: u16, count: usize) -> BankResult<std::ops::Range<u16>> {
        let end = address as usize + count;
        if count == 0 || end > plc::SIZE as usize {
            return Err(Exception::IllegalDataAddress);
        }
        Ok(address..end as u16)
    }

    fn parts(&self) -> BankResult<(Arc<Line>, Arc<dyn LineHost>)> {
        let line = self.line.upgrade().ok_or(Exception::ServerDeviceFailure)?;
        let host = line.host().ok_or(Exception::ServerDeviceFailure)?;
        Ok((line, host))
    }
}

/// The free bit or word `address` stands for, when it is one.
fn free(address: u16) -> Option<u16> {
    (plc::FREE_FIRST..plc::FREE_FIRST + plc::FREE_COUNT)
        .contains(&address)
        .then(|| address - plc::FREE_FIRST)
}

/// A number of a variable as a register holds it: whole, negative ones as two's complement.
fn word(value: f64) -> u16 {
    if !value.is_finite() {
        return 0;
    }
    (value.round().clamp(-32768.0, 65535.0) as i64) as u16
}

impl Bank for PlcBank {
    fn read_bits(&self, coils: bool, address: u16, count: u16) -> BankResult<Vec<bool>> {
        let range = Self::range(address, count as usize)?;
        let (line, host) = self.parts()?;
        let view = host.cell_view();
        let written = line.state.lock().coils;
        Ok(range
            .map(|at| {
                if let Some(n) = free(at) {
                    let name = if coils { "PLC.In" } else { "PLC.Out" };
                    return host.var_number(&format!("{name}{n}")) != 0.0;
                }
                if coils {
                    return written.get(at as usize).copied().unwrap_or(false);
                }
                match at {
                    plc::BIT_READY => view.ready,
                    plc::BIT_RUNNING => view.running,
                    plc::BIT_FAULT => view.fault,
                    plc::BIT_NEEDS_HOME => view.needs_home,
                    plc::BIT_ESTOP => view.estop,
                    _ => false,
                }
            })
            .collect())
    }

    fn read_words(&self, holding: bool, address: u16, count: u16) -> BankResult<Vec<u16>> {
        let range = Self::range(address, count as usize)?;
        let (_, host) = self.parts()?;
        let view = host.cell_view();
        Ok(range
            .map(|at| {
                if let Some(n) = free(at) {
                    let name = if holding { "PLC.InWord" } else { "PLC.OutWord" };
                    return word(host.var_number(&format!("{name}{n}")));
                }
                if holding {
                    return if at == plc::WORD_PRODUCT {
                        view.product
                    } else {
                        0
                    };
                }
                match at {
                    plc::WORD_STATE => {
                        if view.fault {
                            plc::STATE_FAULT
                        } else if view.running {
                            plc::STATE_RUNNING
                        } else if view.ready {
                            plc::STATE_READY
                        } else {
                            plc::STATE_NOT_READY
                        }
                    }
                    plc::WORD_COUNT => (view.count >> 16) as u16,
                    at if at == plc::WORD_COUNT + 1 => view.count as u16,
                    plc::WORD_PRODUCT_NOW => view.product,
                    plc::WORD_HEARTBEAT => view.heartbeat,
                    _ => 0,
                }
            })
            .collect())
    }

    fn write_bits(&self, address: u16, values: &[bool]) -> BankResult<()> {
        let range = Self::range(address, values.len())?;
        let (line, host) = self.parts()?;
        let mut asks = Vec::new();
        for (at, &on) in range.zip(values) {
            if let Some(n) = free(at) {
                host.set_var_number(&format!("PLC.In{n}"), on as u8 as f64);
                continue;
            }
            let ask = match at {
                plc::COIL_RUN => LineAsk::Run,
                plc::COIL_STOP => LineAsk::Stop,
                plc::COIL_HOME => LineAsk::Home,
                // The other coils are spare: written and forgotten.
                _ => continue,
            };
            let mut state = line.state.lock();
            let before = std::mem::replace(&mut state.coils[at as usize], on);
            if on && !before {
                asks.push(ask);
            }
        }
        // Stop first: a PLC that writes Run and Stop together means stop.
        asks.sort_by_key(|ask| *ask != LineAsk::Stop);
        for ask in asks {
            let _ = line.asks.send((Door::Plc, ask));
        }
        Ok(())
    }

    fn write_words(&self, address: u16, values: &[u16]) -> BankResult<()> {
        let range = Self::range(address, values.len())?;
        let (line, host) = self.parts()?;
        for (at, &value) in range.zip(values) {
            if let Some(n) = free(at) {
                host.set_var_number(&format!("PLC.InWord{n}"), value as f64);
            } else if at == plc::WORD_PRODUCT && value > 0 {
                let _ = line.asks.send((Door::Plc, LineAsk::Product(value)));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn io(id: &str, connected: bool, values: &[(&str, f64)]) -> DeviceInfo {
        DeviceInfo {
            config: DeviceConfig {
                id: id.into(),
                name: format!("PLC {id}"),
                kind: DeviceKind::Io,
                profile: "modbus-io".into(),
                link: LinkConfig::Simulated {
                    model: "modbus-io".into(),
                },
                auto_connect: false,
                usb: None,
                options: DeviceOptions::default(),
            },
            connection: if connected {
                ConnectionState::Connected
            } else {
                ConnectionState::Disconnected
            },
            identity: None,
            state: DeviceState {
                signals: Some(SignalsState {
                    values: values.iter().map(|(n, v)| (n.to_string(), *v)).collect(),
                }),
                ..DeviceState::default()
            },
            last_error: None,
            queue: QueueInfo::default(),
        }
    }

    fn line(setup: LineSetup) -> Line {
        let line = Line::new();
        line.set_setup(setup).unwrap();
        line
    }

    const NO_REPORTS: &dyn Fn(&str) -> bool = &|_| false;

    #[test]
    fn a_setup_is_tidied_and_checked() {
        let setup = checked(LineSetup {
            start: Some(" #IO0.Start ".into()),
            stop: Some("".into()),
            estop: Some("robot0.I2".into()),
            estop_ok_high: true,
        })
        .unwrap();
        assert_eq!(setup.start.as_deref(), Some("io0.Start"));
        assert_eq!(setup.stop, None);
        assert_eq!(setup.estop.as_deref(), Some("robot0.I2"));

        let twice = checked(LineSetup {
            start: Some("io0.Go".into()),
            stop: Some("IO0.go".into()),
            ..LineSetup::default()
        });
        assert_eq!(twice.unwrap_err().code, ErrorCode::InvalidArgument);
        assert!(checked(LineSetup {
            start: Some("Start".into()),
            ..LineSetup::default()
        })
        .is_err());
    }

    #[test]
    fn a_button_is_a_press_only_from_zero_to_one() {
        let line = line(LineSetup {
            start: Some("io0.Start".into()),
            stop: Some("io0.Stop".into()),
            ..LineSetup::default()
        });
        // Held when first seen: not a press.
        let held = [io("io0", true, &[("Start", 1.0), ("Stop", 0.0)])];
        let look = line.look(&held, NO_REPORTS);
        assert!(!look.start && !look.stop && look.changed);
        let released = [io("io0", true, &[("Start", 0.0), ("Stop", 0.0)])];
        assert!(!line.look(&released, NO_REPORTS).start);
        assert!(line.look(&held, NO_REPORTS).start);
        // Still held: no second press.
        let again = line.look(&held, NO_REPORTS);
        assert!(!again.start && !again.changed);
        // The device goes away while the button is down and comes back: not a press.
        let gone = [io("io0", false, &[("Start", 1.0), ("Stop", 0.0)])];
        assert!(!line.look(&gone, NO_REPORTS).start);
        assert!(!line.look(&held, NO_REPORTS).start);
        assert_eq!(
            line.status().start.unwrap().value,
            Some(1.0),
            "the screen shows what is read"
        );
    }

    #[test]
    fn the_emergency_stop_is_active_when_pressed_or_unreadable() {
        let line = line(LineSetup {
            estop: Some("io0.EStopOk".into()),
            ..LineSetup::default()
        });
        // Not connected: nothing may run, but nothing is "pressed" either.
        let look = line.look(&[io("io0", false, &[])], NO_REPORTS);
        assert!(look.estop.as_ref().is_some_and(|i| i.problem.is_some()));
        assert_eq!(
            line.ensure_no_estop().unwrap_err().code,
            ErrorCode::EmergencyStop
        );
        // Fine: 1 on a normally closed contact.
        let fine = [io("io0", true, &[("EStopOk", 1.0)])];
        assert_eq!(line.look(&fine, NO_REPORTS).estop, None);
        line.ensure_no_estop().unwrap();
        // Pressed (or the wire broke).
        let pressed = [io("io0", true, &[("EStopOk", 0.0)])];
        let look = line.look(&pressed, NO_REPORTS);
        assert_eq!(look.estop.unwrap().value, Some(0.0));
        assert!(line.look(&pressed, NO_REPORTS).estop.is_none(), "told once");
        assert!(line.ensure_no_estop().is_err());

        // The other wiring: 1 means pressed.
        let line = super::tests::line(LineSetup {
            estop: Some("io0.EStop".into()),
            estop_ok_high: false,
            ..LineSetup::default()
        });
        assert!(line
            .look(&[io("io0", true, &[("EStop", 0.0)])], NO_REPORTS)
            .estop
            .is_none());
        assert!(line
            .look(&[io("io0", true, &[("EStop", 1.0)])], NO_REPORTS)
            .estop
            .is_some());
    }

    fn robot(id: &str, input: Option<f64>) -> DeviceInfo {
        let mut info = io(id, true, &[]);
        info.config.kind = DeviceKind::Robot;
        info.config.name = "Delta X".into();
        info.config.profile = "delta-x".into();
        info.state = DeviceState {
            robot: Some(RobotState {
                inputs: vec![IoPoint {
                    word16: None,
                    index: 2,
                    analog: false,
                    value: input,
                }],
                ..RobotState::default()
            }),
            ..DeviceState::default()
        };
        info
    }

    #[test]
    fn a_robot_input_is_armed_once_and_says_when_it_cannot_report() {
        let setup = LineSetup {
            start: Some("robot0.I2".into()),
            ..LineSetup::default()
        };
        // A model that reports its inputs: asked once per connection.
        let line = super::tests::line(setup.clone());
        let look = line.look(&[robot("robot0", None)], &|_| true);
        assert_eq!(look.arm, vec![("robot0".to_string(), vec![2])]);
        assert!(line
            .look(&[robot("robot0", Some(0.0))], &|_| true)
            .arm
            .is_empty());
        assert!(line.look(&[robot("robot0", Some(1.0))], &|_| true).start);
        // It reconnects: asked again.
        let mut gone = robot("robot0", Some(0.0));
        gone.connection = ConnectionState::Lost;
        line.look(&[gone], &|_| true);
        assert_eq!(line.look(&[robot("robot0", None)], &|_| true).arm.len(), 1);
        // Turning the reports on failed: the input is not trusted.
        line.arm_failed("robot0", "its input reports could not be turned on".into());
        line.look(&[robot("robot0", Some(0.0))], &|_| true);
        let status = line.status().start.unwrap();
        assert_eq!(status.value, None);
        assert!(status.problem.unwrap().contains("could not be turned on"));

        // A model that cannot: never asked, never a press, and the reason is told.
        let line = super::tests::line(setup);
        let look = line.look(&[robot("robot0", Some(0.0))], NO_REPORTS);
        assert!(look.arm.is_empty());
        assert!(!line.look(&[robot("robot0", Some(1.0))], NO_REPORTS).start);
        let problem = line.status().start.unwrap().problem.unwrap();
        assert!(problem.contains("cannot report its inputs"), "{problem}");
    }

    #[test]
    fn a_missing_signal_says_why() {
        let devices = [io("io0", true, &[("Start", 0.0)])];
        assert!(read_signal(&devices, "io1.Start")
            .problem
            .unwrap()
            .contains("no device io1"));
        assert!(read_signal(&devices, "io0.Go")
            .problem
            .unwrap()
            .contains("no signal Go"));
        assert_eq!(read_signal(&devices, "io0.start").value, Some(0.0));
    }

    #[test]
    fn registers_hold_numbers_as_a_plc_reads_them() {
        assert_eq!(word(12.4), 12);
        assert_eq!(word(-1.0), 0xFFFF);
        assert_eq!(word(70000.0), 65535);
        assert_eq!(word(f64::NAN), 0);
        assert_eq!(free(16), Some(0));
        assert_eq!(free(31), Some(15));
        assert_eq!(free(15), None);
        assert_eq!(free(32), None);
    }
}
