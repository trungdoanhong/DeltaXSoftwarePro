//! The part every Delta X robot firmware shares: text queries, homing, linear moves, tools,
//! inputs and outputs, the safety gates and the tracked state. What differs between the
//! Delta X 3, Delta X 2, Delta X S and Elbot dialects (how motion parameters travel, whether
//! the robot reports its drives) is behind [`Dialect`].

use super::{fold_identity, sequence, wrong_action, Base, Plan};
use crate::arm::{ArmGeometry, ToolPose};
use crate::kinematics::{check_radius, check_range, intersect, inverse, outside, DeltaGeometry};
use crate::line::{
    command_text, fmt, fmt_int, pair_number, parse_io, parse_pairs, parse_position, round3,
    split_code, Parsed,
};
use crate::profile::{JogDef, ProfileFile, RobotDef, ToolDef};
use crate::table::{CommandEntry, Effect, MotionField, ReplyMatch};
use deltax_contract::{
    Axis, CommandClass, DeviceAction, DeviceIdentity, DeviceOptions, DeviceState, DriveState,
    EncodeCtx, EndEffectorKind, EndEffectorState, Error, ErrorCode, FirmwareJog, FollowSegment,
    FollowTarget, HomeState, IoPoint, LineClass, MotionParams, Outgoing, Position, ProbeStep,
    ProfileInfo, Protocol, ReferenceItem, Result, RobotState, SafetySettings, Workspace,
};

/// State effects a robot profile may name in its command table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Fx {
    /// Homing: establishes the XYZ reference.
    Home,
    /// Linear move (`G0`/`G1`); without an axis word it only sets motion parameters.
    Move,
    /// Arc or spline: the X/Y words are the end point.
    Arc,
    /// Joint-angle move: the Cartesian position is not tracked afterwards.
    Joint,
    Absolute,
    Relative,
    /// The answer is the tool position.
    Position,
    /// The answer has the shape of a position but is something else (offsets, angles).
    Triple,
    /// Output or tool on; PWM values on the 8-bit scale.
    IoOn,
    /// Same with PWM values on the 16-bit scale.
    IoOn16,
    IoOff,
    ToolSelect,
    /// The answer is one line per requested input.
    Inputs,
    MotorsOn,
    MotorsOff,
    /// The answer lists the motion parameters (`F:1500 A:15000 …`).
    MotionReport,
    /// The command drops the XYZ reference.
    Unhome,
    /// Software stop or pause: sets the stop latch.
    Stop,
    /// Leaves the software stop: clears the stop latch.
    Resume,
    /// Discards the commands waiting in the robot's own queue (`Robot:QueueClear`). Sent
    /// while the robot is stopped, before it is resumed, so nothing left over runs.
    ClearQueue,
    /// The answer is the activity state in one word.
    State,
    /// Controller restart.
    Restart,
    /// The answer is the state of the drives (Elbot `M463`).
    Drives,
    /// The answer gives the six joint angles of an arm (Elbot `Angle`).
    Angles,
    /// Clears a drive fault when it succeeds (Elbot `M208`).
    FaultReset,
    /// Starts the firmware's jog: the robot moves until the jog stops.
    Jog,
    /// Stops the firmware's jog; answered once the robot has settled.
    JogStop,
    /// Plays a move from the joint buffer (Elbot `G120`, `ARC:RUN`): written only by the app.
    Buffer,
    /// Uploads a move to the joint buffer, or gets the output watch ready for it: written
    /// only by the app.
    BufferUpload,
}

impl Effect for Fx {
    fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "home" => Fx::Home,
            "move" => Fx::Move,
            "arc" => Fx::Arc,
            "joint" => Fx::Joint,
            "absolute" => Fx::Absolute,
            "relative" => Fx::Relative,
            "position" => Fx::Position,
            "triple" => Fx::Triple,
            "io_on" => Fx::IoOn,
            "io_on16" => Fx::IoOn16,
            "io_off" => Fx::IoOff,
            "tool_select" => Fx::ToolSelect,
            "inputs" => Fx::Inputs,
            "motors_on" => Fx::MotorsOn,
            "motors_off" => Fx::MotorsOff,
            "motion_report" => Fx::MotionReport,
            "unhome" => Fx::Unhome,
            "stop" => Fx::Stop,
            "resume" => Fx::Resume,
            "clear_queue" => Fx::ClearQueue,
            "state" => Fx::State,
            "restart" => Fx::Restart,
            "drives" => Fx::Drives,
            "angles" => Fx::Angles,
            "fault_reset" => Fx::FaultReset,
            "jog" => Fx::Jog,
            "jog_stop" => Fx::JogStop,
            "buffer" => Fx::Buffer,
            "buffer_upload" => Fx::BufferUpload,
            _ => return None,
        })
    }
}

/// State effects of lines the robot sends on its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Nx {
    /// The robot is in its software stop or pause state.
    Stopped,
    /// The controller restarted.
    Restarted,
    /// An input report (`I0 V1`, `A1 V512`).
    Input,
    /// A drive faulted (Elbot `DriveFault:CODE=…`): every drive stopped.
    DriveFault,
    /// The firmware's jog started.
    JogStarted,
    /// The firmware's jog stopped (`Jog:Stopped <reason>`).
    JogEnded,
}

impl Effect for Nx {
    fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "stopped" => Nx::Stopped,
            "restarted" => Nx::Restarted,
            "input" => Nx::Input,
            "drive_fault" => Nx::DriveFault,
            "jog_started" => Nx::JogStarted,
            "jog_ended" => Nx::JogEnded,
            _ => return None,
        })
    }
}

/// How one firmware dialect carries motion parameters.
pub(crate) trait Dialect: Send + Sync {
    /// Lines of one linear move. `coords` is the axis part (`X10 Y0 Z-360`); `motion` holds
    /// the parameters the caller asked for, already checked against the profile limits.
    fn move_lines(
        &self,
        robot: &Robot,
        coords: &str,
        motion: &MotionParams,
        state: &RobotState,
    ) -> Result<Vec<String>>;

    /// Lines that set the motion parameters for the following moves.
    fn set_motion_lines(
        &self,
        robot: &Robot,
        motion: &MotionParams,
        state: &RobotState,
    ) -> Result<Vec<String>>;

    /// The start and end speed travel on every move line (`G01 … S E`), so a move's own
    /// speeds can be given with it. Otherwise they are a setting of their own.
    fn edges_on_move_line(&self) -> bool {
        false
    }

    /// `G2` turns counter-clockwise (seen from above, +Z up) on this firmware.
    fn g2_counter_clockwise(&self) -> bool {
        false
    }

    /// The robot reports the state of its drives (`RobotState::drives`).
    fn reports_drives(&self) -> bool {
        false
    }
}

mod buffer;
pub(crate) mod ebuf;
mod frame;
mod keep_out;
mod tool;
mod tracking;

const AXES: [char; 6] = ['X', 'Y', 'Z', 'W', 'U', 'V'];
const AXIS_NAMES: [&str; 6] = ["X", "Y", "Z", "W", "U", "V"];

/// Slack on the joint limits (degrees): the home pose sits on the limit.
const THETA_TOLERANCE: f64 = 0.25;
/// A straight move of a six-joint arm is checked every this many mm or degrees, at most
/// this many times.
const ARM_PATH_STEP_MM: f64 = 10.0;
const ARM_PATH_STEP_DEG: f64 = 5.0;
const ARM_PATH_STEPS: usize = 400;

/// Highest start and end speed (mm/s) of a held jog segment on a robot whose move lines
/// carry them: the speed the tool may start from or come to rest from at once.
const HOLD_EDGE_MAX: f64 = 20.0;

/// Entry of `robot.home` that stands for the motion setup of the session.
const MOTION_SETUP: &str = "{motion}";

/// Key of the commands that work on the software stop itself.
const EMERGENCY: &str = "Emergency:";

struct Geometry {
    delta: DeltaGeometry,
    theta_min: Option<f64>,
    theta_max: Option<f64>,
}

/// Start, target and "this axis is named on the line" for the six axes of one move.
struct Travel {
    from: [Option<f64>; 6],
    to: [Option<f64>; 6],
    moved: [bool; 6],
}

pub(crate) struct Robot {
    base: Base<Fx, Nx>,
    def: RobotDef,
    dialect: Box<dyn Dialect>,
    workspace: Option<Workspace>,
    geometry: Option<Geometry>,
    arm: Option<ArmGeometry>,
}

fn axis_index(axis: Axis) -> usize {
    match axis {
        Axis::X => 0,
        Axis::Y => 1,
        Axis::Z => 2,
        Axis::W => 3,
        Axis::U => 4,
        Axis::V => 5,
    }
}

fn get_axis(position: &Position, index: usize) -> Option<f64> {
    match index {
        0 => Some(position.x),
        1 => Some(position.y),
        2 => Some(position.z),
        3 => position.w,
        4 => position.u,
        _ => position.v,
    }
}

fn set_axis(position: &mut Position, index: usize, value: f64) {
    match index {
        0 => position.x = value,
        1 => position.y = value,
        2 => position.z = value,
        3 => position.w = Some(value),
        4 => position.u = Some(value),
        _ => position.v = Some(value),
    }
}

fn has_axis_word(command: &Parsed) -> bool {
    AXES.iter().any(|letter| command.has(*letter))
}

/// How far `value` lies outside `min..=max` (0 inside).
fn violation(value: f64, min: f64, max: f64) -> f64 {
    if value < min {
        min - value
    } else if value > max {
        value - max
    } else {
        0.0
    }
}

/// The robot is no longer where the app thinks it is (a stop, a lost reply): nothing moves,
/// and the position and the home reference cannot be relied on.
fn halt(robot: &mut RobotState) {
    robot.moving = false;
    robot.queued_end = None;
    robot.buffered_ends.clear();
    // Whatever the robot does now, it no longer follows a conveyor.
    robot.tracking = None;
    robot.position_trusted = false;
    robot.homed = HomeState::Unknown;
}

/// The firmware's software stop is latched. Only Home (it resumes the robot first) or a
/// controller reset the app asked for clears it again.
fn latch(robot: &mut RobotState) {
    halt(robot);
    robot.stopped = true;
}

fn apply_params(entry: &CommandEntry<Fx>, command: &Parsed, motion: &mut MotionParams) {
    for (letter, field) in &entry.params {
        let Some(value) = command.value(*letter) else {
            continue;
        };
        match field {
            MotionField::Feed => motion.feed = Some(value),
            MotionField::Accel => motion.accel = Some(value),
            MotionField::Jerk => motion.jerk = Some(value),
            MotionField::Start => motion.start_speed = Some(value),
            MotionField::End => motion.end_speed = Some(value),
            MotionField::StartEnd => {
                motion.start_speed = Some(value);
                motion.end_speed = Some(value);
            }
        }
    }
}

/// Value of the word that sets `field` on this command, when the line carries one.
fn param_on_line(entry: &CommandEntry<Fx>, command: &Parsed, field: MotionField) -> Option<f64> {
    entry
        .params
        .iter()
        .filter(|(_, f)| *f == field)
        .find_map(|(letter, _)| command.value(*letter))
}

/// How an input report relates to the inputs an `M07` line asked for.
fn inputs_reply(command: &Parsed, line: &str) -> ReplyMatch {
    let Some(report) = parse_io(line) else {
        return ReplyMatch::No;
    };
    let pin = (
        if report.analog { 'A' } else { 'I' },
        f64::from(report.index),
    );
    let requested: Vec<(char, f64)> = command
        .words
        .iter()
        .filter_map(|word| match (word.letter, word.value) {
            (Some(letter @ ('I' | 'A')), Some(value)) => Some((letter, value)),
            _ => None,
        })
        .collect();
    if requested.is_empty() || requested.last() == Some(&pin) {
        ReplyMatch::Last
    } else if requested.contains(&pin) {
        ReplyMatch::Part
    } else {
        ReplyMatch::No
    }
}

fn set_point(points: &mut [IoPoint], index: u8, analog: bool, value: f64) {
    if let Some(point) = points
        .iter_mut()
        .find(|p| p.index == index && p.analog == analog)
    {
        point.value = Some(value);
    }
}

/// `T1` on an output line addresses the outputs on the tool flange (Elbot), which have no
/// points of their own in the state.
fn tool_scope(command: &Parsed) -> bool {
    command.value('T').is_some_and(|t| t != 0.0)
}

