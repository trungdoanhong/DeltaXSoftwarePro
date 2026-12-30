//! Test rig: a tiny line dialect, its profiles, and scripted fake devices on `memory_link`.
//!
//! The dialect (host → device ⇒ device → host):
//!
//! | line              | reply                              | completion | class  |
//! |-------------------|------------------------------------|------------|--------|
//! | `Hello`           | `World`                            | handshake  |        |
//! | `IsBelt`          | `YesBelt`                          | handshake  |        |
//! | `INFO`            | `Model: T1`, `FW: 1.0`, `Ok`       | ack        | query  |
//! | `POS`             | `POS:x,y,z` (no `Ok`)              | reply      | query  |
//! | `MOVE x y z`      | `Ok`                               | ack        | motion |
//! | `JOG <axis> <mm>` | `Ok`                               | ack        | motion |
//! | `HOME`            | `Ok`                               | ack        | motion |
//! | `NOP`             | nothing                            | immediate  | change |
//! | `LEARN`           | `Ok`, then the app asks `POS`      | ack        | change |
//! | `STOP`            | nothing (the stop line)            | —          |        |
//! | anything else     | `Ok`                               | ack        | change |
//!
//! `ERR:<text>` fails the command in flight; `EVT:<text>` and a `POS:` nobody asked for
//! are unsolicited.

use crate::DeviceManager;
use async_trait::async_trait;
use deltax_contract::*;
use parking_lot::Mutex;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{broadcast, mpsc};

pub(crate) const ROBOT: &str = "test-robot";
pub(crate) const BELT: &str = "test-belt";
pub(crate) const RAW: &str = "test-raw";

// ───────────────────────────── protocol ─────────────────────────────

pub(crate) struct TestProtocol {
    info: ProfileInfo,
    hello: (&'static str, &'static str),
    identify: bool,
    stop: Vec<&'static str>,
}

fn profile_info(id: &str, name: &str, kind: DeviceKind, motion: Option<MotionCaps>) -> ProfileInfo {
    ProfileInfo {
        id: id.to_string(),
        name: name.to_string(),
        kind,
        family: "test".to_string(),
        description: String::new(),
        docs_url: None,
        baud: 115_200,
        tcp: None,
        axes: vec![Axis::X, Axis::Y, Axis::Z],
        workspace: None,
        motion,
        end_effectors: Vec::new(),
        tools: Vec::new(),
        digital_inputs: 0,
        digital_outputs: 0,
        analog_inputs: 0,
        pwm_outputs: 0,
        conveyor_modes: Vec::new(),
        simulated: false,
        travel: None,
        geometry: None,
        confirm: Vec::new(),
        joints: Vec::new(),
        ready_pose: Vec::new(),
    }
}

impl TestProtocol {
    fn robot() -> Self {
        let cautious = MotionParams {
            feed: Some(20.0),
            ..MotionParams::default()
        };
        Self {
            info: profile_info(
                ROBOT,
                "Test Robot",
                DeviceKind::Robot,
                Some(MotionCaps {
                    max: MotionParams::default(),
                    default: MotionParams::default(),
                    cautious,
                    min_step: 0.5,
                }),
            ),
            hello: ("Hello", "World"),
            identify: true,
            stop: vec!["STOP"],
        }
    }

    fn belt() -> Self {
        Self {
            info: profile_info(BELT, "Test Belt", DeviceKind::Conveyor, None),
            hello: ("IsBelt", "YesBelt"),
            identify: false,
            stop: vec!["STOP"],
        }
    }

    /// No handshake, no identity, no connect lines, no stop line.
    fn raw() -> Self {
        Self {
            info: profile_info(RAW, "Raw Device", DeviceKind::Generic, None),
            hello: ("", ""),
            identify: false,
            stop: Vec::new(),
        }
    }

    fn line(
        &self,
        text: impl Into<String>,
        class: CommandClass,
        safety: &SafetySettings,
    ) -> Outgoing {
        let text = text.into();
        let completion = match text.split_whitespace().next() {
            Some("POS") => Completion::Reply,
            Some("NOP") => Completion::Immediate,
            _ => Completion::Ack,
        };
        Outgoing {
            line: text,
            completion,
            timeout_ms: match class {
                CommandClass::Motion => safety.motion_timeout_ms,
                _ => safety.command_timeout_ms,
            },
            class,
            payload: None,
        }
    }

