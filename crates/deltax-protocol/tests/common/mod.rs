//! A tiny stand-in for the device runtime: it drives a [`Protocol`] exactly through the
//! trait (encode / prepare_raw → on_sent → on_line → on_complete) and keeps the state the
//! protocol asks its caller to own. No port, no clock.
#![allow(dead_code)]

use deltax_contract::{
    Axis, CommandOrigin, Completion, ConveyorState, DeviceAction, DeviceOptions, DeviceState,
    EncodeCtx, EncoderState, ErrorCode, LineClass, MotionParams, Outgoing, PositionTarget,
    ProfileSource, Protocol, Result, RobotState, SafetySettings, SliderState,
};
use deltax_protocol::ProfileRegistry;
use std::sync::Arc;

/// Longest line each built-in profile accepts (the `wire.max_line_len` of its file).
pub const LINE_LIMITS: [(&str, usize); 11] = [
    ("delta-x-3", 79),
    ("delta-x-2", 79),
    ("delta-x-s-d400", 79),
    ("delta-x-s-d600", 79),
    ("delta-x-s-d800", 79),
    ("x-conveyor", 128),
    ("desktop-conveyor", 128),
    ("x-encoder", 128),
    ("slider-x", 79),
    ("generic", 1024),
    ("elbot", 200),
];

pub fn registry() -> ProfileRegistry {
    ProfileRegistry::builtin()
}

/// How a command ended.
#[derive(Clone, Debug, PartialEq)]
pub enum End {
    Ok,
    Failed(String),
    /// No completing line arrived (the runtime would time out).
    Pending,
}

/// The Elbot ready pose, with joint 5 at -90 degrees.
pub const ELBOT_READY: &str = "+000.000,+740.000,+760.000,+180.000,+000.000,+000.000";

/// What a healthy Elbot answers to `M463`: six drives on, nothing latched.
pub const HEALTHY_DRIVES: &str = "MotorState:axes=6 status_words=[0x1637,0x1637,0x1637,0x1637,0x1637,0x1637] valid=[1,1,1,1,1,1] fault=0 maintenance_disabled=0 config_pending=0 estop_latched=0 estop_pressed=0 motion_stop=0 robot_stop=0 busy=0";

pub struct Rig {
    pub protocol: Arc<dyn Protocol>,
    pub state: DeviceState,
    pub safety: SafetySettings,
    pub options: DeviceOptions,
    /// Every line written so far, in order.
    pub sent: Vec<String>,
    /// The device clock the next line is admitted at, seconds.
    pub now_s: f64,
}

impl Rig {
    pub fn new(profile: &str) -> Self {
        let protocol = registry()
            .get(profile)
            .unwrap_or_else(|| panic!("profile {profile} is not built in"));
        Self {
            state: protocol.initial_state(),
            protocol,
            safety: SafetySettings::default(),
            options: DeviceOptions::default(),
            sent: Vec::new(),
            now_s: 0.0,
        }
    }

    pub fn encode(&self, action: &DeviceAction) -> Result<Vec<Outgoing>> {
        self.protocol.encode(
            action,
            &EncodeCtx {
                state: &self.state,
                safety: &self.safety,
                options: &self.options,
                origin: &CommandOrigin::Manual,
                now_s: self.now_s,
                baud: None,
            },
        )
    }

    /// The wire lines of an action that must be accepted.
    /// One step of a firmware jog, as the hold sends it.
    pub fn firmware_jog(&self, step: &deltax_contract::FirmwareJog) -> Result<Vec<Outgoing>> {
        self.protocol.encode_firmware_jog(
            step,
            &EncodeCtx {
                state: &self.state,
                safety: &self.safety,
                options: &self.options,
                origin: &CommandOrigin::Manual,
                now_s: self.now_s,
                baud: None,
            },
        )
    }

    pub fn lines(&self, action: &DeviceAction) -> Vec<String> {
        match self.encode(action) {
            Ok(out) => out.into_iter().map(|o| o.line).collect(),
            Err(error) => panic!("{action:?} was refused: {error:?}"),
        }
    }

    /// The error code of an action that must be refused.
    pub fn refusal(&self, action: &DeviceAction) -> ErrorCode {
        match self.encode(action) {
            Ok(out) => panic!("{action:?} should be refused, got {out:?}"),
            Err(error) => error.code,
        }
    }

    pub fn raw(&self, line: &str) -> Result<Outgoing> {
        self.raw_from(line, &CommandOrigin::Manual)
    }

    /// Prepare a raw line as `origin` sends it.
    pub fn raw_from(&self, line: &str, origin: &CommandOrigin) -> Result<Outgoing> {
        self.protocol.prepare_raw(
            line,
            &EncodeCtx {
                state: &self.state,
                safety: &self.safety,
                options: &self.options,
                origin,
                now_s: self.now_s,
                baud: None,
            },
        )
    }