/// Fold an Elbot drive report (`MotorState:axes=6 status_words=[0x27,…] valid=[1,…] fault=0
/// maintenance_disabled=0 … estop_latched=0 estop_pressed=0 motion_stop=0 robot_stop=0
/// busy=0`) into the state. A busy robot answers with samples it could not read, so the
/// drives are then judged only by what is certain.
fn fold_drive_report(robot: &mut RobotState, text: &str) {
    let Some(rest) = text.strip_prefix("MotorState:") else {
        return;
    };
    let mut flags = std::collections::HashMap::new();
    let mut words = Vec::new();
    let mut valid = Vec::new();
    for token in rest.split_whitespace() {
        let Some((key, value)) = token.split_once('=') else {
            continue;
        };
        let list = || {
            value
                .trim_start_matches('[')
                .trim_end_matches(']')
                .split(',')
                .filter(|v| !v.is_empty())
                .map(str::to_string)
                .collect::<Vec<_>>()
        };
        match key {
            "status_words" => {
                words = list()
                    .iter()
                    .map(|w| u16::from_str_radix(w.trim_start_matches("0x"), 16).ok())
                    .collect();
            }
            "valid" => valid = list().iter().map(|v| v == "1").collect(),
            _ => {
                flags.insert(key.to_string(), value == "1");
            }
        }
    }
    let flag = |key: &str| flags.get(key).copied();
    let drives = robot.drives.get_or_insert_with(DriveState::default);
    if let Some(pressed) = flag("estop_pressed") {
        drives.estop_pressed = pressed;
    }
    if let Some(held) = flag("motion_stop") {
        drives.motion_stop = held;
    }
    match flag("fault") {
        Some(true) if drives.fault.is_none() => {
            drives.fault = Some("a drive reports a fault".into());
        }
        Some(false) => drives.fault = None,
        _ => {}
    }
    // The firmware's own word on its emergency latch. It clears the app's latch too: a
    // stopped robot that the app thought was running would refuse Home's resume otherwise.
    // Motion still waits for Home, because the latch already dropped the home reference.
    match flag("estop_latched") {
        Some(true) => latch(robot),
        Some(false) => robot.stopped = false,
        None => {}
    }
    let read = words.len() == valid.len() && !words.is_empty() && valid.iter().all(|v| *v);
    if flag("maintenance_disabled") == Some(true) {
        robot.motors_enabled = Some(false);
    } else if read && flag("busy") != Some(true) {
        // CiA 402 "operation enabled".
        let on = words.iter().all(|w| w.is_some_and(|w| w & 0x6F == 0x27));
        robot.motors_enabled = Some(on);
    }
}

fn pin(value: f64) -> Option<u8> {
    (value.fract() == 0.0 && (0.0..=255.0).contains(&value)).then_some(value as u8)
}

impl Robot {
    pub fn new(file: &ProfileFile) -> std::result::Result<Self, String> {
        let base = Base::new(file)?;
        let def = file
            .robot
            .clone()
            .ok_or("a robot profile needs a [robot] section")?;
        let dialect: Box<dyn Dialect> = match file.family.as_str() {
            "delta-x3" => Box::new(super::delta_x3::DeltaX3),
            "delta-x2" => Box::new(super::delta_x2::DeltaX2),
            "delta-xs" => Box::new(super::delta_xs::DeltaXs),
            "elbot" => Box::new(super::elbot::Elbot),
            other => return Err(format!("`{other}` is not a robot family")),
        };
        let geometry = def.geometry.map(|g| Geometry {
            delta: DeltaGeometry {
                f: g.f,
                e: g.e,
                rf: g.rf,
                re: g.re,
                z_offset: g.z_offset,
            },
            theta_min: g.theta_min,
            theta_max: g.theta_max,
        });
        let arm = def.arm.as_ref().map(|a| ArmGeometry {
            a: a.a,
            d: a.d,
            alpha: a.alpha,
            offset: a.offset,
            direction: a.direction,
            base_turn: a.base_turn,
            tool: a.tool,
            min: a.min,
            max: a.max,
        });
        let robot = Self {
            workspace: file.workspace.as_ref().map(|w| w.to_workspace()),
            base,
            def,
            dialect,
            geometry,
            arm,
        };
        robot.validate()?;
        Ok(robot)
    }

    /// Every line the profile names must be in the command table with the effect the family
    /// relies on, so a typo fails when the profile loads instead of in front of a robot.
    fn validate(&self) -> std::result::Result<(), String> {
        let effect_of = |line: &str| -> std::result::Result<Option<Fx>, String> {
            self.base.checked(line)?;
            Ok(self
                .base
                .in_flight(Some(line))
                .and_then(|(_, entry)| entry.and_then(|e| e.effect)))
        };
        let expect = |line: &str, effect: Fx| -> std::result::Result<(), String> {
            if effect_of(line)? == Some(effect) {
                Ok(())
            } else {
                Err(format!(
                    "profile line `{line}` must have the effect {effect:?}"
                ))
            }
        };

        // Home is the only way out of the software stop, so it must resume the robot before
        // anything else, home it, and only then set the session up. Only clearing the
        // robot's own queue may come first: that is what makes the resume safe.
        let (mut resumed, mut homed, mut setups) = (false, false, 0);
        for line in &self.def.home {
            if line == MOTION_SETUP {
                if !homed {
                    return Err(format!(
                        "robot.home: {MOTION_SETUP} must come after the homing command"
                    ));
                }
                setups += 1;
                continue;
            }
            let effect = effect_of(line)?;
            if !resumed && effect == Some(Fx::ClearQueue) {
                continue;
            }
            if !resumed && effect != Some(Fx::Resume) {
                return Err(format!(
                    "robot.home must start with the line that leaves the software stop, not `{line}`"
                ));
            }
            resumed = true;
            homed |= effect == Some(Fx::Home);
        }
        if !homed {
            return Err("robot.home must contain the homing command".into());
        }
        if setups > 1 {
            return Err(format!("robot.home may name {MOTION_SETUP} only once"));
        }
        // A stopped robot answers text queries and nothing else, and connecting must work
        // on a stopped robot.
        for line in &self.def.connect_queries {
            effect_of(line)?;
            let asks = self
                .base
                .in_flight(Some(line))
                .is_some_and(|(command, entry)| {
                    entry.is_some_and(|e| {
                        e.class == CommandClass::Query && (!command.is_code() || e.while_stopped)
                    })
                });
            if !asks {
                return Err(format!(
                    "robot.connect_queries may hold only text queries, not `{line}`"
                ));
            }
        }
        for line in &self.def.stop {
            effect_of(line)?;
        }
        if let Some(line) = &self.def.motion_query {
            expect(line, Fx::MotionReport)?;
        }
        expect(&self.def.position_query, Fx::Position)?;
        expect("G90", Fx::Absolute)?;
        expect("G91", Fx::Relative)?;
        expect("G01 X0", Fx::Move)?;
        if let Some(line) = &self.def.motors_on {
            expect(line, Fx::MotorsOn)?;
        }
        if let Some(line) = &self.def.motors_off {
            expect(line, Fx::MotorsOff)?;
        }
        for tool in &self.def.tools {
            if let Some(line) = &tool.select {
                expect(line, Fx::ToolSelect)?;
            }
            if let Some(line) = &tool.on {
                effect_of(line)?;
            }
            if let Some(line) = &tool.on_value {
                if !line.contains("{value}") {
                    return Err(format!("tool line `{line}` needs a {{value}} placeholder"));
                }
                if tool.value_min.is_none() || tool.value_max.is_none() {
                    return Err(format!("tool line `{line}` needs value_min and value_max"));
                }
                effect_of(&line.replace("{value}", "0"))?;
            }
            if let Some(line) = &tool.off {
                effect_of(line)?;
            }
        }
        if let Some(io) = &self.def.io {
            for line in [&io.digital_on, &io.digital_off].into_iter().flatten() {
                effect_of(&line.replace("{index}", "0"))?;
            }
            if let Some(line) = &io.pwm_set {
                effect_of(&line.replace("{index}", "0").replace("{value}", "0"))?;
            }
            if let Some(line) = &io.read_inputs {
                expect(&format!("{line} I0"), Fx::Inputs)?;
            }
        }
        if let Some(caps) = &self.base.info.motion {
            let fresh = self.fresh();
            let has_any = |m: &MotionParams| {
                m.feed.is_some()
                    || m.accel.is_some()
                    || m.jerk.is_some()
                    || m.start_speed.is_some()
                    || m.end_speed.is_some()
            };
            if has_any(&caps.cautious) {
                self.check_motion(&caps.cautious)
                    .and_then(|()| self.dialect.set_motion_lines(self, &caps.cautious, &fresh))
                    .map_err(|e| format!("motion.cautious: {}", e.message))?;
            }
        }
        Ok(())
    }

    pub(super) fn def(&self) -> &RobotDef {
        &self.def
    }

    pub(super) fn info_ref(&self) -> &ProfileInfo {
        &self.base.info
    }

    pub(super) fn max_line_len(&self) -> usize {
        self.base.wire.max_line_len
    }

    /// A motion value for the wire: whole numbers on firmwares that want them.
    pub(super) fn number(&self, value: f64) -> String {
        if self.def.integer_motion {
            fmt_int(value)
        } else {
            fmt(value)
        }
    }

    fn fresh(&self) -> RobotState {
        let info = &self.base.info;
        let points = |count: u8, analog: bool| {
            (0..count).map(move |index| IoPoint {
                index,
                analog,
                value: None,
            })
        };
        RobotState {
            homed: HomeState::Unknown,
            position: None,
            position_trusted: false,
            stopped: false,
            stop_ignored: false,
            moving: false,
            motors_enabled: None,
            absolute: true,
            motion: MotionParams::default(),
            end_effector: EndEffectorState::default(),
            inputs: points(info.digital_inputs, false)
                .chain(points(info.analog_inputs, true))
                .collect(),
            outputs: points(info.digital_outputs, false)
                .chain(points(info.pwm_outputs, true))
                .collect(),
            tracking: None,
            drives: self.dialect.reports_drives().then(DriveState::default),
            joints: None,
            jog_ended: None,
            tool: None,
            queued_end: None,
            buffered_ends: Vec::new(),
            path_output_fault: false,
        }
    }

    fn min_step(&self) -> f64 {
        self.base.info.motion.as_ref().map_or(0.0, |m| m.min_step)
    }

    fn need_axis(&self, axis: Axis) -> Result<()> {
        if self.base.info.axes.contains(&axis) {
            Ok(())
        } else {
            Err(Error::unsupported(format!(
                "{} has no {} axis",
                self.base.info.name,
                AXIS_NAMES[axis_index(axis)]
            )))
        }
    }

    /// Check requested motion parameters against the profile limits.
    fn check_motion(&self, motion: &MotionParams) -> Result<()> {
        let name = &self.base.info.name;
        let caps = self.base.info.motion.as_ref();
        let edge_min = self.def.start_speed_min;
        let fields = [
            ("feed", motion.feed, caps.and_then(|c| c.max.feed), None),
            (
                "acceleration",
                motion.accel,
                caps.and_then(|c| c.max.accel),
                None,
            ),
            ("jerk", motion.jerk, caps.and_then(|c| c.max.jerk), None),
            (
                "start speed",
                motion.start_speed,
                caps.and_then(|c| c.max.start_speed),
                Some(edge_min),
            ),
            (
                "end speed",
                motion.end_speed,
                caps.and_then(|c| c.max.end_speed),
                Some(edge_min),
            ),
        ];
        for (what, value, max, floor) in fields {
            let Some(value) = value else {
                continue;
            };
            let Some(max) = max else {
                return Err(Error::unsupported(format!("{name} has no {what} setting")));
            };
            if !value.is_finite() {
                return Err(Error::invalid(format!("{what} must be a number")));
            }
            let sent = if self.def.integer_motion {
                value.round()
            } else {
                value
            };
            let low_ok = match floor {
                Some(floor) => sent >= floor,
                None => sent > 0.0,
            };
            if !low_ok || sent > max {
                let low = match floor {
                    Some(floor) => format!("at least {}", fmt(floor)),
                    None => "above 0".to_string(),
                };
                return Err(Error::invalid(format!(
                    "{what} {} is out of range for {name}: it must be {low} and at most {}",
                    fmt(value),
                    fmt(max)
                )));
            }
        }
        Ok(())
    }

    fn effective_workspace(&self, options: &DeviceOptions) -> Option<Workspace> {
        match (&self.workspace, &options.workspace) {
            (Some(base), Some(tighter)) => Some(intersect(base, tighter)),
            (Some(base), None) => Some(base.clone()),
            (None, tighter) => tighter.clone(),
        }
    }

