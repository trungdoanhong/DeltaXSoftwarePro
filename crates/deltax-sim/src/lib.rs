//! Protocol-faithful simulators of Delta X devices.
//!
//! Written from the device documentation in `docs/reference/devices/` — deliberately **not**
//! from `deltax-protocol`, so that the app's protocol code and the simulator cannot share a
//! misunderstanding. Used by automated tests, CI and the app's "Try the simulator" mode.
//!
//! Each device is a line-in / line-out state machine driven by simulated time
//! ([`SimOptions::time_scale`]); all waiting goes through `tokio::time`, so tests can run
//! under `tokio::time::pause()`. Nothing here is random.
//!
//! Where the documentation is silent the simulator takes the most conservative plausible
//! behaviour; every such choice is marked `ASSUMPTION` in the code and listed in
//! `ASSUMPTIONS.md` next to this crate's `Cargo.toml`.
//!
//! OWNER: sim. Public signatures below are the contract with `deltax-core`; change them only
//! through the lead ("contract issue").

mod arm;
mod conveyor;
mod device;
mod ebuf;
mod engine;
mod motion;
mod parse;
#[cfg(unix)]
mod pty;
mod robot;
mod robot_elbot;
mod robot_xs;
mod slider;

use deltax_contract::{Error, OpenLink, Result};
use std::net::SocketAddr;
use std::sync::Arc;

/// How a simulated device behaves.
#[derive(Clone, Debug, PartialEq)]
pub struct SimOptions {
    /// Speed of simulated time: 1.0 = real time, 20.0 = moves finish 20× sooner.
    pub time_scale: f64,
    /// Start already homed (demo convenience). Real devices start un-homed.
    pub start_homed: bool,
}

impl Default for SimOptions {
    fn default() -> Self {
        Self {
            time_scale: 1.0,
            start_homed: false,
        }
    }
}

/// Faults a test can inject into a running simulator.
#[derive(Clone, Debug, PartialEq)]
pub enum Fault {
    /// Swallow the next `count` completion replies (the host must time out).
    ///
    /// A "reply" is everything the device sends in answer to one command, so a multi-line
    /// answer is swallowed whole. The command itself still runs. Lines nobody asked for
    /// (automatic reports, boot text) are not affected.
    DropAcks { count: u32 },
    /// Delay every reply by this many milliseconds of real time.
    ///
    /// Applies to every line the device sends, in order; `ms: 0` (or [`Fault::Clear`]) ends it.
    DelayReplies { ms: u64 },
    /// Close every link as if the cable was pulled.
    ///
    /// The device itself keeps running (a move in progress finishes); new links can attach.
    Disconnect,
    /// Send this line unprompted (noise, a late `Ok`, a boot banner).
    SpuriousLine { text: String },
    /// Answer the next command with this error line instead of executing it.
    RejectNext { line: String },
    /// Back to normal behaviour.
    Clear,
}

/// The models [`Simulator::spawn`] accepts.
const MODELS: [&str; 9] = [
    "delta-x-3",
    "delta-x-2",
    "delta-x-s-d400",
    "delta-x-s-d600",
    "delta-x-s-d800",
    "x-conveyor",
    "x-encoder",
    "slider-x",
    "elbot",
];

/// Shuts the device down when the last [`Simulator`] clone and the last link are gone.
struct Handle {
    shared: Arc<engine::Shared>,
}

impl Drop for Handle {
    fn drop(&mut self) {
        self.shared.handle_dropped();
    }
}

/// Handle to one simulated device. The device lives until `shutdown` or until the handle and
/// all its links are dropped.
#[derive(Clone)]
pub struct Simulator {
    inner: Arc<Handle>,
}