    /// Admit a raw line the way the device manager does (it may become several lines and
    /// change the state), at `now_s`.
    pub fn admit(&mut self, line: &str) -> Result<Vec<Outgoing>> {
        let mut next = self.state.clone();
        let out = self.protocol.admit_raw(
            line,
            &EncodeCtx {
                state: &self.state,
                safety: &self.safety,
                options: &self.options,
                origin: &CommandOrigin::Manual,
                now_s: self.now_s,
                baud: None,
            },
            &mut next,
        )?;
        self.state = next;
        Ok(out)
    }

    /// Admit a raw line (it must be accepted), write what it became, each answered `Ok`.
    /// Returns the written lines.
    pub fn run(&mut self, line: &str) -> Vec<String> {
        let out = match self.admit(line) {
            Ok(out) => out,
            Err(error) => panic!("{line:?} was refused: {error:?}"),
        };
        let mut written = Vec::new();
        for mut one in out {
            // Planned again for the moment it is written, as the device manager does.
            let before = self.state.clone();
            self.protocol.on_write(
                &mut self.state,
                &mut one,
                &EncodeCtx {
                    state: &before,
                    safety: &self.safety,
                    options: &self.options,
                    origin: &CommandOrigin::Manual,
                    now_s: self.now_s,
                    baud: None,
                },
            );
            let (classes, end) = self.exchange(&one, &["Ok"]);
            assert_eq!(end, End::Ok, "{} answered {classes:?}", one.line);
            written.push(one.line);
        }
        written
    }

    /// Encode a typed action (it must be accepted), write each line the way `run` does, each
    /// answered `Ok`. Returns the written lines.
    pub fn run_action(&mut self, action: &DeviceAction) -> Vec<String> {
        let out = match self.encode(action) {
            Ok(out) => out,
            Err(error) => panic!("{action:?} was refused: {error:?}"),
        };
        let mut written = Vec::new();
        for mut one in out {
            let before = self.state.clone();
            self.protocol.on_write(
                &mut self.state,
                &mut one,
                &EncodeCtx {
                    state: &before,
                    safety: &self.safety,
                    options: &self.options,
                    origin: &CommandOrigin::Manual,
                    now_s: self.now_s,
                    baud: None,
                },
            );
            let (classes, end) = self.exchange(&one, &["Ok"]);
            assert_eq!(end, End::Ok, "{} answered {classes:?}", one.line);
            written.push(one.line);
        }
        written
    }

    /// Write one line and feed the device's replies the way the runtime does.
    pub fn exchange(&mut self, out: &Outgoing, replies: &[&str]) -> (Vec<LineClass>, End) {
        self.protocol.on_sent(&mut self.state, &out.line);
        self.sent.push(out.line.clone());
        let mut end = End::Pending;
        if out.completion == Completion::Immediate {
            self.protocol.on_complete(&mut self.state, &out.line, true);
            end = End::Ok;
        }
        let mut classes = Vec::new();
        for reply in replies {
            let in_flight = (end == End::Pending).then_some(out.line.as_str());
            let class = self.protocol.on_line(&mut self.state, in_flight, reply);
            if end == End::Pending {
                match &class {
                    LineClass::Ack | LineClass::Data { done: true } => {
                        self.protocol.on_complete(&mut self.state, &out.line, true);
                        end = End::Ok;
                    }
                    LineClass::Error { message } => {
                        self.protocol.on_complete(&mut self.state, &out.line, false);
                        end = End::Failed(message.clone());
                    }
                    LineClass::Data { done: false } | LineClass::Unsolicited => {}
                }
            }
            classes.push(class);
        }
        (classes, end)
    }

    /// Prepare a raw line (it must be accepted), write it and feed the replies.
    pub fn send(&mut self, line: &str, replies: &[&str]) -> (Vec<LineClass>, End) {
        let out = match self.raw(line) {
            Ok(out) => out,
            Err(error) => panic!("{line:?} was refused: {error:?}"),
        };
        self.exchange(&out, replies)
    }

    /// Run a typed action: every line gets the replies at the same index and must succeed.
    /// Returns the lines that were written.
    pub fn act(&mut self, action: &DeviceAction, replies: &[&[&str]]) -> Vec<String> {
        let out = match self.encode(action) {
            Ok(out) => out,
            Err(error) => panic!("{action:?} was refused: {error:?}"),
        };
        assert_eq!(
            out.len(),
            replies.len(),
            "{action:?} became {:?}",
            out.iter().map(|o| &o.line).collect::<Vec<_>>()
        );
        for (line, replies) in out.iter().zip(replies) {
            // A typed action and the same lines typed by hand pass the same checks.
            assert_eq!(self.raw(&line.line).as_ref(), Ok(line), "{action:?}");
            let (classes, end) = self.exchange(line, replies);
            assert_eq!(end, End::Ok, "{} answered {classes:?}", line.line);
        }
        out.into_iter().map(|o| o.line).collect()
    }

    /// A line arriving while nothing is in flight.
    pub fn hear(&mut self, line: &str) -> LineClass {
        self.protocol.on_line(&mut self.state, None, line)
    }

    pub fn robot(&self) -> &RobotState {
        self.state.robot.as_ref().expect("robot state")
    }

    pub fn conveyor(&self) -> &ConveyorState {
        self.state.conveyor.as_ref().expect("conveyor state")
    }

    pub fn encoder(&self) -> &EncoderState {
        self.state.encoder.as_ref().expect("encoder state")
    }