    /// Where a move line goes, as far as it can be known: omitted axes and relative offsets
    /// need a trusted current position.
    fn travel(&self, command: &Parsed, robot: &RobotState) -> Travel {
        let current = robot.position.filter(|_| robot.position_trusted);
        let mut travel = Travel {
            from: [None; 6],
            to: [None; 6],
            moved: [false; 6],
        };
        for (index, letter) in AXES.iter().enumerate() {
            let word = command.value(*letter);
            let from = current.and_then(|p| get_axis(&p, index));
            travel.from[index] = from;
            travel.moved[index] = word.is_some();
            travel.to[index] = if robot.absolute {
                word.or(from)
            } else {
                match (word, from) {
                    (Some(offset), Some(from)) => Some(round3(from + offset)),
                    (Some(_), None) => None,
                    (None, from) => from,
                }
            };
            // An arm's tool turned about X (W) or Z (V) past half a turn is the same turn
            // from the other side: W 185 is W −175. U stays within ±90 by itself.
            if self.arm.is_some() && (index == 3 || index == 5) {
                travel.to[index] = travel.to[index].map(half_turn);
            }
        }
        travel
    }

    /// Refuse a target outside the workspace. Only the axes the line moves are checked, and
    /// a move that brings an axis closer to the allowed range is never refused, so a tool
    /// that sits outside (after homing with a narrowed workspace) can always be driven back.
    fn check_travel(&self, travel: &Travel, options: &DeviceOptions) -> Result<()> {
        let workspace = self.effective_workspace(options);
        let mut relaxed = false;
        if let Some(ws) = &workspace {
            if travel.moved[0] || travel.moved[1] {
                let (x, y) = (travel.to[0], travel.to[1]);
                let checked = match (x, y) {
                    (Some(x), Some(y)) => check_radius(ws, x, y),
                    (Some(x), None) => check_radius(ws, x, 0.0),
                    (None, Some(y)) => check_radius(ws, 0.0, y),
                    (None, None) => Ok(()),
                };
                if let Err(error) = checked {
                    let closer = match (travel.from[0], travel.from[1], x, y) {
                        (Some(fx), Some(fy), Some(x), Some(y)) => x.hypot(y) < fx.hypot(fy),
                        _ => false,
                    };
                    if !closer {
                        return Err(error);
                    }
                    relaxed = true;
                }
            }
            let ranges = [
                (2, Some((ws.z_min, ws.z_max))),
                (3, ws.w.map(|r| (r.min, r.max))),
                (4, ws.u.map(|r| (r.min, r.max))),
                (5, ws.v.map(|r| (r.min, r.max))),
            ];
            for (index, range) in ranges {
                let (true, Some(to), Some((min, max))) =
                    (travel.moved[index], travel.to[index], range)
                else {
                    continue;
                };
                if let Err(error) = check_range(AXIS_NAMES[index], to, min, max) {
                    let closer = travel.from[index]
                        .is_some_and(|from| violation(to, min, max) < violation(from, min, max));
                    if !closer {
                        return Err(error);
                    }
                    relaxed = true;
                }
            }
        }
        let xyz_moved = travel.moved[0] || travel.moved[1] || travel.moved[2];
        if let (Some(geometry), true, false, Some(x), Some(y), Some(z)) = (
            &self.geometry,
            xyz_moved,
            relaxed,
            travel.to[0],
            travel.to[1],
            travel.to[2],
        ) {
            let from = match (travel.from[0], travel.from[1], travel.from[2]) {
                (Some(fx), Some(fy), Some(fz)) => Some((fx, fy, fz)),
                _ => None,
            };
            self.check_reach(geometry, from, x, y, z)?;
        }
        Ok(())
    }

    /// Refuse a target the arms cannot reach or that needs an arm beyond its angle limits.
    /// Like the workspace ranges, a move that brings the arms closer to their limits is
    /// never refused: the geometry is a model, and a robot whose own home lies a little
    /// beyond it (a Delta X 3 homes near Z−291, where the model puts the arms past −35.5°)
    /// must be able to move away from it.
    fn check_reach(
        &self,
        geometry: &Geometry,
        from: Option<(f64, f64, f64)>,
        x: f64,
        y: f64,
        z: f64,
    ) -> Result<()> {
        let beyond = |angles: &[f64; 3]| {
            angles
                .iter()
                .map(|angle| {
                    violation(
                        *angle,
                        geometry
                            .theta_min
                            .map_or(f64::NEG_INFINITY, |min| min - THETA_TOLERANCE),
                        geometry
                            .theta_max
                            .map_or(f64::INFINITY, |max| max + THETA_TOLERANCE),
                    )
                })
                .fold(0.0, f64::max)
        };
        if let (Some((fx, fy, fz)), Some(to)) = (from, inverse(&geometry.delta, x, y, z)) {
            let target = beyond(&to);
            let closer = inverse(&geometry.delta, fx, fy, fz)
                .is_some_and(|start| target > 0.0 && target < beyond(&start));
            if closer {
                return Ok(());
            }
        }
        let Some(angles) = inverse(&geometry.delta, x, y, z) else {
            return Err(outside(
                "XYZ",
                format!("the arms cannot reach X{} Y{} Z{}", fmt(x), fmt(y), fmt(z)),
            ));
        };
        for (arm, angle) in angles.iter().enumerate() {
            let low = geometry
                .theta_min
                .is_some_and(|min| *angle < min - THETA_TOLERANCE);
            let high = geometry
                .theta_max
                .is_some_and(|max| *angle > max + THETA_TOLERANCE);
            if low || high {
                return Err(outside(
                    "XYZ",
                    format!(
                        "X{} Y{} Z{} needs arm {} at {angle:.1} degrees, beyond its limit",
                        fmt(x),
                        fmt(y),
                        fmt(z),
                        arm + 1
                    ),
                ));
            }
        }
        Ok(())
    }

    /// A firmware jog goes no faster than the firmware allows, nor along X, Y, Z faster
    /// than the speed cap.
    fn check_jog_speed(&self, command: &Parsed, safety: &SafetySettings) -> Result<()> {
        let Some(jog) = &self.def.jog else {
            return Ok(());
        };
        for (axis, word) in &jog.words {
            let Some(letter) = word.chars().next() else {
                continue;
            };
            let Some(speed) = command.value(letter) else {
                continue;
            };
            let max = self.jog_max(jog, axis, safety);
            if !speed.is_finite() || speed.abs() > max + 1e-9 {
                return Err(Error::new(
                    ErrorCode::InvalidArgument,
                    format!(
                        "{} jogs {} at most at {}",
                        self.base.info.name,
                        axis.to_uppercase(),
                        fmt(max)
                    ),
                ));
            }
        }
        // A joint's speed (`Q` on the Elbot's joint jog), in degrees/s.
        if let (Some(_), Some(speed)) = (&jog.joint_start, command.value('Q')) {
            if !speed.is_finite() || speed.abs() > jog.max_turn + 1e-9 {
                return Err(Error::new(
                    ErrorCode::InvalidArgument,
                    format!(
                        "{} turns a joint at most at {} degrees/s",
                        self.base.info.name,
                        fmt(jog.max_turn)
                    ),
                ));
            }
        }
        Ok(())
    }

    fn jog_max(&self, jog: &JogDef, axis: &str, safety: &SafetySettings) -> f64 {
        if matches!(axis, "x" | "y" | "z") {
            safety
                .speed_cap()
                .map_or(jog.max_feed, |cap| cap.min(jog.max_feed))
        } else {
            jog.max_turn
        }
    }

    /// On a six-joint arm, refuse a target the arm cannot reach within its joint limits and,
    /// for a straight move, a line that leaves its reach on the way. When the arm's model
    /// does not reach where the tool is now, the robot is set up differently and its own
    /// firmware decides: nothing is refused.
    fn check_arm(&self, travel: &Travel, robot: &RobotState, straight: bool) -> Result<()> {
        let Some(arm) = &self.arm else {
            return Ok(());
        };
        if !travel.moved.iter().any(|m| *m) {
            return Ok(());
        }
        let pose_of = |values: &[Option<f64>; 6]| -> Option<ToolPose> {
            let [Some(x), Some(y), Some(z), Some(w), Some(u), Some(v)] = *values else {
                return None;
            };
            Some(ToolPose {
                at: [x, y, z],
                turn: [w, u, v],
            })
        };
        let (Some(from), Some(to)) = (pose_of(&travel.from), pose_of(&travel.to)) else {
            return Ok(());
        };
        let near = robot.joints.unwrap_or([0.0; 6]);
        let Some(start) = arm.inverse(&from, &near) else {
            return Ok(());
        };
        let pose = |p: &ToolPose| {
            format!(
                "X{} Y{} Z{} W{} U{} V{}",
                fmt(p.at[0]),
                fmt(p.at[1]),
                fmt(p.at[2]),
                fmt(p.turn[0]),
                fmt(p.turn[1]),
                fmt(p.turn[2])
            )
        };
        if arm.inverse(&to, &start).is_none() {
            return Err(outside(
                "Pose",
                format!("the arm cannot reach {} within its joint limits", pose(&to)),
            ));
        }
        if !straight {
            return Ok(());
        }
        let far = (0..3)
            .map(|k| (to.at[k] - from.at[k]).powi(2))
            .sum::<f64>()
            .sqrt();
        let turn = (0..3)
            .map(|k| (to.turn[k] - from.turn[k]).abs())
            .fold(0.0, f64::max);
        let count = ((far / ARM_PATH_STEP_MM)
            .max(turn / ARM_PATH_STEP_DEG)
            .ceil() as usize)
            .clamp(1, ARM_PATH_STEPS);
        let mut q = start;
        for step in ArmGeometry::straight(&from, &to, count) {
            match arm.inverse(&step, &q) {
                Some(next) => q = next,
                None => {
                    return Err(outside(
                        "Path",
                        format!(
                            "a straight line to {} leaves the arm's reach near {}",
                            pose(&to),
                            pose(&step)
                        ),
                    ))
                }
            }
        }
        Ok(())
    }

    fn read_line(&self, state: &mut DeviceState, in_flight: Option<&str>, line: &str) -> LineClass {
        let text = line.trim();
        let flight = self.base.in_flight(in_flight);
        let note = self.base.note(text);
        let effect = flight
            .as_ref()
            .and_then(|(_, entry)| entry.and_then(|e| e.effect));
        let reply = match (&flight, effect) {
            (Some(_), Some(Fx::Position | Fx::Triple)) => Some(if parse_position(text).is_some() {
                ReplyMatch::Last
            } else {
                ReplyMatch::No
            }),
            (Some((command, _)), Some(Fx::Inputs)) => Some(inputs_reply(command, text)),
            _ => None,
        };
        let class = self.base.classify(&flight, reply, note, text);

        let Some(robot) = state.robot.as_mut() else {
            return class;
        };
        // The output watch of a path latches its faults until it is cleared.
        if text.starts_with("ARC:FAULT") || text.contains("Arc controller is not OFF") {
            robot.path_output_fault = true;
        } else if text.starts_with("ARC:CLEARED") {
            robot.path_output_fault = false;
        }
        let is_data = matches!(class, LineClass::Data { .. });
        if is_data && effect == Some(Fx::Position) {
            if let Some(mut position) = parse_position(text) {
                // A reply without the extra axes does not forget what is known about them.
                if let Some(old) = robot.position {
                    position.w = position.w.or(old.w);
                    position.u = position.u.or(old.u);
                    position.v = position.v.or(old.v);
                }
                robot.position = Some(position);
                robot.position_trusted = robot.homed == HomeState::Homed;
            }
        }
        if is_data && effect == Some(Fx::MotionReport) {
            let pairs = parse_pairs(text);
            let read = |key: &str, slot: &mut Option<f64>| {
                if let Some(value) = pair_number(&pairs, key) {
                    *slot = Some(value);
                }
            };
            read("F", &mut robot.motion.feed);
            read("A", &mut robot.motion.accel);
            read("J", &mut robot.motion.jerk);
            read("S", &mut robot.motion.start_speed);
            read("E", &mut robot.motion.end_speed);
        }
        let input_note = note.is_some_and(|n| n.effect == Some(Nx::Input));
        if input_note || (is_data && effect == Some(Fx::Inputs)) {
            if let Some(report) = parse_io(text) {
                set_point(&mut robot.inputs, report.index, report.analog, report.value);
            }
        }
        if is_data && effect == Some(Fx::State) {
            // Other answers say nothing about the latch: on some firmware the state word
            // stays `Free` or `Running` while the software stop is on.
            if self.def.stopped_states.iter().any(|word| word == text) {
                latch(robot);
            }
        }
        if is_data && effect == Some(Fx::Drives) {
            fold_drive_report(robot, text);
        }
        if is_data && effect == Some(Fx::Angles) {
            // The arm's own angles: the configuration (shoulder, elbow, wrist) the joint
            // angles worked out from the tool's pose keep to.
            let angles: Vec<f64> = text
                .split(',')
                .filter_map(|v| v.trim().parse::<f64>().ok())
                .filter(|v| v.is_finite())
                .collect();
            if let Ok(q) = <[f64; 6]>::try_from(angles) {
                robot.joints = Some(q);
            }
        }
        match note.and_then(|n| n.effect) {
            Some(Nx::Stopped) => latch(robot),
            Some(Nx::DriveFault) => {
                // Every drive quick-stopped: where the arm is, is unknown until it is homed.
                halt(robot);
                robot.drives.get_or_insert_with(DriveState::default).fault = Some(text.to_string());
            }
            Some(Nx::JogStarted) => robot.jog_ended = None,
            Some(Nx::JogEnded) => {
                // The app's own stop, or a stop with nothing jogging, is not the robot's doing.
                let reason = text.rsplit(' ').next().unwrap_or_default();
                if !matches!(reason, "USER" | "IDLE") && text.contains(' ') {
                    robot.jog_ended = Some(reason.to_string());
                }
            }
            Some(Nx::Restarted) => {
                // Only Home, or a reset this app sent, takes the stop latch off. A restart
                // does not change what the firmware can do.
                let (stopped, stop_ignored) = (robot.stopped, robot.stop_ignored);
                *robot = self.fresh();
                robot.stopped = stopped;
                robot.stop_ignored = stop_ignored;
            }
            _ => {}
        }
        class
    }