impl Simulator {
    /// Profile ids this crate can simulate (`delta-x-3`, `delta-x-2`, `delta-x-s-d400`,
    /// `delta-x-s-d600`, `delta-x-s-d800`, `x-conveyor`, `x-encoder`, `slider-x`, `elbot`).
    pub fn models() -> Vec<&'static str> {
        MODELS.to_vec()
    }

    /// Start a simulated device. `notFound` for an unknown model. Needs a tokio runtime.
    ///
    /// The documentation leaves a few behaviours open ("Open conflicts" in
    /// `docs/reference/devices/README.md`). The simulator follows what a real robot did where
    /// one was observed, and the maker's site elsewhere; the other reading can be chosen per
    /// device by appending options to the model id, for example
    /// `delta-x-2?position=lettered&m501=factory`:
    ///
    /// | Option | Values (default first for Delta X 2 / Delta X 3) | Meaning |
    /// |---|---|---|
    /// | `position` | `comma` / `lettered` | `Position` as `x,y,z` (a real Delta X 2) or `X.. Y.. Z.. W..` (Delta X 2 only) |
    /// | `m501` | X2: `load`, X3: `factory` | what `M501` does; `M502` does the other |
    /// | `ok` | X2: `early`, X3: `end` | `Ok` about 50 ms before a move ends, or at its end (Delta X 2 only) |
    /// | `g2` | X2: `cw`, X3: `ccw` | direction of `G2`; `G3` is the other (Delta X 2 only) |
    /// | `infor` | `silent` / `reply` | whether `Infor` is answered; a real Delta X 2 stays silent (Delta X 2 only) |
    /// | `emergency` | `reply` / `reply` | `ignore`: `Emergency:…` lines get no answer and do nothing, like Delta X 2 firmware before February 2024 (a real one, observed) |
    ///
    /// Delta X S takes `axes=3..6`, `position=comma|lettered` and
    /// `firmware=modern|legacy|legacy-no-ethernet`. Legacy simulates a secondary
    /// link missing the G93 reply. The no-Ethernet variant also uses Queue:Clear.
    ///
    /// `invalidArgument` for an unknown option or a `time_scale` that is not a positive number.
    pub fn spawn(model: &str, options: SimOptions) -> Result<Simulator> {
        Self::start(model, options, false)
    }

    /// A program preview checks Elbot joint speeds before any simulated slowdown.
    pub fn spawn_for_dry_run(model: &str, options: SimOptions) -> Result<Simulator> {
        Self::start(model, options, true)
    }

    fn start(model: &str, options: SimOptions, dry_run: bool) -> Result<Simulator> {
        if !(options.time_scale.is_finite() && options.time_scale > 0.0) {
            return Err(Error::invalid(format!(
                "time_scale must be a positive number, not {}",
                options.time_scale
            )));
        }
        let (id, device) = build(model, &options, dry_run)?;
        let shared = engine::Shared::start(id.to_string(), device, options.time_scale)?;
        Ok(Simulator {
            inner: Arc::new(Handle { shared }),
        })
    }

    /// Attach a host over an in-memory link (what the app uses for `LinkConfig::Simulated`).
    ///
    /// Several hosts may attach; a reply goes to the link that sent the command.
    pub fn connect(&self) -> OpenLink {
        self.inner.shared.connect()
    }

    /// Also serve the device on a TCP port (`127.0.0.1:0` picks a free port). Returns the
    /// bound address.
    pub async fn serve_tcp(&self, addr: &str) -> Result<SocketAddr> {
        self.inner.shared.serve_tcp(addr).await
    }

    /// Also serve the device on a pseudo-terminal; returns the path to open as a serial port.
    #[cfg(unix)]
    pub fn serve_pty(&self) -> Result<std::path::PathBuf> {
        self.inner.shared.serve_pty()
    }

    pub fn inject(&self, fault: Fault) {
        self.inner.shared.inject(fault);
    }

    /// Change a simulated physical input, as wiring or a moving belt would.
    ///
    /// | Model | Name | Value |
    /// |---|---|---|
    /// | `delta-x-3`, `delta-x-2` | `I0`…`I3` | digital input level, 0 or 1 |
    /// | `delta-x-3`, `delta-x-2` | `A0`, `A1` | analog input, 0–1023 |
    /// | `delta-x-s-*` | `I0`…`I5` | digital input level, 0 or 1 (`I4`, `I5` are the E-stop pins) |
    /// | `delta-x-s-*` | `A0`, `A1` | analog input, 0–4095 |
    /// | `x-conveyor`, `x-encoder` | `I0`…`I3` | dedicated input level, 0 or 1 |
    /// | `x-conveyor`, `x-encoder` | `encoderA`, `encoderB` | encoder channel level (`M316 2`) |
    /// | `x-conveyor`, `x-encoder` | `belt` | speed in mm/s of a belt moved by something else |
    /// | `elbot` | `I0`…`I9`, `A0`…`A3`, `T0`, `T1` | inputs of the arm (analog 0–4095) and of its tool flange |
    /// | `elbot` | `estop` | the emergency-stop button, 1 pressed, 0 released |
    /// | `elbot` | `fault` | a drive faults: the node, 1 to 6 (cleared by `M208`) |
    ///
    /// `invalidArgument` for a name the model does not have.
    pub fn set_input(&self, name: &str, value: f64) -> Result<()> {
        self.inner.shared.set_input(name, value)
    }

    /// Internal state for assertions and debugging: position, homed, modes, outputs… as JSON.
    ///
    /// Every model reports `model`, `kind` (`robot`, `conveyor` or `slider`), `homed`,
    /// `position`, `queueLength`, `running`, `links`, `deviceTimeMs`, `timeScale`, `faults` and
    /// `counters`; the rest depends on the kind.
    pub fn snapshot(&self) -> serde_json::Value {
        self.inner.shared.snapshot()
    }

    pub fn shutdown(&self) {
        self.inner.shared.shutdown();
    }
}