    pub fn slider(&self) -> &SliderState {
        self.state.slider.as_ref().expect("slider state")
    }

    /// What a healthy robot answers to one line of connecting or homing; `position` is its
    /// answer to the position query.
    pub fn robot_answer<'a>(profile: &str, line: &str, position: &'a str) -> &'a str {
        match line {
            "DeltaState" => "Free",
            "Position" | "G93" => position,
            "M220 I0" => "F:1500 A:15000 J:550000 S:50 E:50",
            "Emergency:Resume"
                if profile == "delta-x-2"
                    || profile == "elbot"
                    || profile.starts_with("delta-x-s-") =>
            {
                "Delta:Resume"
            }
            "M463" => HEALTHY_DRIVES,
            // Ready pose has the wrist bent down, unlike the straight Home pose.
            "Angle" if profile == "elbot" && position == ELBOT_READY => {
                "+000.000,+000.000,+000.000,+000.000,-090.000,+000.000"
            }
            "Angle" => "+000.000,+000.000,+000.000,+000.000,+000.000,+000.000",
            _ => "Ok",
        }
    }

    /// Connect to a robot through the trait: it answers that it is free.
    pub fn connected_robot(profile: &str, position: &str) -> Self {
        let mut rig = Self::new(profile);
        rig.connect(position);
        rig
    }

    /// Run the connect lines against a healthy robot. Returns the lines that were written.
    pub fn connect(&mut self, position: &str) -> Vec<String> {
        let profile = self.protocol.info().id.clone();
        let lines = self.protocol.on_connect(&self.safety, &self.options);
        for out in &lines {
            let reply = Self::robot_answer(&profile, &out.line, position);
            let (_, end) = self.exchange(out, &[reply]);
            assert_eq!(end, End::Ok, "{}", out.line);
        }
        lines.into_iter().map(|out| out.line).collect()
    }

    /// The Home action against a healthy robot that ends at `position`. Returns the lines
    /// that were written.
    pub fn home(&mut self, position: &str) -> Vec<String> {
        let profile = self.protocol.info().id.clone();
        let home = match self.encode(&DeviceAction::Home) {
            Ok(home) => home,
            Err(error) => panic!("Home was refused: {error:?}"),
        };
        for out in &home {
            let reply = Self::robot_answer(&profile, &out.line, position);
            let (_, end) = self.exchange(out, &[reply]);
            assert_eq!(end, End::Ok, "{}", out.line);
        }
        home.into_iter().map(|out| out.line).collect()
    }

    /// Connect and home a robot through the trait, leaving it at `position` (the text the
    /// robot answers to its position query).
    pub fn homed_robot(profile: &str, position: &str) -> Self {
        let mut rig = Self::connected_robot(profile, position);
        rig.home(position);
        rig.sent.clear();
        rig
    }
}

pub fn target(axes: &[(Axis, f64)]) -> PositionTarget {
    let mut target = PositionTarget::default();
    for (axis, value) in axes {
        let slot = match axis {
            Axis::X => &mut target.x,
            Axis::Y => &mut target.y,
            Axis::Z => &mut target.z,
            Axis::W => &mut target.w,
            Axis::U => &mut target.u,
            Axis::V => &mut target.v,
        };
        *slot = Some(*value);
    }
    target
}

pub fn move_to(axes: &[(Axis, f64)]) -> DeviceAction {
    DeviceAction::MoveTo {
        target: target(axes),
        relative: false,
        motion: None,
    }
}

pub fn move_by(axes: &[(Axis, f64)]) -> DeviceAction {
    DeviceAction::MoveTo {
        target: target(axes),
        relative: true,
        motion: None,
    }
}

pub fn move_with(axes: &[(Axis, f64)], motion: MotionParams) -> DeviceAction {
    DeviceAction::MoveTo {
        target: target(axes),
        relative: false,
        motion: Some(motion),
    }
}

pub fn jog(axis: Axis, distance: f64) -> DeviceAction {
    DeviceAction::Jog {
        axis,
        distance,
        feed: None,
    }
}

pub fn motion(
    feed: Option<f64>,
    accel: Option<f64>,
    jerk: Option<f64>,
    start_speed: Option<f64>,
    end_speed: Option<f64>,
) -> MotionParams {
    MotionParams {
        feed,
        accel,
        jerk,
        start_speed,
        end_speed,
    }
}

/// A small deterministic generator for the property-style tests (xorshift64*).
pub struct Dice(u64);

impl Dice {
    pub fn new(seed: u64) -> Self {
        Self(seed.max(1))
    }

    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    pub fn below(&mut self, limit: usize) -> usize {
        (self.next() % limit as u64) as usize
    }

    /// A number between `low` and `high`.
    pub fn range(&mut self, low: f64, high: f64) -> f64 {
        low + (self.next() >> 11) as f64 / (1u64 << 53) as f64 * (high - low)
    }

    pub fn pick<T: Copy>(&mut self, items: &[T]) -> T {
        items[self.below(items.len())]
    }

    pub fn coin(&mut self) -> bool {
        self.next() & 1 == 1
    }
}