    fn complete(&self, state: &mut DeviceState, line: &str, ok: bool) {
        let Some(robot) = state.robot.as_mut() else {
            return;
        };
        let Some((command, Some(entry))) = self.base.in_flight(Some(line)) else {
            return;
        };
        if ok {
            apply_params(entry, &command, &mut robot.motion);
        }
        match entry.effect {
            Some(Fx::Home) => {
                robot.moving = false;
                robot.position = None;
                robot.position_trusted = false;
                // A homed session starts from the cautious motion again. A robot whose Home
                // sets it ({motion}) is told right after this; any other gets it with its
                // first move, because the values the app knew are forgotten here.
                robot.motion = MotionParams::default();
                robot.homed = if ok {
                    HomeState::Homed
                } else {
                    HomeState::Unknown
                };
            }
            Some(Fx::Move | Fx::Arc) if has_axis_word(&command) => {
                robot.moving = false;
                if ok {
                    Self::commit_move(robot, &command);
                    // An arm reports its tool's turn within half a turn: so does the app.
                    if self.arm.is_some() {
                        if let Some(p) = robot.position.as_mut() {
                            p.w = p.w.map(half_turn);
                            p.v = p.v.map(half_turn);
                        }
                    }
                }
            }
            Some(Fx::Arc) => robot.moving = false,
            Some(Fx::Buffer) => self.buffer_done(robot, ok),
            Some(Fx::Joint) => {
                robot.moving = false;
                if ok {
                    // The arms went to angles: the tool position has to be read back.
                    robot.position_trusted = false;
                }
            }
            Some(Fx::Absolute) if ok => robot.absolute = true,
            Some(Fx::Relative) if ok => robot.absolute = false,
            Some(Fx::IoOn) if ok => self.commit_io_on(robot, &command, 1.0),
            Some(Fx::IoOn16) if ok => {
                let max = self
                    .def
                    .io
                    .as_ref()
                    .and_then(|io| io.pwm_max)
                    .unwrap_or(255.0);
                self.commit_io_on(robot, &command, max / 65535.0);
            }
            Some(Fx::IoOff) if ok => self.commit_io_off(robot, &command),
            Some(Fx::ToolSelect) if ok => {
                robot.end_effector = EndEffectorState {
                    kind: self.selected_tool(&command),
                    on: false,
                    value: None,
                };
            }
            Some(Fx::MotorsOn) if ok => robot.motors_enabled = Some(true),
            Some(Fx::MotorsOff) if ok => {
                robot.motors_enabled = Some(false);
                if self.def.motors_off_unhomes {
                    robot.homed = HomeState::Unknown;
                    robot.position_trusted = false;
                }
            }
            Some(Fx::Unhome) if ok => {
                robot.homed = HomeState::Unknown;
                robot.position_trusted = false;
            }
            Some(Fx::Resume) if ok => {
                robot.stopped = false;
                robot.stop_ignored = false;
            }
            Some(Fx::FaultReset) if ok => {
                if let Some(drives) = robot.drives.as_mut() {
                    drives.fault = None;
                }
            }
            // Where a jog left the robot is read right after it (`Position`).
            Some(Fx::Jog) if !ok => robot.moving = false,
            Some(Fx::JogStop) => robot.moving = false,
            _ => {}
        }
    }

    /// The joint angles of where the tool is, on a six-joint arm.
    fn track_joints(&self, state: &mut DeviceState) {
        let (Some(arm), Some(robot)) = (&self.arm, state.robot.as_mut()) else {
            return;
        };
        robot.joints = robot.position.and_then(|p| {
            let (Some(w), Some(u), Some(v)) = (p.w, p.u, p.v) else {
                return None;
            };
            let pose = ToolPose {
                at: [p.x, p.y, p.z],
                turn: [w, u, v],
            };
            arm.inverse(&pose, &robot.joints.unwrap_or([0.0; 6]))
                .map(|q| q.map(|v| (v * 1000.0).round() / 1000.0))
        });
    }

    fn check_joint_angles(&self, command: &Parsed, robot: &RobotState) -> Result<()> {
        if let Some(arm) = &self.arm {
            if !robot.absolute {
                return Ok(());
            }
            for (joint, letter) in ['X', 'Y', 'Z', 'W', 'U', 'R'].iter().enumerate() {
                let Some(angle) = command.value(*letter) else {
                    continue;
                };
                if angle < arm.min[joint] - THETA_TOLERANCE
                    || angle > arm.max[joint] + THETA_TOLERANCE
                {
                    return Err(outside(
                        "Joint",
                        format!(
                            "joint {} cannot go to {} degrees (its limits are {} to {})",
                            joint + 1,
                            fmt(angle),
                            fmt(arm.min[joint]),
                            fmt(arm.max[joint])
                        ),
                    ));
                }
            }
            return Ok(());
        }
        let Some(geometry) = &self.geometry else {
            return Ok(());
        };
        if !robot.absolute {
            return Ok(());
        }
        for (arm, letter) in ['X', 'Y', 'Z'].iter().enumerate() {
            let Some(angle) = command.value(*letter) else {
                continue;
            };
            let low = geometry
                .theta_min
                .is_some_and(|min| angle < min - THETA_TOLERANCE);
            let high = geometry
                .theta_max
                .is_some_and(|max| angle > max + THETA_TOLERANCE);
            if low || high {
                return Err(outside(
                    "Theta",
                    format!("arm {} cannot go to {} degrees", arm + 1, fmt(angle)),
                ));
            }
        }
        Ok(())
    }

    /// While the software stop is latched the firmware queues or refuses every G and M
    /// code, so only what it still answers goes out: text queries and the `Emergency:`
    /// commands of the profile. Everything else is refused here, before it can time out or
    /// wait in the robot's queue for the next resume.
    fn gate_stop(&self, plan: &Plan<'_, Fx>, robot: &RobotState) -> Result<()> {
        if !robot.stopped {
            return Ok(());
        }
        let listed = plan.entry;
        let asks = listed.is_some_and(|entry| entry.class == CommandClass::Query);
        let emergency = listed.is_some() && plan.parsed.key.as_deref() == Some(EMERGENCY);
        // Clearing the robot's queue is what a stopped robot is for: it runs nothing.
        let clears = listed.is_some_and(|entry| entry.effect == Some(Fx::ClearQueue));
        if !plan.parsed.is_code() && (asks || emergency || clears) {
            return Ok(());
        }
        // A code the firmware answers at once even while stopped (Elbot `M463`).
        if listed.is_some_and(|entry| entry.while_stopped) {
            return Ok(());
        }
        Err(Error::new(
            ErrorCode::Stopped,
            format!(
                "{} is stopped: press Home to continue (Home resumes the firmware first)",
                self.base.info.name
            ),
        ))
    }

    fn gate_home(&self, robot: &RobotState, safety: &SafetySettings) -> Result<()> {
        if safety.require_home && robot.homed != HomeState::Homed {
            return Err(Error::new(
                ErrorCode::NotHomed,
                format!("{} must be homed before it moves", self.base.info.name),
            ));
        }
        Ok(())
    }

    /// Every word of a move must be a letter with its number. A word that cannot be read
    /// (`Xabc`, `X`, `F100Y5`) may hide a coordinate from the checks.
    fn check_words(command: &Parsed) -> Result<()> {
        for word in &command.words {
            if word.letter.is_none() || word.value.is_none() {
                return Err(Error::invalid(format!(
                    "`{}` cannot be read: a move takes letters with their numbers, as in X10.5",
                    word.text
                )));
            }
        }
        Ok(())
    }

    /// Estimated duration of a linear move in seconds; `None` when it cannot be known.
    fn move_seconds(
        &self,
        entry: &CommandEntry<Fx>,
        command: &Parsed,
        robot: &RobotState,
        travel: &Travel,
    ) -> Option<f64> {
        let feed = param_on_line(entry, command, MotionField::Feed)
            .or(robot.motion.feed)
            .filter(|f| *f > 0.0)?;
        let mut squared = 0.0;
        let mut extra: f64 = 0.0;
        for index in 0..6 {
            if !travel.moved[index] {
                continue;
            }
            let delta = travel.to[index]? - travel.from[index]?;
            if index < 3 {
                squared += delta * delta;
            } else {
                extra = extra.max(delta.abs());
            }
        }
        let distance = squared.sqrt().max(extra);
        let mut seconds = distance / feed;
        let accel = param_on_line(entry, command, MotionField::Accel)
            .or(robot.motion.accel)
            .filter(|a| *a > 0.0);
        if let Some(accel) = accel {
            seconds += feed / accel;
            let jerk = param_on_line(entry, command, MotionField::Jerk)
                .or(robot.motion.jerk)
                .filter(|j| *j > 0.0);
            if let Some(jerk) = jerk {
                seconds += accel / jerk;
            }
        }
        Some(seconds)
    }

    /// Validate one line against the profile and the state, and decide how it completes.
    /// With the speed cap on, a move too fast for it is rewritten first.
    fn prepare(
        &self,
        line: &str,
        robot: Option<&RobotState>,
        safety: &SafetySettings,
        options: &DeviceOptions,
    ) -> Result<Outgoing> {
        // An arm with a tool: the line is at the tip, the robot and the checks at the flange.
        let tool = self.arm.as_ref().and_then(|_| tool::tool_of(options));
        let at_flange;
        let (line, robot) = match (robot, tool) {
            (Some(robot), _) if self.arm.is_some() && (tool.is_some() || robot.tool.is_some()) => {
                let flange_line = match tool {
                    Some(tool) => {
                        self.line_at_flange(line, &tool::rebased(robot, Some(tool)), tool)?
                    }
                    None => None,
                };
                at_flange = (
                    flange_line.unwrap_or_else(|| line.to_string()),
                    tool::rebased(robot, None),
                );
                (at_flange.0.as_str(), Some(&at_flange.1))
            }
            _ => (line, robot),
        };
        // A turning tool swings its tip faster than the flange: the cap holds at the tip.
        let scale = match (robot, self.base.plan(line)) {
            (Some(robot), Ok(plan)) if self.arm.is_some() && tool.is_some() => {
                let moves = plan.entry.is_some_and(|e| e.effect == Some(Fx::Move))
                    && has_axis_word(&plan.parsed);
                if moves {
                    let travel = self.travel(&plan.parsed, robot);
                    self.tip_speed_scale(&plan.parsed, &travel, tool, safety)
                } else {
                    1.0
                }
            }
            _ => 1.0,
        };
        let tip = if self.arm.is_some() { tool } else { None };
        match self.speed_capped(line, robot, safety, scale) {
            Some(capped) => self.prepare_line(&capped, robot, safety, options, tip),
            None => self.prepare_line(line, robot, safety, options, tip),
        }
    }