    fn require_home(&self, ctx: &EncodeCtx<'_>) -> Result<()> {
        let homed = ctx
            .state
            .robot
            .as_ref()
            .is_some_and(|r| r.homed == HomeState::Homed);
        if ctx.safety.require_home && !homed {
            return Err(Error::new(ErrorCode::NotHomed, "home the robot first"));
        }
        Ok(())
    }
}

impl Protocol for TestProtocol {
    fn info(&self) -> &ProfileInfo {
        &self.info
    }

    /// A move that ends in `KEEP` runs only while `BEAT` comes every 20 ms.
    fn keep_alive(&self, line: &str) -> Option<(String, u64)> {
        let watched = line.starts_with("MOVE") && line.trim_end().ends_with(" KEEP");
        watched.then(|| ("BEAT".to_string(), 20))
    }

    fn initial_state(&self) -> DeviceState {
        match self.info.kind {
            DeviceKind::Robot => DeviceState {
                robot: Some(RobotState {
                    absolute: true,
                    ..RobotState::default()
                }),
                ..DeviceState::default()
            },
            DeviceKind::Conveyor => DeviceState {
                conveyor: Some(ConveyorState::default()),
                ..DeviceState::default()
            },
            _ => DeviceState::default(),
        }
    }

    fn handshake(&self) -> ProbeStep {
        ProbeStep {
            send: self.hello.0.to_string(),
            expect: self.hello.1.to_string(),
            kind: self.info.kind,
            profile: self.info.id.clone(),
            timeout_ms: 100,
        }
    }

    fn identify(&self) -> Vec<Outgoing> {
        if !self.identify {
            return Vec::new();
        }
        vec![Outgoing {
            line: "INFO".to_string(),
            completion: Completion::Ack,
            timeout_ms: 100,
            class: CommandClass::Query,
            payload: None,
        }]
    }

    fn on_identity(&self, identity: &mut DeviceIdentity, query: &str, replies: &[String]) {
        identity
            .extra
            .insert(format!("{query}.lines"), replies.len().to_string());
        for reply in replies {
            if let Some(model) = reply.strip_prefix("Model:") {
                identity.model = Some(model.trim().to_string());
            }
            if let Some(firmware) = reply.strip_prefix("FW:") {
                identity.firmware = Some(firmware.trim().to_string());
            }
        }
    }

    fn on_connect(&self, safety: &SafetySettings, _options: &DeviceOptions) -> Vec<Outgoing> {
        if self.info.kind != DeviceKind::Robot {
            return Vec::new();
        }
        let mut lines = vec![self.line("POS", CommandClass::Query, safety)];
        if safety.cautious_motion {
            lines.push(self.line("SPEED 10", CommandClass::Change, safety));
        }
        lines
    }

    fn encode(&self, action: &DeviceAction, ctx: &EncodeCtx<'_>) -> Result<Vec<Outgoing>> {
        let safety = ctx.safety;
        if self.info.kind != DeviceKind::Robot {
            return Err(Error::unsupported("only the test robot has typed actions"));
        }
        match action {
            DeviceAction::Home => Ok(vec![self.line("HOME", CommandClass::Motion, safety)]),
            DeviceAction::Jog { axis, distance, .. } => {
                self.require_home(ctx)?;
                Ok(vec![self.line(
                    format!("JOG {axis:?} {distance:.3}"),
                    CommandClass::Motion,
                    safety,
                )])
            }
            DeviceAction::QueryPosition => Ok(vec![self.line("POS", CommandClass::Query, safety)]),
            DeviceAction::SetEndEffector { on, .. } => Ok(vec![self.line(
                format!("TOOL {}", u8::from(*on)),
                CommandClass::Change,
                safety,
            )]),
            DeviceAction::SetMotion { motion } => {
                let mut lines = Vec::new();
                if let Some(feed) = motion.feed {
                    lines.push(self.line(format!("SPEED {feed}"), CommandClass::Change, safety));
                }
                if let Some(accel) = motion.accel {
                    lines.push(self.line(format!("ACCEL {accel}"), CommandClass::Change, safety));
                }
                Ok(lines)
            }
            _ => Err(Error::unsupported("not in the test dialect")),
        }
    }

    fn prepare_raw(&self, line: &str, ctx: &EncodeCtx<'_>) -> Result<Outgoing> {
        if line.len() > 40 {
            return Err(Error::invalid("line too long"));
        }
        let class = match line.split_whitespace().next() {
            Some("POS" | "INFO") => CommandClass::Query,
            Some("MOVE" | "JOG") => {
                self.require_home(ctx)?;
                CommandClass::Motion
            }
            Some("HOME") => CommandClass::Motion,
            _ => CommandClass::Change,
        };
        Ok(self.line(line, class, ctx.safety))
    }

