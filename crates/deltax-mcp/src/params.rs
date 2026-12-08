//! Tool parameter types. The doc comment of every field becomes the JSON-schema description
//! the AI reads, so each one is short and concrete. Parameter names are snake_case; unknown
//! parameters are refused so that a misspelt option is an error and not a silent default.

use deltax_core::{
    Axis, ConveyorMode, EndEffectorKind, Error, LinkConfig, MotionParams, PositionTarget,
    ReferenceCategory, Result, DEFAULT_BAUD,
};
use schemars::JsonSchema;
use serde::Deserialize;

// ───────────────────────────── shared pieces ─────────────────────────────

#[derive(Debug, Clone, Copy, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub(crate) enum AxisArg {
    #[serde(alias = "X")]
    X,
    #[serde(alias = "Y")]
    Y,
    #[serde(alias = "Z")]
    Z,
    #[serde(alias = "W")]
    W,
    #[serde(alias = "U")]
    U,
    #[serde(alias = "V")]
    V,
}

impl From<AxisArg> for Axis {
    fn from(axis: AxisArg) -> Self {
        match axis {
            AxisArg::X => Axis::X,
            AxisArg::Y => Axis::Y,
            AxisArg::Z => Axis::Z,
            AxisArg::W => Axis::W,
            AxisArg::U => Axis::U,
            AxisArg::V => Axis::V,
        }
    }
}

impl AxisArg {
    pub(crate) fn letter(self) -> char {
        match self {
            AxisArg::X => 'X',
            AxisArg::Y => 'Y',
            AxisArg::Z => 'Z',
            AxisArg::W => 'W',
            AxisArg::U => 'U',
            AxisArg::V => 'V',
        }
    }
}

#[derive(Debug, Clone, Copy, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub(crate) enum EndEffectorArg {
    None,
    Vacuum,
    Gripper,
    Pen,
    Laser,
    Custom,
}

impl From<EndEffectorArg> for EndEffectorKind {
    fn from(kind: EndEffectorArg) -> Self {
        match kind {
            EndEffectorArg::None => EndEffectorKind::None,
            EndEffectorArg::Vacuum => EndEffectorKind::Vacuum,
            EndEffectorArg::Gripper => EndEffectorKind::Gripper,
            EndEffectorArg::Pen => EndEffectorKind::Pen,
            EndEffectorArg::Laser => EndEffectorKind::Laser,
            EndEffectorArg::Custom => EndEffectorKind::Custom,
        }
    }
}

#[derive(Debug, Clone, Copy, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub(crate) enum ConveyorModeArg {
    /// The board's outputs are driven directly.
    Output,
    /// Move to positions (conveyor_move_to).
    Position,
    /// Run at a speed (conveyor_run).
    Velocity,
    /// The conveyor's own inputs control it.
    Input,
    /// A knob on the device controls it (Desktop and Short conveyors).
    Manual,
}

impl From<ConveyorModeArg> for ConveyorMode {
    fn from(mode: ConveyorModeArg) -> Self {
        match mode {
            ConveyorModeArg::Output => ConveyorMode::Output,
            ConveyorModeArg::Position => ConveyorMode::Position,
            ConveyorModeArg::Velocity => ConveyorMode::Velocity,
            ConveyorModeArg::Input => ConveyorMode::Input,
            ConveyorModeArg::Manual => ConveyorMode::Manual,
        }
    }
}

#[derive(Debug, Clone, Copy, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) enum ReferenceCategoryArg {
    /// Language keywords (IF, FOR, WHILE…).
    Keyword,
    /// Built-in commands of the language.
    Primitive,
    /// Functions usable in expressions.
    Function,
    /// Firmware commands of a device profile (G-codes, M-codes, text commands).
    DeviceCommand,
}

impl From<ReferenceCategoryArg> for ReferenceCategory {
    fn from(category: ReferenceCategoryArg) -> Self {
        match category {
            ReferenceCategoryArg::Keyword => ReferenceCategory::Keyword,
            ReferenceCategoryArg::Primitive => ReferenceCategory::Primitive,
            ReferenceCategoryArg::Function => ReferenceCategory::Function,
            ReferenceCategoryArg::DeviceCommand => ReferenceCategory::DeviceCommand,
        }
    }
}