/// A self-contained simulated device behind one link: it is created for this link and shuts
/// down when the host closes it (like power-cycling the device on every connect).
pub fn open_link(model: &str, options: SimOptions) -> Result<OpenLink> {
    let simulator = Simulator::spawn(model, options)?;
    // The link keeps the device alive once the handle is gone.
    Ok(simulator.connect())
}

/// Build the device for `<id>` or `<id>?key=value&key=value`.
fn build(
    spec: &str,
    options: &SimOptions,
    dry_run: bool,
) -> Result<(&'static str, Box<dyn device::Device>)> {
    let (id, query) = match spec.split_once('?') {
        Some((id, query)) => (id, query),
        None => (spec, ""),
    };
    let Some(id) = MODELS.into_iter().find(|known| *known == id) else {
        return Err(Error::not_found(format!("simulator model {id}")));
    };
    let mut settings = Vec::new();
    for pair in query.split('&').filter(|pair| !pair.is_empty()) {
        let Some(setting) = pair.split_once('=') else {
            return Err(Error::invalid(format!(
                "simulator option {pair} must be written key=value"
            )));
        };
        settings.push(setting);
    }
    let robot = |model: robot::Model| -> Result<Box<dyn device::Device>> {
        let mut quirks = robot::Quirks::for_model(model);
        for (key, value) in &settings {
            quirks.set(key, value)?;
        }
        Ok(Box::new(robot::Robot::new(
            model,
            quirks,
            options.start_homed,
        )))
    };
    let robot_xs = |size: robot_xs::Size| -> Result<Box<dyn device::Device>> {
        let mut quirks = robot_xs::Quirks::new();
        for (key, value) in &settings {
            quirks.set(key, value)?;
        }
        Ok(Box::new(robot_xs::RobotXs::new(
            size,
            quirks,
            options.start_homed,
        )))
    };
    let plain = |device: Box<dyn device::Device>| match settings.first() {
        Some((key, _)) => Err(Error::invalid(format!(
            "simulator model {id} has no option {key}"
        ))),
        None => Ok(device),
    };
    let device = match id {
        "delta-x-3" => robot(robot::Model::X3)?,
        "delta-x-2" => robot(robot::Model::X2)?,
        "delta-x-s-d400" => robot_xs(robot_xs::Size::D400)?,
        "delta-x-s-d600" => robot_xs(robot_xs::Size::D600)?,
        "delta-x-s-d800" => robot_xs(robot_xs::Size::D800)?,
        "x-conveyor" => plain(Box::new(conveyor::Conveyor::new(
            conveyor::Persona::Conveyor,
        )))?,
        "x-encoder" => plain(Box::new(conveyor::Conveyor::new(
            conveyor::Persona::Encoder,
        )))?,
        "elbot" => plain(Box::new(robot_elbot::Elbot::new(dry_run)))?,
        _ => plain(Box::new(slider::Slider::new(options.start_homed)))?,
    };
    Ok((id, device))
}