    fn on_sent(&self, state: &mut DeviceState, line: &str) {
        if let Some(robot) = state.robot.as_mut() {
            match line.split_whitespace().next() {
                Some("MOVE" | "JOG") => robot.moving = true,
                Some("HOME") => {
                    robot.moving = true;
                    robot.homed = HomeState::Homing;
                }
                _ => {}
            }
        }
    }

    fn on_line(&self, state: &mut DeviceState, in_flight: Option<&str>, line: &str) -> LineClass {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("POS:") {
            let numbers: Vec<f64> = rest
                .split(',')
                .filter_map(|n| n.trim().parse().ok())
                .collect();
            if let (Some(robot), [x, y, z]) = (state.robot.as_mut(), numbers.as_slice()) {
                robot.position = Some(Position {
                    x: *x,
                    y: *y,
                    z: *z,
                    ..Position::default()
                });
            }
            return if in_flight == Some("POS") {
                LineClass::Data { done: true }
            } else {
                LineClass::Unsolicited
            };
        }
        let Some(command) = in_flight else {
            return LineClass::Unsolicited;
        };
        if let Some(message) = line.strip_prefix("ERR:") {
            return LineClass::Error {
                message: message.trim().to_string(),
            };
        }
        if line.eq_ignore_ascii_case("ok") {
            return if command == "POS" {
                LineClass::Unsolicited
            } else {
                LineClass::Ack
            };
        }
        if command == "INFO" && line.contains(':') {
            return LineClass::Data { done: false };
        }
        LineClass::Unsolicited
    }

    fn on_complete(&self, state: &mut DeviceState, line: &str, ok: bool) {
        let Some(robot) = state.robot.as_mut() else {
            return;
        };
        let mut words = line.split_whitespace();
        match words.next() {
            Some("MOVE" | "JOG") => robot.moving = false,
            Some("HOME") => {
                robot.moving = false;
                robot.homed = if ok {
                    HomeState::Homed
                } else {
                    HomeState::Unknown
                };
                robot.position_trusted = ok;
            }
            Some("SPEED") if ok => robot.motion.feed = words.next().and_then(|n| n.parse().ok()),
            _ => {}
        }
    }

    fn follow_up(
        &self,
        _state: &DeviceState,
        line: &str,
        safety: &SafetySettings,
    ) -> Vec<Outgoing> {
        if line != "LEARN" {
            return Vec::new();
        }
        // A mode line, a query, and a motion that the broker must refuse to send.
        vec![
            self.line("SPEED 10", CommandClass::Change, safety),
            Outgoing {
                line: "POS".to_string(),
                completion: Completion::Reply,
                timeout_ms: 0,
                class: CommandClass::Query,
                payload: None,
            },
            self.line("MOVE 1", CommandClass::Motion, safety),
        ]
    }

    fn on_uncertain(&self, state: &mut DeviceState) {
        if let Some(robot) = state.robot.as_mut() {
            robot.moving = false;
            robot.position_trusted = false;
            robot.homed = HomeState::Unknown;
        }
    }

    fn stop_lines(&self) -> Vec<Outgoing> {
        self.stop
            .iter()
            .map(|line| Outgoing {
                line: line.to_string(),
                completion: Completion::Immediate,
                timeout_ms: 100,
                class: CommandClass::Change,
                payload: None,
            })
            .collect()
    }

    fn reference(&self) -> Vec<ReferenceItem> {
        Vec::new()
    }
}

pub(crate) struct TestProfiles {
    protocols: Vec<Arc<TestProtocol>>,
}

impl TestProfiles {
    fn new() -> Self {
        Self {
            protocols: vec![
                Arc::new(TestProtocol::robot()),
                Arc::new(TestProtocol::belt()),
                Arc::new(TestProtocol::raw()),
            ],
        }
    }
}

impl ProfileSource for TestProfiles {
    fn list(&self) -> Vec<ProfileInfo> {
        self.protocols.iter().map(|p| p.info.clone()).collect()
    }

    fn get(&self, profile_id: &str) -> Option<Arc<dyn Protocol>> {
        self.protocols
            .iter()
            .find(|p| p.info.id == profile_id)
            .map(|p| p.clone() as Arc<dyn Protocol>)
    }