/// Where a device is reached, from the flat link parameters of a tool.
///
/// Exactly one of: `simulated` (the built-in simulator), `port` (USB serial) or
/// `host` + `tcp_port` (network). `simulated_model` is the profile the simulator plays.
pub(crate) fn link_from(
    port: Option<String>,
    baud: Option<u32>,
    host: Option<String>,
    tcp_port: Option<u16>,
    simulated_model: Option<String>,
) -> Result<Option<LinkConfig>> {
    let port = port.map(|p| p.trim().to_string()).filter(|p| !p.is_empty());
    let host = host.map(|h| h.trim().to_string()).filter(|h| !h.is_empty());
    let given = [port.is_some(), host.is_some(), simulated_model.is_some()]
        .iter()
        .filter(|given| **given)
        .count();
    if given > 1 {
        return Err(Error::invalid(
            "give only one of: port (serial), host + tcp_port (network), simulated",
        ));
    }
    if let Some(model) = simulated_model {
        return Ok(Some(LinkConfig::Simulated { model }));
    }
    if let Some(port) = port {
        if tcp_port.is_some() {
            return Err(Error::invalid("tcp_port goes with host, not with port"));
        }
        let baud = baud.unwrap_or(DEFAULT_BAUD);
        if baud == 0 {
            return Err(Error::invalid("baud must be greater than 0"));
        }
        return Ok(Some(LinkConfig::Serial { port, baud }));
    }
    if let Some(host) = host {
        if baud.is_some() {
            return Err(Error::invalid("baud goes with port, not with host"));
        }
        let port = tcp_port
            .filter(|p| *p != 0)
            .ok_or_else(|| Error::invalid("tcp_port is required with host"))?;
        return Ok(Some(LinkConfig::Tcp { host, port }));
    }
    if baud.is_some() || tcp_port.is_some() {
        return Err(Error::invalid(
            "baud needs port, and tcp_port needs host: say which link you mean",
        ));
    }
    Ok(None)
}