    /// The move line rewritten to respect the speed cap (times `scale`, which keeps a turning
    /// tool's tip to it), or `None` when it already does (or is no move). A faster `F` word is lowered to the cap. A move without one always gets
    /// an explicit `F`: the speed the app knows when it is within the cap, else the cap, so
    /// the limit never rests on the app's idea of the robot's speed. The comment of the line
    /// is dropped.
    fn speed_capped(
        &self,
        line: &str,
        robot: Option<&RobotState>,
        safety: &SafetySettings,
        scale: f64,
    ) -> Option<String> {
        let cap = safety.speed_cap()? * scale;
        let plan = self.base.plan(line).ok()?;
        let entry = plan.entry?;
        if !matches!(entry.effect, Some(Fx::Move | Fx::Arc)) || !has_axis_word(&plan.parsed) {
            return None;
        }
        let parsed = &plan.parsed;
        if parsed.has('F') && parsed.value('F').is_none() {
            // A bare or broken F word: leave it for the word check to refuse.
            return None;
        }
        // Round down so the number on the wire never exceeds the cap.
        let capped = if self.def.integer_motion {
            cap.floor().max(1.0)
        } else {
            (cap * 1000.0).floor() / 1000.0
        };
        let value = match parsed.value('F') {
            Some(feed) if feed > cap => capped,
            Some(_) => return None,
            // No F: the robot would reuse its own speed, which the app may not know (a
            // command it ignores, a reset, another program). Write one the cap allows.
            None => match robot.and_then(|r| r.motion.feed) {
                Some(known) if known <= capped => known,
                _ => capped,
            },
        };
        let feed = format!("F{}", self.number(value));
        let first = command_text(line).split_whitespace().next()?;
        let (name, _) = split_code(first);
        let mut out = vec![name.to_string()];
        let mut replaced = false;
        for word in &parsed.words {
            if word.letter == Some('F') && !replaced {
                out.push(feed.clone());
                replaced = true;
            } else if word.letter != Some('F') {
                out.push(word.text.clone());
            }
        }
        if !replaced {
            out.push(feed);
        }
        Some(out.join(" "))
    }

    fn prepare_line(
        &self,
        line: &str,
        robot: Option<&RobotState>,
        safety: &SafetySettings,
        options: &DeviceOptions,
        tool: Option<[f64; 3]>,
    ) -> Result<Outgoing> {
        let plan = self.base.plan(line)?;
        let fresh;
        let robot = match robot {
            Some(robot) => robot,
            None => {
                fresh = self.fresh();
                &fresh
            }
        };
        self.gate_stop(&plan, robot)?;
        let Some(entry) = plan.entry else {
            // Not in this model's table. A G code that names an axis (anywhere in a word,
            // so `I10Y5` counts) may still be a move on some firmware; where it would go
            // cannot be checked, so like every move it waits until the robot is homed.
            let names_axis = plan.parsed.words.iter().any(|word| {
                word.text
                    .chars()
                    .any(|c| AXES.contains(&c.to_ascii_uppercase()))
            });
            if plan.parsed.is_code() && plan.parsed.head.starts_with('G') && names_axis {
                self.gate_home(robot, safety)?;
            }
            return Ok(self.base.outgoing(&plan, safety, None, None));
        };
        match entry.effect {
            Some(Fx::Move) => {
                Self::check_words(&plan.parsed)?;
                if !has_axis_word(&plan.parsed) {
                    // Motion words only: the line sets parameters and nothing moves.
                    return Ok(self.base.outgoing(
                        &plan,
                        safety,
                        Some(CommandClass::Change),
                        Some(safety.command_timeout_ms),
                    ));
                }
                self.gate_home(robot, safety)?;
                let travel = self.travel(&plan.parsed, robot);
                self.check_travel(&travel, options)?;
                self.check_arm(&travel, robot, true)?;
                self.check_keep_out(&plan.parsed, &travel, tool, false, options)?;
                let seconds = self.move_seconds(entry, &plan.parsed, robot, &travel);
                let timeout = self.base.motion_timeout(safety, seconds);
                Ok(self.base.outgoing(&plan, safety, None, Some(timeout)))
            }
            Some(Fx::Arc) => {
                Self::check_words(&plan.parsed)?;
                self.gate_home(robot, safety)?;
                let travel = self.travel(&plan.parsed, robot);
                self.check_travel(&travel, options)?;
                self.check_arm(&travel, robot, false)?;
                self.check_keep_out(&plan.parsed, &travel, tool, true, options)?;
                Ok(self.base.outgoing(&plan, safety, None, None))
            }
            Some(Fx::Joint) => {
                Self::check_words(&plan.parsed)?;
                self.gate_home(robot, safety)?;
                self.check_joint_angles(&plan.parsed, robot)?;
                Ok(self.base.outgoing(&plan, safety, None, None))
            }
            Some(Fx::Jog) => {
                self.gate_home(robot, safety)?;
                self.check_jog_speed(&plan.parsed, safety)?;
                Ok(self.base.outgoing(&plan, safety, None, None))
            }
            Some(Fx::Buffer | Fx::BufferUpload) => Err(Error::invalid(format!(
                "`{}` is written by the app itself, for a move that turns the tool or has an output on its path (OUT): write the move instead",
                plan.parsed.head
            ))),
            _ => Ok(self.base.outgoing(&plan, safety, None, None)),
        }
    }

    /// `G91` … `G90` around lines that must run in relative mode. They are left out only
    /// when this session switched the robot to relative mode itself.
    fn relative(&self, robot: &RobotState, mut lines: Vec<String>) -> Vec<String> {
        if robot.absolute {
            lines.insert(0, "G91".to_string());
            lines.push("G90".to_string());
        }
        lines
    }

    fn tool(&self, kind: EndEffectorKind) -> Result<&ToolDef> {
        self.def
            .tools
            .iter()
            .find(|tool| EndEffectorKind::from(tool.kind) == kind)
            .ok_or_else(|| {
                Error::unsupported(format!(
                    "{} has no {} end effector",
                    self.base.info.name,
                    tool_name(kind)
                ))
            })
    }

    fn tool_lines(
        &self,
        robot: &RobotState,
        options: &DeviceOptions,
        on: bool,
        value: Option<f64>,
    ) -> Result<Vec<String>> {
        let selected = robot.end_effector.kind;
        let fallback = self
            .def
            .default_tool
            .map_or(EndEffectorKind::None, EndEffectorKind::from);
        let kind = [selected, options.end_effector, fallback]
            .into_iter()
            .find(|kind| *kind != EndEffectorKind::None)
            .ok_or_else(|| {
                Error::unsupported(format!("{} has no end effector", self.base.info.name))
            })?;
        let tool = self.tool(kind)?;
        let name = tool_name(kind);
        let mut lines = Vec::new();
        if selected == EndEffectorKind::None {
            // The app does not know which tool the firmware has selected: say it first.
            lines.extend(tool.select.clone());
        }
        if !on {
            let off = tool.off.as_ref().ok_or_else(|| {
                Error::unsupported(format!("the {name} cannot be switched on or off"))
            })?;
            lines.push(off.clone());
            return Ok(lines);
        }
        match value {
            Some(value) => {
                let (Some(template), Some(min), Some(max)) =
                    (&tool.on_value, tool.value_min, tool.value_max)
                else {
                    return Err(Error::invalid(format!("the {name} takes no level")));
                };
                if !value.is_finite() || value < min || value > max {
                    return Err(Error::invalid(format!(
                        "the {name} level must be between {} and {}",
                        fmt(min),
                        fmt(max)
                    )));
                }
                lines.push(template.replace("{value}", &fmt_int(value)));
            }
            None if tool.value_required => {
                return Err(Error::invalid(format!("the {name} needs a level")));
            }
            None => match (&tool.on, &tool.on_value, tool.value_default) {
                (Some(on), _, _) => lines.push(on.clone()),
                (None, Some(template), Some(default)) => {
                    lines.push(template.replace("{value}", &fmt_int(default)));
                }
                _ => {
                    return Err(Error::unsupported(format!(
                        "the {name} cannot be switched on or off"
                    )));
                }
            },
        }
        Ok(lines)
    }

    fn output_line(&self, index: u8, analog: bool, value: f64) -> Result<String> {
        let info = &self.base.info;
        let (count, what) = if analog {
            (info.pwm_outputs, "PWM output")
        } else {
            (info.digital_outputs, "digital output")
        };
        let io = self
            .def
            .io
            .as_ref()
            .filter(|_| count > 0)
            .ok_or_else(|| Error::unsupported(format!("{} has no {what}s", info.name)))?;
        if index >= count {
            return Err(Error::invalid(format!(
                "{what} {index} does not exist: {} has {count}",
                info.name
            )));
        }
        if !value.is_finite() {
            return Err(Error::invalid("the output value must be a number"));
        }
        let missing = || Error::unsupported(format!("{} cannot set a {what}", info.name));
        if analog {
            let max = io.pwm_max.unwrap_or(255.0);
            if value < 0.0 || value > max {
                return Err(Error::invalid(format!(
                    "a PWM value must be between 0 and {}",
                    fmt(max)
                )));
            }
            let template = io.pwm_set.as_ref().ok_or_else(missing)?;
            Ok(template
                .replace("{index}", &index.to_string())
                .replace("{value}", &fmt_int(value)))
        } else {
            let template = if value == 1.0 {
                &io.digital_on
            } else if value == 0.0 {
                &io.digital_off
            } else {
                return Err(Error::invalid("a digital output takes 0 or 1"));
            };
            let template = template.as_ref().ok_or_else(missing)?;
            Ok(template.replace("{index}", &index.to_string()))
        }
    }

    fn read_input_lines(&self) -> Result<Vec<String>> {
        let info = &self.base.info;
        let none = || Error::unsupported(format!("{} has no inputs to read", info.name));
        let read = self
            .def
            .io
            .as_ref()
            .and_then(|io| io.read_inputs.as_ref())
            .ok_or_else(none)?;
        let pins = |count: u8, letter: char| {
            (0..count)
                .map(|index| format!("{letter}{index}"))
                .collect::<Vec<_>>()
                .join(" ")
        };
        let mut lines = Vec::new();
        if info.digital_inputs > 0 {
            lines.push(format!("{read} {}", pins(info.digital_inputs, 'I')));
        }
        if info.analog_inputs > 0 {
            lines.push(format!("{read} {}", pins(info.analog_inputs, 'A')));
        }
        if lines.is_empty() {
            return Err(none());
        }
        Ok(lines)
    }

    /// The motion setup of a session: the cautious values when that setting is on, otherwise
    /// a look at what the robot uses.
    fn motion_setup(&self, safety: &SafetySettings) -> Vec<String> {
        let cautious = match &self.base.info.motion {
            // Checked when the profile loaded, so this cannot fail here.
            Some(caps) if safety.cautious_motion => self
                .dialect
                .set_motion_lines(self, &caps.cautious, &self.fresh())
                .ok(),
            _ => None,
        };
        cautious.unwrap_or_else(|| self.def.motion_query.iter().cloned().collect())
    }

    /// Home is where a session is set up, because it is the first thing a robot can be
    /// relied on to run: leave the software stop, home, absolute mode, the motion setup,
    /// then read the position. With `resume_only_when_stopped`, the first line (validated to
    /// be the resume) goes out only while the stop latch is on.
    fn home_lines(&self, robot: &RobotState, safety: &SafetySettings) -> Vec<String> {
        let skip_resume = self.def.resume_only_when_stopped && !robot.stopped;
        let mut lines = Vec::new();
        for (index, line) in self.def.home.iter().enumerate() {
            if index == 0 && skip_resume {
                continue;
            }
            if line == MOTION_SETUP {
                lines.extend(self.motion_setup(safety));
            } else {
                lines.push(line.clone());
            }
        }
        lines
    }

    /// The motion parameters of a typed move. With cautious motion on, a parameter that
    /// neither the action gives nor this session has set or read travels with the move, so
    /// a robot that was not homed in this session (Home does the motion setup) still does
    /// not run at whatever was left in its controller.
    fn move_motion(
        &self,
        asked: MotionParams,
        robot: &RobotState,
        safety: &SafetySettings,
    ) -> MotionParams {
        let Some(caps) = self
            .base
            .info
            .motion
            .as_ref()
            .filter(|_| safety.cautious_motion)
        else {
            return asked;
        };
        let known = &robot.motion;
        let fill = |asked: Option<f64>, known: Option<f64>, cautious: Option<f64>| {
            asked.or(cautious.filter(|_| known.is_none()))
        };
        // The two edge speeds go together: one firmware has a single value for both.
        let edges = asked.start_speed.is_none() && asked.end_speed.is_none();
        let edge = |known: Option<f64>, cautious: Option<f64>| {
            cautious.filter(|_| edges && known.is_none())
        };
        MotionParams {
            feed: fill(asked.feed, known.feed, caps.cautious.feed),
            accel: fill(asked.accel, known.accel, caps.cautious.accel),
            jerk: fill(asked.jerk, known.jerk, caps.cautious.jerk),
            start_speed: asked
                .start_speed
                .or(edge(known.start_speed, caps.cautious.start_speed)),
            end_speed: asked
                .end_speed
                .or(edge(known.end_speed, caps.cautious.end_speed)),
        }
    }