    fn probe_steps(&self) -> Vec<ProbeStep> {
        // The raw profile has no handshake: it must be skipped by `probe`.
        self.protocols.iter().map(|p| p.handshake()).collect()
    }

    fn match_profile(&self, kind: DeviceKind, identity: &DeviceIdentity) -> Option<String> {
        match kind {
            DeviceKind::Robot if identity.model.as_deref() == Some("T1") => Some(ROBOT.to_string()),
            DeviceKind::Robot if identity.model.as_deref() == Some("T2") => {
                Some("second-robot".into())
            }
            DeviceKind::Conveyor => Some(BELT.to_string()),
            _ => None,
        }
    }
}

// ───────────────────────────── fake devices ─────────────────────────────

/// How a fake device behaves. Tests change it at any time.
#[derive(Clone)]
pub(crate) struct Script {
    /// Lines printed when the port opens.
    pub(crate) banner: Vec<String>,
    /// Reply to `Hello`; `None` = silent.
    pub(crate) hello: Option<String>,
    /// Ignore this many `Hello`s first (a board that is still booting).
    pub(crate) skip_hello: u32,
    /// Wait this long before answering `Hello`.
    pub(crate) hello_delay_ms: u64,
    /// Answer `IsBelt` (the device is a belt).
    pub(crate) belt: bool,
    pub(crate) info: Vec<String>,
    pub(crate) pos: String,
    /// First words that get no reply at all.
    pub(crate) hold: HashSet<String>,
    /// First words answered with `ERR:`.
    pub(crate) reject: HashSet<String>,
    /// How long `MOVE` / `JOG` / `HOME` take before their `Ok`.
    pub(crate) move_ms: u64,
}

impl Default for Script {
    fn default() -> Self {
        Self {
            banner: Vec::new(),
            hello: Some("World".to_string()),
            skip_hello: 0,
            hello_delay_ms: 0,
            belt: false,
            info: vec!["Model: T1".to_string(), "FW: 1.0".to_string()],
            pos: "POS:1,2,3".to_string(),
            hold: HashSet::new(),
            reject: HashSet::new(),
            move_ms: 0,
        }
    }
}

impl Script {
    /// `(delay before replying, replies)`.
    fn answer(&mut self, line: &str) -> (u64, Vec<String>) {
        let word = line.split_whitespace().next().unwrap_or("");
        if self.hold.contains(word) {
            return (0, Vec::new());
        }
        if self.reject.contains(word) {
            return (0, vec![format!("ERR: {word} refused")]);
        }
        match word {
            "Hello" => {
                if self.skip_hello > 0 {
                    self.skip_hello -= 1;
                    return (0, Vec::new());
                }
                (self.hello_delay_ms, self.hello.iter().cloned().collect())
            }
            "IsBelt" => (
                0,
                if self.belt {
                    vec!["YesBelt".to_string()]
                } else {
                    Vec::new()
                },
            ),
            "INFO" => {
                let mut lines = self.info.clone();
                lines.push("Ok".to_string());
                (0, lines)
            }
            "POS" => (0, vec![self.pos.clone()]),
            "STOP" | "NOP" | "BEAT" => (0, Vec::new()),
            "MOVE" | "JOG" | "HOME" => (self.move_ms, vec!["Ok".to_string()]),
            _ => (0, vec!["Ok".to_string()]),
        }
    }
}

/// The device end of one opened link.
pub(crate) struct FakeDevice {
    peer: MemoryPeer,
    received: Mutex<Vec<String>>,
}

impl FakeDevice {
    /// The device says something.
    pub(crate) async fn say(&self, line: &str) {
        assert!(self.peer.send(line).await, "the host side is gone");
    }

    /// The cable is pulled.
    pub(crate) async fn unplug(&self) {
        self.peer.disconnect("unplugged").await;
    }

    /// The host closed the link (or the cable was pulled).
    pub(crate) fn is_closed(&self) -> bool {
        self.peer.is_closed()
    }

    /// Every line the host wrote on this link, in order.
    pub(crate) fn received(&self) -> Vec<String> {
        self.received.lock().clone()
    }

    /// How many received lines start with `word`.
    pub(crate) fn count(&self, word: &str) -> usize {
        self.received
            .lock()
            .iter()
            .filter(|line| line.split_whitespace().next() == Some(word))
            .count()
    }
}