// ───────────────────────────── devices ─────────────────────────────

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct DeviceArgs {
    /// Device id from get_status, e.g. "robot0".
    pub device: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct AddDeviceArgs {
    /// Profile id from list_profiles, e.g. "delta-x-3". It decides the kind of device.
    pub profile: String,
    /// Name shown in the app. Default: the profile's name.
    pub name: Option<String>,
    /// Serial port name from list_ports, e.g. "COM5" or "/dev/cu.usbserial-10".
    pub port: Option<String>,
    /// Serial speed. Default 115200 (every Delta X device).
    pub baud: Option<u32>,
    /// Network address of the device, with tcp_port.
    pub host: Option<String>,
    /// TCP port of the device (Delta X robots use 8844).
    pub tcp_port: Option<u16>,
    /// true = use the built-in simulator instead of a real link.
    pub simulated: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct UpdateDeviceArgs {
    /// Device id, e.g. "robot0".
    pub device: String,
    /// New name shown in the app.
    pub name: Option<String>,
    /// Connect this device automatically when the project opens.
    pub auto_connect: Option<bool>,
    /// New profile id (only while disconnected).
    pub profile: Option<String>,
    /// New serial port (only while disconnected).
    pub port: Option<String>,
    /// Serial speed for the new port. Default 115200.
    pub baud: Option<u32>,
    /// New network address, with tcp_port (only while disconnected).
    pub host: Option<String>,
    /// TCP port for the new network address.
    pub tcp_port: Option<u16>,
    /// true = switch to the built-in simulator (only while disconnected).
    pub simulated: Option<bool>,
    /// Z (mm) the robot retracts to before long travels started by the app.
    pub safe_z: Option<f64>,
    /// Tool mounted on the robot.
    pub end_effector: Option<EndEffectorArg>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct QuickConnectArgs {
    /// Serial port name from list_ports.
    pub port: Option<String>,
    /// Serial speed. Default 115200.
    pub baud: Option<u32>,
    /// Network address of the device, with tcp_port.
    pub host: Option<String>,
    /// TCP port of the device (Delta X robots use 8844).
    pub tcp_port: Option<u16>,
    /// Profile id to use without asking the device what it is (needed for a Slider X, which
    /// cannot be recognised).
    pub profile: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct StartDemoArgs {
    /// Profile id to simulate (see list_profiles, "simulated": true). Default "delta-x-3".
    pub model: Option<String>,
}

// ───────────────────────────── commands & actions ─────────────────────────────

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct SendCommandArgs {
    /// Device id, e.g. "robot0".
    pub device: String,
    /// One line exactly as the firmware expects it, e.g. "G01 X10 Y0 Z-300" or "Position".
    pub command: String,
    /// Wait at most this long for the device (ms). Default: the app's limit for this kind of
    /// command.
    pub timeout_ms: Option<u64>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct JogArgs {
    /// Robot id, e.g. "robot0".
    pub device: String,
    /// Axis to move along.
    pub axis: AxisArg,
    /// Signed step in mm (degrees for a rotary axis).
    pub distance: f64,
    /// Speed for this step (mm/s). Default: the robot's current feed.
    pub feed: Option<f64>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct MoveToArgs {
    /// Robot id, e.g. "robot0".
    pub device: String,
    /// Target X (mm). Axes left out keep their value.
    pub x: Option<f64>,
    /// Target Y (mm).
    pub y: Option<f64>,
    /// Target Z (mm). On a delta robot Z is negative below the home position.
    pub z: Option<f64>,
    /// Target of the 4th axis, when the model has one.
    pub w: Option<f64>,
    /// Target of the 5th axis, when the model has one.
    pub u: Option<f64>,
    /// Target of the 6th axis, when the model has one.
    pub v: Option<f64>,
    /// true = the values are offsets from the current position. Default false (absolute).
    pub relative: Option<bool>,
    /// Speed for this move (mm/s).
    pub feed: Option<f64>,
    /// Acceleration for this move (mm/s²).
    pub accel: Option<f64>,
    /// Jerk for this move (mm/s³).
    pub jerk: Option<f64>,
    /// Start speed for this move (mm/s).
    pub start_speed: Option<f64>,
    /// End speed for this move (mm/s).
    pub end_speed: Option<f64>,
}

impl MoveToArgs {
    pub(crate) fn target(&self) -> Result<PositionTarget> {
        let target = PositionTarget {
            x: self.x,
            y: self.y,
            z: self.z,
            w: self.w,
            u: self.u,
            v: self.v,
        };
        if target == PositionTarget::default() {
            return Err(Error::invalid(
                "give at least one axis to move (x, y, z, w, u or v)",
            ));
        }
        Ok(target)
    }

    pub(crate) fn motion(&self) -> Option<MotionParams> {
        let motion = MotionParams {
            feed: self.feed,
            accel: self.accel,
            jerk: self.jerk,
            start_speed: self.start_speed,
            end_speed: self.end_speed,
        };
        (motion != MotionParams::default()).then_some(motion)
    }
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct SetMotionArgs {
    /// Robot id, e.g. "robot0".
    pub device: String,
    /// Speed (mm/s).
    pub feed: Option<f64>,
    /// Acceleration (mm/s²).
    pub accel: Option<f64>,
    /// Jerk (mm/s³).
    pub jerk: Option<f64>,
    /// Start speed (mm/s).
    pub start_speed: Option<f64>,
    /// End speed (mm/s).
    pub end_speed: Option<f64>,
}

impl SetMotionArgs {
    pub(crate) fn motion(&self) -> Result<MotionParams> {
        let motion = MotionParams {
            feed: self.feed,
            accel: self.accel,
            jerk: self.jerk,
            start_speed: self.start_speed,
            end_speed: self.end_speed,
        };
        if motion == MotionParams::default() {
            return Err(Error::invalid(
                "give at least one of feed, accel, jerk, start_speed, end_speed",
            ));
        }
        Ok(motion)
    }
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct SetEndEffectorArgs {
    /// Robot id, e.g. "robot0".
    pub device: String,
    /// true = tool on (vacuum sucks, gripper closes, laser fires), false = off.
    pub on: bool,
    /// Level for tools that have one (gripper opening, laser power).
    pub value: Option<f64>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct SelectEndEffectorArgs {
    /// Robot id, e.g. "robot0".
    pub device: String,
    /// Tool mounted on the robot.
    pub kind: EndEffectorArg,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct SetOutputArgs {
    /// Device id, e.g. "robot0".
    pub device: String,
    /// Output number as the device counts them (see get_device, "outputs").
    pub index: u8,
    /// 0 or 1 for a digital output; the level for an analog (PWM) output.
    pub value: f64,
    /// true = analog (PWM) output. Default false (digital).
    pub analog: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct SetMotorsArgs {
    /// Robot id, e.g. "robot0".
    pub device: String,
    /// false releases the motors (the arms can be moved by hand; the robot must be homed
    /// again afterwards).
    pub enabled: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct ConveyorSetModeArgs {
    /// Conveyor id, e.g. "conveyor0".
    pub device: String,
    /// Control mode (the profile lists the modes the model supports).
    pub mode: ConveyorModeArg,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct ConveyorRunArgs {
    /// Conveyor id, e.g. "conveyor0".
    pub device: String,
    /// Belt speed in mm/s, signed. 0 stops the belt.
    pub speed: f64,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct ConveyorMoveToArgs {
    /// Conveyor id, e.g. "conveyor0".
    pub device: String,
    /// Absolute target position (mm).
    pub position: f64,
    /// Speed for the move (mm/s).
    pub speed: Option<f64>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct EncoderAutoReportArgs {
    /// Encoder id, e.g. "encoder0".
    pub device: String,
    /// Report the position every this many milliseconds; 0 turns the reports off.
    pub interval_ms: u32,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct SliderMoveToArgs {
    /// Slider id, e.g. "slider0".
    pub device: String,
    /// Absolute target position (mm).
    pub position: f64,
    /// Speed for the move (mm/s).
    pub speed: Option<f64>,
    /// Acceleration for the move (mm/s²).
    pub accel: Option<f64>,
}

// ───────────────────────────── log & commands ─────────────────────────────

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct ReadLogArgs {
    /// Only lines of this device.
    pub device: Option<String>,
    /// Cursor: return the lines after this seq, oldest first. Pass the "nextAfterSeq" of the
    /// previous call to read only what is new. Without it the newest lines are returned.
    pub after_seq: Option<u64>,
    /// Only lines before this seq (to page backwards through older lines).
    pub before_seq: Option<u64>,
    /// Most lines to return. Default 200, at most 2000.
    pub limit: Option<u32>,
    /// Only lines whose text contains this (case-insensitive).
    pub contains: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct GetCommandArgs {
    /// Command id, as returned by send_command or shown in read_log ("command").
    pub id: u64,
}

// ───────────────────────────── GScript & programs ─────────────────────────────

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct ValidateArgs {
    /// GScript text to check.
    pub source: Option<String>,
    /// Or: id of a saved program to check.
    pub program: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct ReferenceArgs {
    /// Also list the firmware commands of this profile (e.g. "delta-x-3").
    pub profile: Option<String>,
    /// Or: also list the firmware commands of this device's profile (e.g. "robot0").
    pub device: Option<String>,
    /// Only entries of this category.
    pub category: Option<ReferenceCategoryArg>,
    /// Only entries whose name, signature or summary contains this (case-insensitive).
    pub query: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct ProgramArgs {
    /// Program id from list_programs, e.g. "pick-place".
    pub program: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct CreateProgramArgs {
    /// Name as the user will see it, in any language. The id is derived from it.
    pub name: String,
    /// GScript text. Default: an empty program.
    pub source: Option<String>,
    /// Device that lines without a device prefix go to, e.g. "robot0", until a SELECT or a
    /// line with a device prefix changes it.
    pub device: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct SaveProgramArgs {
    /// Program id, e.g. "pick-place".
    pub program: String,
    /// The complete new GScript text (it replaces the saved text).
    pub source: String,
    /// The revision you read with get_program. When given, the save is refused (conflict) if
    /// someone changed the program since, so that the user's edits are not overwritten.
    pub expected_revision: Option<u64>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct RenameProgramArgs {
    /// Program id, e.g. "pick-place".
    pub program: String,
    /// New name. The id changes with it.
    pub name: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct SetProgramDeviceArgs {
    /// Program id, e.g. "pick-place".
    pub program: String,
    /// Device that lines without a device prefix go to, until a SELECT or a line with a
    /// device prefix changes it. Leave out to clear it.
    pub device: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct RunProgramArgs {
    /// Program id, e.g. "pick-place".
    pub program: String,
    /// Device for lines without a device prefix, until a SELECT or a line with a device
    /// prefix changes it. Default: the program's device, else the project's first robot.
    pub device: Option<String>,
    /// Start at this line (1-based) instead of the top.
    pub from_line: Option<u32>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct WaitProgramArgs {
    /// Program id, e.g. "pick-place".
    pub program: String,
    /// Give up waiting after this long (ms). Default 30000, at most 600000. The program
    /// keeps running when the wait times out: call again to keep waiting.
    pub timeout_ms: Option<u64>,
    /// How many of the last output lines to return. Default 50, at most 500.
    pub output_lines: Option<u32>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct RunAndWaitArgs {
    /// Program id, e.g. "pick-place".
    pub program: String,
    /// Device for lines without a device prefix, until a SELECT or a line with a device
    /// prefix changes it. Default: the program's device, else the project's first robot.
    pub device: Option<String>,
    /// Start at this line (1-based) instead of the top.
    pub from_line: Option<u32>,
    /// Give up waiting after this long (ms). Default 30000, at most 600000. The program
    /// keeps running when the wait times out: use wait_for_program or stop_program.
    pub timeout_ms: Option<u64>,
    /// How many of the last output lines to return. Default 50, at most 500.
    pub output_lines: Option<u32>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct DryRunArgs {
    /// GScript text to try, not saved.
    pub source: Option<String>,
    /// Or: id of a saved program to try, e.g. "pick-place".
    pub program: Option<String>,
    /// Device for lines without a device prefix, as for a real run. Default: the program's
    /// device, else the project's first robot.
    pub device: Option<String>,
    /// Stop the run after this much simulated time (seconds). Default 300, at most 3600.
    pub max_seconds: Option<f64>,
    /// Leave out to start each robot as the real one is: homed and where it stands if the real
    /// one is homed, else not homed. true: every robot starts homed, at home. false: none is
    /// homed.
    pub homed: Option<bool>,
    /// Also return each robot's path: up to 300 points (time in ms, x, y, z, tool on).
    pub path: Option<bool>,
}

// ───────────────────────────── variables ─────────────────────────────

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct ListVariablesArgs {
    /// Only variables whose name starts with this, e.g. "robot0." or "Pick".
    pub prefix: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct VariableArgs {
    /// Variable name without the # sigil, e.g. "Count" or "pick.offset".
    pub name: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct SetVariableArgs {
    /// Variable name without the # sigil, e.g. "Count" or "pick.offset".
    pub name: String,
    /// The value: a number, a string, true/false, null, a list or an object. For the typed
    /// forms pass {"type": "point2", "value": {"x": 1, "y": 2}}, "point3" ({x, y, z}) or
    /// "matrix" (rows of numbers).
    pub value: serde_json::Value,
    /// true = saved with the project (default); false = kept only until the app closes.
    pub persistent: Option<bool>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn link_parameters_pick_exactly_one_link() {
        assert_eq!(link_from(None, None, None, None, None).unwrap(), None);
        assert_eq!(
            link_from(Some(" COM5 ".into()), None, None, None, None).unwrap(),
            Some(LinkConfig::Serial {
                port: "COM5".into(),
                baud: DEFAULT_BAUD
            })
        );
        assert_eq!(
            link_from(None, None, Some("192.168.1.100".into()), Some(8844), None).unwrap(),
            Some(LinkConfig::Tcp {
                host: "192.168.1.100".into(),
                port: 8844
            })
        );
        assert_eq!(
            link_from(None, None, None, None, Some("delta-x-3".into())).unwrap(),
            Some(LinkConfig::Simulated {
                model: "delta-x-3".into()
            })
        );
        for bad in [
            link_from(Some("COM5".into()), None, Some("h".into()), Some(1), None),
            link_from(Some("COM5".into()), Some(0), None, None, None),
            link_from(Some("COM5".into()), None, None, Some(8844), None),
            link_from(None, None, Some("h".into()), None, None),
            link_from(None, Some(9600), Some("h".into()), Some(1), None),
            link_from(None, Some(9600), None, None, None),
            link_from(
                Some("COM5".into()),
                None,
                None,
                None,
                Some("delta-x-3".into()),
            ),
        ] {
            assert_eq!(
                bad.unwrap_err().code,
                deltax_core::ErrorCode::InvalidArgument
            );
        }
    }

    #[test]
    fn unknown_parameters_are_refused() {
        let err = serde_json::from_value::<MoveToArgs>(
            serde_json::json!({"device": "robot0", "x": 1, "speed": 50}),
        )
        .unwrap_err();
        assert!(err.to_string().contains("speed"), "{err}");
        let ok: JogArgs = serde_json::from_value(
            serde_json::json!({"device": "robot0", "axis": "Z", "distance": -5}),
        )
        .unwrap();
        assert_eq!(ok.axis, AxisArg::Z);
    }

    #[test]
    fn a_move_needs_a_target() {
        let none: MoveToArgs =
            serde_json::from_value(serde_json::json!({"device": "robot0", "feed": 100})).unwrap();
        assert!(none.target().is_err());
        let some: MoveToArgs =
            serde_json::from_value(serde_json::json!({"device": "robot0", "z": -300})).unwrap();
        assert_eq!(some.target().unwrap().z, Some(-300.0));
        assert!(some.motion().is_none());
        assert_eq!(none.motion().unwrap().feed, Some(100.0));
    }
}