    /// Lines that put back the robot's working motion values after a jog or a Go to that
    /// used its own. The firmware keeps the last `F` (and the other values) for the moves
    /// after it, so without them a program started later would run at the jog speed.
    /// Nothing is restored that the app does not know.
    fn restore_lines(&self, used: &MotionParams, robot: &RobotState) -> Result<Vec<String>> {
        let known = &robot.motion;
        let differs = |used: Option<f64>, known: Option<f64>| match (used, known) {
            (Some(used), Some(known)) if (used - known).abs() > 0.0005 => Some(known),
            _ => None,
        };
        let back = MotionParams {
            feed: differs(used.feed, known.feed),
            accel: differs(used.accel, known.accel),
            jerk: differs(used.jerk, known.jerk),
            start_speed: differs(used.start_speed, known.start_speed),
            end_speed: differs(used.end_speed, known.end_speed),
        };
        if back == MotionParams::default() {
            return Ok(Vec::new());
        }
        self.dialect.set_motion_lines(self, &back, robot)
    }

    /// The distance of one jog move, checked: a number, not zero, and for X, Y and Z not
    /// below the smallest move the firmware makes.
    fn jog_step(&self, axis: Axis, distance: f64) -> Result<f64> {
        self.need_axis(axis)?;
        if !distance.is_finite() {
            return Err(Error::invalid("the jog distance must be a number"));
        }
        let step = round3(distance);
        if step == 0.0 {
            return Err(Error::invalid("the jog distance is zero"));
        }
        let linear = matches!(axis, Axis::X | Axis::Y | Axis::Z);
        if linear && step.abs() < self.min_step() - 1e-9 {
            return Err(Error::invalid(format!(
                "{} does not move less than {} mm",
                self.base.info.name,
                fmt(self.min_step())
            )));
        }
        Ok(step)
    }

    /// The raw lines of a typed action. The stop, homing and workspace gates are applied
    /// afterwards, line by line, by the same code that checks raw lines.
    fn action_lines(
        &self,
        action: &DeviceAction,
        robot: &RobotState,
        safety: &SafetySettings,
        options: &DeviceOptions,
    ) -> Result<Vec<String>> {
        let info = &self.base.info;
        match action {
            DeviceAction::Home => {
                if let Some(fault) = robot.drives.as_ref().and_then(|d| d.fault.as_ref()) {
                    return Err(Error::new(
                        ErrorCode::DriveFault,
                        format!(
                            "{} reports a drive fault ({fault}): check the arm, clear the fault from the console (M208), then home",
                            info.name
                        ),
                    ));
                }
                Ok(self.home_lines(robot, safety))
            }
            DeviceAction::Jog {
                axis,
                distance,
                feed,
            } => {
                let step = self.jog_step(*axis, *distance)?;
                let motion = MotionParams {
                    feed: *feed,
                    ..MotionParams::default()
                };
                self.check_motion(&motion)?;
                let motion = self.move_motion(motion, robot, safety);
                // An arm turns about the tool's tip (the flange without a tool) and about the
                // robot's own axes, like its held jog: the step is written as the absolute pose
                // it ends at. A relative turn would swing the tip, and adding the step to the
                // angle would turn about other axes.
                if self.arm.is_some()
                    && matches!(axis, Axis::W | Axis::U | Axis::V)
                    && robot.absolute
                {
                    let pose = self.robot_turn_step(robot, options, *axis, step)?;
                    let here = tool::rebased(robot, tool::tool_of(options));
                    let coords = AXES
                        .iter()
                        .zip(pose)
                        .map(|(letter, value)| format!("{letter}{}", fmt(value)))
                        .collect::<Vec<_>>()
                        .join(" ");
                    let mut lines = self.dialect.move_lines(self, &coords, &motion, &here)?;
                    lines.extend(self.restore_lines(&motion, robot)?);
                    return Ok(lines);
                }
                let coords = format!("{}{}", AXES[axis_index(*axis)], fmt(step));
                let lines = self.dialect.move_lines(self, &coords, &motion, robot)?;
                let mut lines = self.relative(robot, lines);
                lines.extend(self.restore_lines(&motion, robot)?);
                Ok(lines)
            }
            DeviceAction::ToolJog {
                axis,
                distance,
                feed,
            } => {
                let step = self.jog_step(*axis, *distance)?;
                let motion = MotionParams {
                    feed: *feed,
                    ..MotionParams::default()
                };
                self.check_motion(&motion)?;
                let motion = self.move_motion(motion, robot, safety);
                let pose = self.tool_step(robot, options, *axis, step)?;
                let coords = AXES
                    .iter()
                    .zip(pose)
                    .map(|(letter, value)| format!("{letter}{}", fmt(value)))
                    .collect::<Vec<_>>()
                    .join(" ");
                let here = tool::rebased(robot, tool::tool_of(options));
                let mut lines = self.dialect.move_lines(self, &coords, &motion, &here)?;
                lines.extend(self.restore_lines(&motion, robot)?);
                Ok(lines)
            }
            DeviceAction::MoveTo {
                target,
                relative,
                motion,
            } => {
                let values = [
                    (Axis::X, target.x),
                    (Axis::Y, target.y),
                    (Axis::Z, target.z),
                    (Axis::W, target.w),
                    (Axis::U, target.u),
                    (Axis::V, target.v),
                ];
                let mut coords = Vec::new();
                for (axis, value) in values {
                    let Some(value) = value else {
                        continue;
                    };
                    self.need_axis(axis)?;
                    if !value.is_finite() {
                        return Err(Error::invalid(format!(
                            "the {} target must be a number",
                            AXIS_NAMES[axis_index(axis)]
                        )));
                    }
                    coords.push(format!("{}{}", AXES[axis_index(axis)], fmt(value)));
                }
                if coords.is_empty() {
                    return Err(Error::invalid("the move names no axis"));
                }
                let motion = motion.unwrap_or_default();
                self.check_motion(&motion)?;
                if *relative {
                    let offset = |v: Option<f64>| round3(v.unwrap_or(0.0));
                    let linear = (offset(target.x).powi(2)
                        + offset(target.y).powi(2)
                        + offset(target.z).powi(2))
                    .sqrt();
                    let turning = offset(target.w)
                        .abs()
                        .max(offset(target.u).abs())
                        .max(offset(target.v).abs());
                    let too_short = if linear == 0.0 {
                        turning == 0.0
                    } else {
                        linear < self.min_step() - 1e-9
                    };
                    if too_short {
                        return Err(Error::invalid(format!(
                            "{} does not move less than {} mm",
                            info.name,
                            fmt(self.min_step())
                        )));
                    }
                }
                let motion = self.move_motion(motion, robot, safety);
                let mut lines = self
                    .dialect
                    .move_lines(self, &coords.join(" "), &motion, robot)?;
                let restore = self.restore_lines(&motion, robot)?;
                let mut lines = if *relative {
                    self.relative(robot, lines)
                } else {
                    // Absolute mode is set by Home. Until this session has homed the robot
                    // the mode in its controller is a guess, so the move says it first.
                    if !robot.absolute || robot.homed != HomeState::Homed {
                        lines.insert(0, "G90".to_string());
                    }
                    lines
                };
                lines.extend(restore);
                Ok(lines)
            }
            DeviceAction::SetMotion { motion } => {
                self.check_motion(motion)?;
                self.dialect.set_motion_lines(self, motion, robot)
            }
            DeviceAction::SetEndEffector { on, value } => {
                self.tool_lines(robot, options, *on, *value)
            }
            DeviceAction::SelectEndEffector { kind } => {
                if *kind == EndEffectorKind::None {
                    return Err(Error::invalid("choose an end effector to select"));
                }
                let tool = self.tool(*kind)?;
                let select = tool.select.as_ref().ok_or_else(|| {
                    Error::unsupported(format!(
                        "{} cannot select the {}",
                        info.name,
                        tool_name(*kind)
                    ))
                })?;
                Ok(vec![select.clone()])
            }
            DeviceAction::SetOutput {
                index,
                analog,
                value,
            } => Ok(vec![self.output_line(*index, *analog, *value)?]),
            DeviceAction::ReadInputs => self.read_input_lines(),
            DeviceAction::SetMotors { enabled } => {
                let line = if *enabled {
                    &self.def.motors_on
                } else {
                    &self.def.motors_off
                };
                let line = line.as_ref().ok_or_else(|| {
                    Error::unsupported(format!(
                        "{} has no command to switch its motors {}",
                        info.name,
                        if *enabled { "on" } else { "off" }
                    ))
                })?;
                Ok(vec![line.clone()])
            }
            DeviceAction::QueryPosition => Ok(vec![self.def.position_query.clone()]),
            DeviceAction::ConveyorSetMode { .. }
            | DeviceAction::ConveyorRun { .. }
            | DeviceAction::ConveyorMoveTo { .. }
            | DeviceAction::EncoderRead
            | DeviceAction::EncoderReset
            | DeviceAction::EncoderAutoReport { .. }
            | DeviceAction::SliderHome
            | DeviceAction::SliderMoveTo { .. }
            | DeviceAction::SliderRelease
            | DeviceAction::WriteSignal { .. } => Err(wrong_action(info, action)),
        }
    }

    /// The robot reached the target of a finished move line.
    fn commit_move(robot: &mut RobotState, command: &Parsed) {
        let words = AXES.map(|letter| command.value(letter));
        if robot.absolute {
            let full = words[..3].iter().all(Option::is_some);
            let mut position = match robot.position {
                Some(position) => position,
                None if full => Position::default(),
                None => return,
            };
            for (index, word) in words.iter().enumerate() {
                if let Some(value) = word {
                    set_axis(&mut position, index, *value);
                }
            }
            robot.position = Some(position);
            if full {
                robot.position_trusted = robot.homed == HomeState::Homed;
            }
        } else if let Some(mut position) = robot.position {
            for (index, word) in words.iter().enumerate() {
                if let (Some(offset), Some(from)) = (word, get_axis(&position, index)) {
                    set_axis(&mut position, index, round3(from + offset));
                }
            }
            robot.position = Some(position);
        }
    }

    fn tool_on(robot: &mut RobotState, value: Option<f64>) {
        robot.end_effector.on = true;
        robot.end_effector.value = value;
    }

    fn tool_off(robot: &mut RobotState) {
        robot.end_effector.on = false;
        robot.end_effector.value = None;
    }

    /// `M03`/`M04`: outputs, PWM and the selected tool. A digital output follows `W` when
    /// the line has one (`M03 D1 W0` switches it off, as on Delta X S); without `W` it is
    /// switched on.
    fn commit_io_on(&self, robot: &mut RobotState, command: &Parsed, pwm_scale: f64) {
        if tool_scope(command) {
            return;
        }
        let mut any = false;
        let digital_on = command.value('W') != Some(0.0);
        for word in &command.words {
            match (word.letter, word.value) {
                (Some('D'), Some(value)) => {
                    any = true;
                    let Some(index) = pin(value) else {
                        continue;
                    };
                    // The tool's own output (D4 on Delta X 3) has no point of its own there,
                    // so this changes nothing; on Delta X S it is an ordinary output too.
                    set_point(
                        &mut robot.outputs,
                        index,
                        false,
                        f64::from(u8::from(digital_on)),
                    );
                    if Some(index) == self.def.tool_output {
                        if digital_on {
                            Self::tool_on(robot, None);
                        } else {
                            Self::tool_off(robot);
                        }
                    }
                }
                (Some('P'), Some(value)) => {
                    any = true;
                    if let (Some(index), Some(level)) = (pin(value), command.value('W')) {
                        set_point(&mut robot.outputs, index, true, round3(level * pwm_scale));
                    }
                }
                (Some('S'), Some(value)) => {
                    any = true;
                    Self::tool_on(robot, Some(value));
                }
                _ => {}
            }
        }
        if !any {
            Self::tool_on(robot, None);
        }
    }

    /// `M05`: bare = the selected tool, `D<n>` = one output, `P<n>` = one PWM output.
    fn commit_io_off(&self, robot: &mut RobotState, command: &Parsed) {
        if tool_scope(command) {
            return;
        }
        let mut any = false;
        for word in &command.words {
            match (word.letter, word.value) {
                (Some('D'), Some(value)) => {
                    any = true;
                    let Some(index) = pin(value) else {
                        continue;
                    };
                    set_point(&mut robot.outputs, index, false, 0.0);
                    if Some(index) == self.def.tool_output {
                        Self::tool_off(robot);
                    }
                }
                (Some('P'), Some(value)) => {
                    any = true;
                    if let Some(index) = pin(value) {
                        set_point(&mut robot.outputs, index, true, 0.0);
                    }
                }
                _ => {}
            }
        }
        if !any {
            Self::tool_off(robot);
        }
    }