/// A line sink whose `close` can be made to hang (a driver that never returns).
struct TestSink {
    inner: Arc<dyn LineSink>,
    stuck_close: Arc<AtomicBool>,
}

#[async_trait]
impl LineSink for TestSink {
    async fn send_line(&self, line: &str) -> Result<()> {
        self.inner.send_line(line).await
    }

    async fn close(&self) {
        if self.stuck_close.load(Ordering::SeqCst) {
            std::future::pending::<()>().await;
        }
        self.inner.close().await;
    }
}

/// Opens in-memory links to scripted devices, one script per port name.
pub(crate) struct FakeLinks {
    scripts: Mutex<HashMap<String, Arc<Mutex<Script>>>>,
    devices: Mutex<HashMap<String, Vec<Arc<FakeDevice>>>>,
    /// When set, `open` fails with this.
    pub(crate) open_error: Mutex<Option<Error>>,
    /// When set, closing a link never returns.
    pub(crate) stuck_close: Arc<AtomicBool>,
}

impl FakeLinks {
    fn new() -> Self {
        Self {
            scripts: Mutex::new(HashMap::new()),
            devices: Mutex::new(HashMap::new()),
            open_error: Mutex::new(None),
            stuck_close: Arc::new(AtomicBool::new(false)),
        }
    }

    fn script_of(&self, port: &str) -> Arc<Mutex<Script>> {
        self.scripts
            .lock()
            .entry(port.to_string())
            .or_default()
            .clone()
    }

    /// Change how the device on `port` behaves (now and for later sessions).
    pub(crate) fn script(&self, port: &str, change: impl FnOnce(&mut Script)) {
        change(&mut self.script_of(port).lock());
    }

    /// The device end of the newest link opened on `port`.
    pub(crate) fn device(&self, port: &str) -> Arc<FakeDevice> {
        self.devices
            .lock()
            .get(port)
            .and_then(|sessions| sessions.last().cloned())
            .unwrap_or_else(|| panic!("no link was opened on {port}"))
    }

    pub(crate) fn has_device(&self, port: &str) -> bool {
        self.devices.lock().contains_key(port)
    }

    /// How many links were opened on `port` so far.
    pub(crate) fn sessions(&self, port: &str) -> usize {
        self.devices.lock().get(port).map_or(0, Vec::len)
    }
}

pub(crate) fn serial(port: &str) -> LinkConfig {
    LinkConfig::Serial {
        port: port.to_string(),
        baud: 115_200,
    }
}

#[async_trait]
impl LinkOpener for FakeLinks {
    async fn open(&self, config: &LinkConfig) -> Result<OpenLink> {
        if let Some(error) = self.open_error.lock().clone() {
            return Err(error);
        }
        let port = match config {
            LinkConfig::Serial { port, .. } => port.clone(),
            LinkConfig::Tcp { host, .. } | LinkConfig::ModbusTcp { host, .. } => host.clone(),
            LinkConfig::ModbusRtu { port, .. } => port.clone(),
            LinkConfig::Simulated { model } => model.clone(),
        };
        let (link, mut peer) = memory_link(format!("fake {port}"));
        let mut from_host = std::mem::replace(&mut peer.from_host, mpsc::unbounded_channel().1);
        let device = Arc::new(FakeDevice {
            peer,
            received: Mutex::new(Vec::new()),
        });
        self.devices
            .lock()
            .entry(port.clone())
            .or_default()
            .push(device.clone());
        let script = self.script_of(&port);
        tokio::spawn(async move {
            let banner = script.lock().banner.clone();
            for line in banner {
                device.peer.send(line).await;
            }
            while let Some(line) = from_host.recv().await {
                device.received.lock().push(line.clone());
                let (delay, replies) = script.lock().answer(&line);
                if delay > 0 {
                    tokio::time::sleep(Duration::from_millis(delay)).await;
                }
                for reply in replies {
                    device.peer.send(reply).await;
                }
            }
        });
        Ok(OpenLink {
            tx: Arc::new(TestSink {
                inner: link.tx,
                stuck_close: self.stuck_close.clone(),
            }),
            rx: link.rx,
            description: link.description,
            simulated: link.simulated,
        })
    }
}

// ───────────────────────────── the rig ─────────────────────────────

pub(crate) struct Rig {
    pub(crate) mgr: Arc<DeviceManager>,
    pub(crate) links: Arc<FakeLinks>,
    pub(crate) cell: Arc<dyn CellGate>,
    events: broadcast::Receiver<CoreEvent>,
}

/// Short limits; homing gate, cautious motion and speed cap off unless a test turns them on.
pub(crate) fn test_safety() -> SafetySettings {
    SafetySettings {
        require_home: false,
        cautious_motion: false,
        command_timeout_ms: 200,
        motion_timeout_ms: 400,
        auto_probe_ports: false,
        ..SafetySettings::default()
    }
}

impl Rig {
    pub(crate) fn new() -> Self {
        let bus = Bus::new();
        let links = Arc::new(FakeLinks::new());
        let events = bus.subscribe();
        let mgr = DeviceManager::new(bus, links.clone(), Arc::new(TestProfiles::new()));
        mgr.set_safety(test_safety());
        let cell = mgr.cell();
        Self {
            mgr,
            links,
            cell,
            events,
        }
    }

    /// Add a device of `profile` on `port`; returns its id.
    pub(crate) fn add(&self, profile: &str, port: &str) -> String {
        let kind = match profile {
            ROBOT => DeviceKind::Robot,
            BELT => DeviceKind::Conveyor,
            _ => DeviceKind::Generic,
        };
        if profile == BELT {
            self.links.script(port, |s| {
                s.belt = true;
                s.hello = None;
            });
        }
        self.mgr
            .add(NewDevice {
                name: None,
                kind,
                profile: profile.to_string(),
                link: serial(port),
            })
            .expect("add")
            .config
            .id
    }

    /// Add and connect; returns the device id.
    pub(crate) async fn connected(&self, profile: &str, port: &str) -> String {
        let id = self.add(profile, port);
        self.mgr.connect(&id).await.expect("connect");
        id
    }

    pub(crate) fn info(&self, id: &str) -> DeviceInfo {
        self.mgr.device(id).expect("device")
    }

    pub(crate) fn record(&self, id: CommandId) -> CommandRecord {
        self.mgr.command(id).expect("command")
    }

    pub(crate) fn mode(&self) -> CellMode {
        self.mgr.cell_state().mode
    }

    /// Every event since the last call.
    pub(crate) fn drain(&mut self) -> Vec<CoreEvent> {
        let mut events = Vec::new();
        loop {
            match self.events.try_recv() {
                Ok(event) => events.push(event),
                Err(broadcast::error::TryRecvError::Lagged(_)) => continue,
                Err(_) => return events,
            }
        }
    }

    /// The cell modes announced since the last `drain`, in order.
    pub(crate) fn cell_modes(&mut self) -> Vec<CellMode> {
        self.drain()
            .into_iter()
            .filter_map(|event| match event {
                CoreEvent::Cell { cell } => Some(cell.mode),
                _ => None,
            })
            .collect()
    }

    pub(crate) fn log(&self, device: Option<&str>) -> Vec<LogLine> {
        self.mgr
            .log_query(&LogQuery {
                device: device.map(str::to_string),
                limit: 10_000,
                ..LogQuery::default()
            })
            .lines
    }

    /// The newest command with this text.
    pub(crate) fn command_with(&self, text: &str) -> CommandRecord {
        (1..)
            .map_while(|id| self.mgr.command(id))
            .filter(|record| record.text == text)
            .last()
            .unwrap_or_else(|| panic!("no command `{text}`"))
    }

    /// Wait until a command reaches `state`.
    pub(crate) async fn command_is(&self, id: CommandId, state: CommandState) {
        until(&format!("command {id} to be {state:?}"), || {
            self.mgr.command(id).is_some_and(|r| r.state == state)
        })
        .await;
    }
}

pub(crate) fn request(device: &str, text: &str, origin: CommandOrigin) -> CommandRequest {
    CommandRequest {
        device: device.to_string(),
        text: text.to_string(),
        origin,
        timeout_ms: None,
    }
}

pub(crate) fn script(program: &str) -> CommandOrigin {
    CommandOrigin::Script {
        program: program.to_string(),
    }
}

pub(crate) fn code<T: std::fmt::Debug>(result: Result<T>) -> ErrorCode {
    result.expect_err("expected an error").code
}

/// Poll `condition` in 1 ms steps of (virtual) time. Panics after 5 s.
pub(crate) async fn until(what: &str, mut condition: impl FnMut() -> bool) {
    for _ in 0..5_000 {
        if condition() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    panic!("timed out waiting for {what}");
}

pub(crate) async fn sleep_ms(ms: u64) {
    tokio::time::sleep(Duration::from_millis(ms)).await;
}