    /// The tool a select line (`M360 E1`) stands for; `None` when the profile has none.
    fn selected_tool(&self, command: &Parsed) -> EndEffectorKind {
        self.def
            .tools
            .iter()
            .find(|tool| {
                tool.select
                    .as_deref()
                    .and_then(crate::line::parse)
                    .is_some_and(|select| {
                        select.head == command.head && select.rest == command.rest
                    })
            })
            .map_or(EndEffectorKind::None, |tool| tool.kind.into())
    }
}

fn tool_name(kind: EndEffectorKind) -> &'static str {
    match kind {
        EndEffectorKind::None => "end effector",
        EndEffectorKind::Vacuum => "vacuum",
        EndEffectorKind::Gripper => "gripper",
        EndEffectorKind::Pen => "pen",
        EndEffectorKind::Laser => "laser",
        EndEffectorKind::Custom => "custom tool",
    }
}

impl Protocol for Robot {
    fn info(&self) -> &ProfileInfo {
        &self.base.info
    }

    fn initial_state(&self) -> DeviceState {
        DeviceState {
            robot: Some(self.fresh()),
            ..DeviceState::default()
        }
    }

    fn handshake(&self) -> ProbeStep {
        self.base.handshake()
    }

    fn identify(&self) -> Vec<Outgoing> {
        self.base.identify()
    }

    fn on_identity(&self, identity: &mut DeviceIdentity, query: &str, replies: &[String]) {
        fold_identity(identity, query, replies);
    }

    /// Connecting only asks. A robot in its software stop queues or refuses everything
    /// else, and nothing here may resume it: absolute mode and the motion setup wait for
    /// Home, which the operator starts.
    fn on_connect(&self, safety: &SafetySettings, _options: &DeviceOptions) -> Vec<Outgoing> {
        self.base.plain_lines(&self.def.connect_queries, safety)
    }

    fn encode(&self, action: &DeviceAction, ctx: &EncodeCtx<'_>) -> Result<Vec<Outgoing>> {
        let fresh;
        let robot = match &ctx.state.robot {
            Some(robot) => robot,
            None => {
                fresh = self.fresh();
                &fresh
            }
        };
        let moves = matches!(
            action,
            DeviceAction::Jog { .. }
                | DeviceAction::ToolJog { .. }
                | DeviceAction::MoveTo { .. }
                | DeviceAction::SetMotion { .. }
        );
        if moves && robot.tracking.is_some() {
            return Err(Error::invalid(format!(
                "{} is following a conveyor: send SYNC OFF (or press Home) before moving it by hand",
                self.base.info.name
            )));
        }
        let lines = self.action_lines(action, robot, ctx.safety, ctx.options)?;
        // A typed action may use a line only the operator sends (Elbot's motors off: the arm
        // loses its holding torque); AI clients and programs are refused it here too.
        for line in &lines {
            self.base.gate_operator_only(line, ctx.origin)?;
        }
        sequence(self, &lines, ctx)
    }

    /// A segment of X, Y or Z, on a robot that is where the app thinks, in absolute mode
    /// and not following a conveyor, is one move to the next point: `G01 X12.5 F20`. No
    /// `G91 … G90` around it and no working speed put back after it (the hold's end does
    /// that), so the robot gets one line per segment and moves on evenly. Anything else is
    /// a plain jog.
    fn encode_hold_segment(
        &self,
        action: &DeviceAction,
        ctx: &EncodeCtx<'_>,
    ) -> Result<Vec<Outgoing>> {
        let DeviceAction::Jog {
            axis,
            distance,
            feed,
        } = action
        else {
            return self.encode(action, ctx);
        };
        let index = axis_index(*axis);
        let from = ctx
            .state
            .robot
            .as_ref()
            .filter(|r| r.absolute && r.position_trusted && r.tracking.is_none() && index < 3)
            .and_then(|r| r.position.and_then(|p| get_axis(&p, index)).map(|v| (r, v)));
        let Some((robot, from)) = from else {
            return self.encode(action, ctx);
        };
        let step = self.jog_step(*axis, *distance)?;
        // Where the move line carries its own start and end speed (Delta X 3), a held
        // segment starts and ends near the hold's speed, so the robot does not come to rest
        // between segments (with the cautious S0 E0 it would stop every 0.1 s and judder).
        // The edges stay at most HOLD_EDGE_MAX: a release still stops the tool from a walk.
        let edge = self
            .dialect
            .edges_on_move_line()
            .then(|| feed.or(robot.motion.feed))
            .flatten()
            .filter(|f| f.is_finite() && *f > 0.0)
            .map(|f| f.min(HOLD_EDGE_MAX));
        let motion = MotionParams {
            feed: *feed,
            start_speed: edge,
            end_speed: edge,
            ..MotionParams::default()
        };
        self.check_motion(&motion)?;
        let motion = self.move_motion(motion, robot, ctx.safety);
        let coords = format!("{}{}", AXES[index], fmt(round3(from + step)));
        let lines = self.dialect.move_lines(self, &coords, &motion, robot)?;
        sequence(self, &lines, ctx)
    }

    /// The working motion values the hold started with, where its segments changed them.
    fn encode_hold_end(&self, start: &DeviceState, ctx: &EncodeCtx<'_>) -> Result<Vec<Outgoing>> {
        let (Some(now), Some(start)) = (ctx.state.robot.as_ref(), start.robot.as_ref()) else {
            return Ok(Vec::new());
        };
        let mut back = start.clone();
        // A follow sets the start and end speed of an X2-like robot, also when the app did
        // not know them before: they go back to what Home or a typed move would use.
        if let Some(caps) = self.base.info.motion.as_ref() {
            let usual = if ctx.safety.cautious_motion {
                &caps.cautious
            } else {
                &caps.default
            };
            back.motion.start_speed = back.motion.start_speed.or(usual.start_speed);
            back.motion.end_speed = back.motion.end_speed.or(usual.end_speed);
        }
        let lines = self.restore_lines(&now.motion, &back)?;
        sequence(self, &lines, ctx)
    }

    /// A follow segment is one absolute move line. With a robot whose move lines carry the
    /// start and end speed (Delta X 3, XS) the segment's speed ramps from its start to its
    /// end speed, so the speed is continuous from one segment to the next. A robot with a
    /// single start/end speed setting (Delta X 2) gets that setting at the run's top speed
    /// once, so it does not slow down at every joint, and each segment runs at its mean
    /// speed. The working values go back at the end ([`Protocol::encode_hold_end`]).
    fn firmware_jog_heartbeat_ms(&self) -> Option<u64> {
        self.def.jog.as_ref().map(|jog| jog.every_ms)
    }

    fn keep_alive(&self, line: &str) -> Option<(String, u64)> {
        self.path_beat(line)
    }

    /// `Start` is the profile's start line for the axis, its speed within the firmware's
    /// and the speed cap's; `Beat` the heartbeat; `End` the stop line and the position
    /// question (only the question when the robot is already stopped).
    fn encode_firmware_jog(
        &self,
        step: &FirmwareJog,
        ctx: &EncodeCtx<'_>,
    ) -> Result<Vec<Outgoing>> {
        let Some(jog) = &self.def.jog else {
            return Err(Error::unsupported(format!(
                "{} has no firmware jog",
                self.base.info.name
            )));
        };
        let lines = match step {
            FirmwareJog::Start { axis, speed } | FirmwareJog::Tool { axis, speed } => {
                let frame = if matches!(step, FirmwareJog::Tool { .. }) {
                    if self.arm.is_none() || !jog.start.contains("{frame}") {
                        return Err(Error::unsupported(format!(
                            "{} does not jog in its tool's frame",
                            self.base.info.name
                        )));
                    }
                    "1"
                } else {
                    "0"
                };
                if ctx
                    .state
                    .robot
                    .as_ref()
                    .is_some_and(|r| r.tracking.is_some())
                {
                    return Err(Error::invalid(format!(
                        "{} is following a conveyor: send SYNC OFF (or press Home) before moving it by hand",
                        self.base.info.name
                    )));
                }
                let name = AXES[axis_index(*axis)].to_ascii_lowercase().to_string();
                let Some(word) = jog.words.get(&name) else {
                    return Err(Error::unsupported(format!(
                        "{} cannot jog {}",
                        self.base.info.name,
                        name.to_uppercase()
                    )));
                };
                let max = self.jog_max(jog, &name, ctx.safety);
                let speed = speed.clamp(-max, max);
                if !speed.is_finite() || speed.abs() < 1e-6 {
                    return Err(Error::invalid("a jog needs a speed"));
                }
                let speed = (speed * 100.0).round() / 100.0;
                let mut line = jog
                    .start
                    .replace("{frame}", frame)
                    .replace("{word}", word)
                    .replace("{speed}", &fmt(speed));
                // An arm's tool: the firmware turns about its tip, as the app shows it.
                let tool = self.arm.as_ref().and_then(|_| tool::tool_of(ctx.options));
                if let (Some(words), Some([x, y, z])) = (&jog.tool, tool) {
                    line.push(' ');
                    line.push_str(
                        &words
                            .replace("{x}", &fmt(x))
                            .replace("{y}", &fmt(y))
                            .replace("{z}", &fmt(z)),
                    );
                }
                vec![line]
            }
            FirmwareJog::Joint { joint, speed } => {
                if ctx
                    .state
                    .robot
                    .as_ref()
                    .is_some_and(|r| r.tracking.is_some())
                {
                    return Err(Error::invalid(format!(
                        "{} is following a conveyor: send SYNC OFF (or press Home) before moving it by hand",
                        self.base.info.name
                    )));
                }
                let (Some(start), Some(arm)) = (&jog.joint_start, &self.arm) else {
                    return Err(Error::unsupported(format!(
                        "{} does not jog its joints",
                        self.base.info.name
                    )));
                };
                if !(1..=6).contains(joint) {
                    return Err(Error::invalid(format!(
                        "{} has joints 1 to 6, not {joint}",
                        self.base.info.name
                    )));
                }
                let speed = speed.clamp(-jog.max_turn, jog.max_turn);
                if !speed.is_finite() || speed.abs() < 1e-6 {
                    return Err(Error::invalid("a jog needs a speed"));
                }
                // Already at the limit the jog turns towards: nothing to do but be refused.
                let index = usize::from(*joint - 1);
                if let Some(q) = ctx.state.robot.as_ref().and_then(|r| r.joints) {
                    let at_limit = if speed > 0.0 {
                        q[index] >= arm.max[index] - THETA_TOLERANCE
                    } else {
                        q[index] <= arm.min[index] + THETA_TOLERANCE
                    };
                    if at_limit {
                        return Err(outside(
                            "Joint",
                            format!(
                                "joint {joint} is at its limit ({} to {} degrees)",
                                fmt(arm.min[index]),
                                fmt(arm.max[index])
                            ),
                        ));
                    }
                }
                let speed = (speed * 100.0).round() / 100.0;
                vec![start
                    .replace("{index}", &index.to_string())
                    .replace("{speed}", &fmt(speed))]
            }
            FirmwareJog::Beat => vec![jog.heartbeat.clone()],
            FirmwareJog::Look => {
                let mut lines = vec![self.def.position_query.clone()];
                lines.extend(self.def.angles_query.clone());
                lines
            }
            FirmwareJog::End => {
                let stopped = ctx.state.robot.as_ref().is_some_and(|r| r.stopped);
                let mut lines = Vec::new();
                if !stopped {
                    lines.push(jog.stop.clone());
                }
                lines.push(self.def.position_query.clone());
                lines.extend(self.def.angles_query.clone());
                lines
            }
        };
        sequence(self, &lines, ctx)
    }

    fn encode_follow_segment(
        &self,
        segment: &FollowSegment,
        ctx: &EncodeCtx<'_>,
    ) -> Result<Vec<Outgoing>> {
        let name = &self.base.info.name;
        let robot = ctx
            .state
            .robot
            .as_ref()
            .filter(|r| {
                r.absolute
                    && r.position_trusted
                    && r.tracking.is_none()
                    && r.homed == HomeState::Homed
            })
            .ok_or_else(|| {
                Error::new(
                    ErrorCode::NotHomed,
                    format!("{name} must be homed and at a known position to follow a target"),
                )
            })?;
        for axis in [Axis::X, Axis::Y, Axis::Z] {
            self.need_axis(axis)?;
        }
        let FollowSegment {
            x,
            y,
            z,
            start_speed,
            end_speed,
            top_speed,
            turn,
        } = *segment;
        if turn.is_some() {
            for axis in [Axis::W, Axis::U, Axis::V] {
                self.need_axis(axis)?;
            }
        }
        if ![x, y, z, start_speed, end_speed, top_speed]
            .iter()
            .chain(turn.iter().flatten())
            .all(|v| v.is_finite())
            || start_speed < 0.0
            || end_speed < 0.0
            || top_speed <= 0.0
        {
            return Err(Error::invalid(
                "a follow segment needs finite, positive speeds",
            ));
        }
        let number = |v: f64| {
            if self.def.integer_motion {
                v.round()
            } else {
                round3(v)
            }
        };
        let cap = ctx.safety.speed_cap().unwrap_or(f64::INFINITY);
        let motion = if self.dialect.edges_on_move_line() {
            // The firmware keeps the edges below the feed by a margin: the feed is set just
            // above the faster edge, so the edges are used as they are.
            let margin = self.def.edge_speed_margin.unwrap_or(0.0);
            let feed = (start_speed.max(end_speed).ceil() + margin + 1.0).min(cap);
            let edge = |v: f64| number(v.min((feed - margin).max(0.0)));
            MotionParams {
                feed: Some(number(feed)),
                start_speed: Some(edge(start_speed)),
                end_speed: Some(edge(end_speed)),
                ..MotionParams::default()
            }
        } else {
            let top = number(top_speed.min(cap)).max(1.0);
            let edge = (robot.motion.start_speed != Some(top)).then_some(top);
            MotionParams {
                feed: Some(number(((start_speed + end_speed) / 2.0).min(cap)).max(1.0)),
                start_speed: edge,
                end_speed: edge,
                ..MotionParams::default()
            }
        };
        self.check_motion(&motion)?;
        let mut coords = format!(
            "X{} Y{} Z{}",
            fmt(round3(x)),
            fmt(round3(y)),
            fmt(round3(z))
        );
        if let Some([w, u, v]) = turn {
            coords.push_str(&format!(
                " W{} U{} V{}",
                fmt(round3(w)),
                fmt(round3(u)),
                fmt(round3(v))
            ));
        }
        let lines = self.dialect.move_lines(self, &coords, &motion, robot)?;
        sequence(self, &lines, ctx)
    }

    /// Inside the workspace: Z within its range, X–Y within its radius (pulled in along the
    /// line from the centre).
    fn follow_clamp(&self, target: FollowTarget, options: &DeviceOptions) -> FollowTarget {
        let Some(ws) = self.effective_workspace(options) else {
            return target;
        };
        let mut out = target;
        let r = target.x.hypot(target.y);
        if r > ws.radius && r > 0.0 {
            let k = ws.radius / r;
            out.x = (target.x * k * 1000.0).trunc() / 1000.0;
            out.y = (target.y * k * 1000.0).trunc() / 1000.0;
        }
        out.z = target.z.clamp(ws.z_min, ws.z_max);
        // Where the arms reach less far than the radius (low and high in the workspace):
        // the farthest point they reach on the way out from the centre.
        if let Some(geometry) = &self.geometry {
            // Strictly inside the joint limits (the firmware has no slack on them).
            let reach = |k: f64| {
                inverse(&geometry.delta, out.x * k, out.y * k, out.z).is_some_and(|angles| {
                    angles.iter().all(|a| {
                        geometry
                            .theta_min
                            .is_none_or(|min| *a >= min + THETA_TOLERANCE)
                            && geometry
                                .theta_max
                                .is_none_or(|max| *a <= max - THETA_TOLERANCE)
                    })
                })
            };
            if !reach(1.0) && reach(0.0) {
                let (mut lo, mut hi) = (0.0, 1.0);
                for _ in 0..30 {
                    let mid = (lo + hi) / 2.0;
                    if reach(mid) {
                        lo = mid;
                    } else {
                        hi = mid;
                    }
                }
                out.x = (out.x * lo * 1000.0).trunc() / 1000.0;
                out.y = (out.y * lo * 1000.0).trunc() / 1000.0;
            }
        }
        out
    }

    fn prepare_raw(&self, line: &str, ctx: &EncodeCtx<'_>) -> Result<Outgoing> {
        self.base.gate_operator_only(line, ctx.origin)?;
        self.prepare(line, ctx.state.robot.as_ref(), ctx.safety, ctx.options)
    }

    fn admit_raw(
        &self,
        line: &str,
        ctx: &EncodeCtx<'_>,
        state: &mut DeviceState,
    ) -> Result<Vec<Outgoing>> {
        // A line queued behind moves that have not ended starts where they leave the robot:
        // it is checked from there, and so is a relative or partly written move.
        let queued = queued_state(ctx.state);
        let ctx = EncodeCtx {
            state: queued.as_ref().unwrap_or(ctx.state),
            safety: ctx.safety,
            options: ctx.options,
            origin: ctx.origin,
            now_s: ctx.now_s,
            baud: ctx.baud,
        };
        // A path through several points, played from the arm's joint buffer as one move.
        if let Some(buffered) = self.path_line(line, &ctx)? {
            self.note_buffered(state, buffered.end);
            return Ok(buffered.outs);
        }
        // A line written in the work frame in use goes on in the robot's coordinates.
        let framed = self.line_out_of_frame(line, &ctx)?;
        let line = framed.as_deref().unwrap_or(line);
        // A move whose tip keeps to its own path, played from the arm's joint buffer.
        if let Some(buffered) = self.buffered(line, &ctx)? {
            self.note_buffered(state, buffered.end);
            return Ok(buffered.outs);
        }
        let outs = self.admit_line(line, &ctx, state)?;
        self.note_queued_end(ctx.state, &outs, state);
        Ok(outs)
    }

    fn on_write(&self, state: &mut DeviceState, out: &mut Outgoing, ctx: &EncodeCtx<'_>) {
        self.write_leg(state, out, ctx);
        // From now on the app keeps the position of the tip of the tool the robot has now.
        if self.arm.is_some() {
            if let Some(robot) = state.robot.as_mut() {
                tool::set_tool(robot, tool::tool_of(ctx.options));
            }
        }
    }

    fn on_sent(&self, state: &mut DeviceState, line: &str) {
        self.at_flange(state, |state| self.sent(state, line));
    }

    fn on_line(&self, state: &mut DeviceState, in_flight: Option<&str>, line: &str) -> LineClass {
        let class = self.at_flange(state, |state| {
            let class = self.read_line(state, in_flight, line);
            self.track_joints(state);
            class
        });
        // Nothing in flight moves the robot: no queued move is waiting to end. (Lines still
        // queued are then checked from where the robot is, as before they were tracked.)
        if let Some(robot) = state.robot.as_mut() {
            if !robot.moving && in_flight.is_none() {
                robot.queued_end = None;
            }
        }
        class
    }

    fn on_complete(&self, state: &mut DeviceState, line: &str, ok: bool) {
        self.at_flange(state, |state| {
            self.complete(state, line, ok);
            self.track_joints(state);
        });
        // The last move queued has ended (or one before it failed): the robot is where it
        // is, nothing is waiting to move it further.
        if let Some(robot) = state.robot.as_mut() {
            let reached = match (&robot.queued_end, &robot.position) {
                (Some(end), Some(at)) => {
                    let mut flange = *at;
                    tool::rebase(&mut flange, robot.tool, None);
                    ok && same_place(end, &flange)
                }
                _ => false,
            };
            if reached || !ok {
                robot.queued_end = None;
            }
        }
    }

    /// A firmware without a software stop says nothing to `Emergency:Resume`: there is no
    /// stop to leave, and `Emergency:Stop` will be ignored as well.
    fn on_unanswered(&self, state: &mut DeviceState, line: &str) {
        let Some(robot) = state.robot.as_mut() else {
            return;
        };
        if let Some((_, Some(entry))) = self.base.in_flight(Some(line)) {
            if entry.effect == Some(Fx::Resume) {
                robot.stopped = false;
                robot.stop_ignored = true;
            }
        }
    }

    /// A homing command sent as a raw line (a script, the console) leaves the robot homed
    /// at a position nobody told the app: ask for it, as the Home action does.
    fn follow_up(&self, state: &DeviceState, line: &str, safety: &SafetySettings) -> Vec<Outgoing> {
        let Some(robot) = state.robot.as_ref() else {
            return Vec::new();
        };
        let effect = self
            .base
            .in_flight(Some(line))
            .and_then(|(_, entry)| entry.and_then(|e| e.effect));
        // A move by joint angles leaves the tool's pose to be read back, with the angles.
        let lost = effect == Some(Fx::Buffer) && !robot.position_trusted;
        if (effect == Some(Fx::Joint) || lost) && robot.homed == HomeState::Homed && !robot.stopped
        {
            let mut queries = vec![self.def.position_query.clone()];
            queries.extend(self.def.angles_query.clone());
            return queries
                .iter()
                .flat_map(|q| self.prepare(q, Some(robot), safety, &DeviceOptions::default()))
                .filter(|out| out.class == CommandClass::Query)
                .collect();
        }
        let homing = effect == Some(Fx::Home);
        let known = robot.position.is_some() && robot.position_trusted;
        if !homing || robot.homed != HomeState::Homed || known {
            return Vec::new();
        }
        // Only the position is asked. The coordinate mode stays the program's own business:
        // switching a running program to absolute behind its back would be the bigger
        // surprise. The query goes through the gates of every other line (the stop latch
        // among them).
        self.prepare(
            &self.def.position_query,
            Some(robot),
            safety,
            &DeviceOptions::default(),
        )
        .into_iter()
        .filter(|out| out.class == CommandClass::Query)
        .collect()
    }

    fn on_uncertain(&self, state: &mut DeviceState) {
        // What happened is unknown; whether the robot is in its software stop is not
        // something a lost reply can tell, so the latch stays as it is.
        if let Some(robot) = state.robot.as_mut() {
            halt(robot);
        }
    }

    fn stop_lines(&self) -> Vec<Outgoing> {
        self.base.stop_lines(&self.def.stop)
    }

    fn reference(&self) -> Vec<ReferenceItem> {
        self.base.reference()
    }
}

/// `state` with the robot where the moves queued so far leave it, when some have not ended.
fn queued_state(state: &DeviceState) -> Option<DeviceState> {
    let robot = state.robot.as_ref()?;
    let end = robot.queued_end?;
    if !robot.position_trusted {
        return None;
    }
    let mut queued = state.clone();
    if let Some(robot) = queued.robot.as_mut() {
        let mut at = end;
        tool::rebase(&mut at, None, robot.tool);
        robot.position = Some(at);
    }
    Some(queued)
}

/// Two positions are the same place (mm and degrees, within the firmware's rounding).
fn same_place(a: &Position, b: &Position) -> bool {
    let near = |p: f64, q: f64| (p - q).abs() < 0.05;
    let near_opt = |p: Option<f64>, q: Option<f64>| match (p, q) {
        (Some(p), Some(q)) => near(p, q),
        (None, None) => true,
        _ => false,
    };
    near(a.x, b.x)
        && near(a.y, b.y)
        && near(a.z, b.z)
        && near_opt(a.w, b.w)
        && near_opt(a.u, b.u)
        && near_opt(a.v, b.v)
}

impl Robot {
    /// Remember where `outs` leave the robot once they have run, starting from `from`, for
    /// the lines queued after them. Only motion moves it; a line whose end is not known
    /// (homing, a stop) leaves nothing to start from.
    fn note_queued_end(&self, from: &DeviceState, outs: &[Outgoing], state: &mut DeviceState) {
        if !outs.iter().any(|out| out.class == CommandClass::Motion) {
            return;
        }
        let mut after = from.clone();
        for out in outs {
            self.on_sent(&mut after, &out.line);
            self.on_complete(&mut after, &out.line, true);
        }
        let end = after
            .robot
            .as_ref()
            .filter(|r| r.position_trusted)
            .and_then(|r| {
                let mut at = r.position?;
                tool::rebase(&mut at, r.tool, None);
                Some(at)
            });
        if let Some(robot) = state.robot.as_mut() {
            robot.queued_end = end;
        }
    }

    /// Track what a line on its way changes (at the flange).
    fn sent(&self, state: &mut DeviceState, line: &str) {
        let Some(robot) = state.robot.as_mut() else {
            return;
        };
        let Some((command, Some(entry))) = self.base.in_flight(Some(line)) else {
            return;
        };
        match entry.effect {
            Some(Fx::Home) => {
                robot.queued_end = None;
                robot.tracking = None;
                robot.homed = HomeState::Homing;
                robot.moving = true;
                robot.position_trusted = false;
            }
            Some(Fx::Move) if has_axis_word(&command) => robot.moving = true,
            Some(Fx::Arc | Fx::Joint | Fx::Jog | Fx::Buffer) => robot.moving = true,
            Some(Fx::Stop) => latch(robot),
            // A restarted controller is not in its software stop.
            Some(Fx::Restart) => *robot = self.fresh(),
            _ => {}
        }
    }
}

/// An angle in degrees within (−180, 180].
fn half_turn(angle: f64) -> f64 {
    let wrapped = round3((angle + 180.0).rem_euclid(360.0) - 180.0);
    if wrapped <= -180.0 {
        180.0
    } else {
        wrapped
    }
}
