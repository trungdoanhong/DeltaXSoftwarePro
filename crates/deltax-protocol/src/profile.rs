//! The profile file format (`profiles/*.toml`) and its conversion to [`ProfileInfo`].
//!
//! Everything that differs between two models of one firmware family lives in these files;
//! the schema is documented for profile authors in `profiles/README.md`.

use deltax_contract::{
    Axis, AxisRange, ConfirmCommand, ConfirmReason, ConveyorMode, DeviceKind, EndEffectorKind,
    MotionCaps, MotionParams, ProfileInfo, RobotGeometry, TcpEndpoint, ToolInfo, Workspace,
};
use serde::Deserialize;
use std::collections::BTreeMap;

#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub(crate) struct ProfileFile {
    pub id: String,
    pub name: String,
    pub kind: KindDef,
    pub family: String,
    pub description: String,
    pub docs_url: Option<String>,
    pub baud: u32,
    #[serde(default)]
    pub simulated: bool,
    #[serde(default)]
    pub axes: Vec<AxisDef>,
    #[serde(default)]
    pub end_effectors: Vec<ToolKindDef>,
    #[serde(default)]
    pub digital_inputs: u8,
    #[serde(default)]
    pub digital_outputs: u8,
    #[serde(default)]
    pub analog_inputs: u8,
    #[serde(default)]
    pub pwm_outputs: u8,
    /// Take the command and unsolicited tables of this profile after this file's own.
    pub inherit: Option<String>,
    /// Inherited commands to drop, by name (`M330`).
    #[serde(default)]
    pub exclude: Vec<String>,
    pub tcp: Option<TcpDef>,
    #[serde(default)]
    pub wire: WireDef,
    pub handshake: Option<HandshakeDef>,
    #[serde(default)]
    pub identify: Vec<IdentifyDef>,
    #[serde(default, rename = "match")]
    pub matching: MatchDef,
    #[serde(default)]
    pub timeouts: TimeoutsDef,
    pub workspace: Option<WorkspaceDef>,
    pub motion: Option<MotionCapsDef>,
    pub robot: Option<RobotDef>,
    pub conveyor: Option<ConveyorDef>,
    pub encoder: Option<EncoderDef>,
    pub slider: Option<SliderDef>,
    pub generic: Option<GenericDef>,
    #[serde(default)]
    pub commands: Vec<CommandDef>,
    #[serde(default)]
    pub unsolicited: Vec<UnsolicitedDef>,
}

#[derive(Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub(crate) enum KindDef {
    Robot,
    Conveyor,
    Encoder,
    Slider,
    Generic,
    Io,
}

impl From<KindDef> for DeviceKind {
    fn from(kind: KindDef) -> Self {
        match kind {
            KindDef::Robot => DeviceKind::Robot,
            KindDef::Conveyor => DeviceKind::Conveyor,
            KindDef::Encoder => DeviceKind::Encoder,
            KindDef::Slider => DeviceKind::Slider,
            KindDef::Generic => DeviceKind::Generic,
            KindDef::Io => DeviceKind::Io,
        }
    }
}

#[derive(Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub(crate) enum AxisDef {
    X,
    Y,
    Z,
    W,
    U,
    V,
}

impl From<AxisDef> for Axis {
    fn from(axis: AxisDef) -> Self {
        match axis {
            AxisDef::X => Axis::X,
            AxisDef::Y => Axis::Y,
            AxisDef::Z => Axis::Z,
            AxisDef::W => Axis::W,
            AxisDef::U => Axis::U,
            AxisDef::V => Axis::V,
        }
    }
}

#[derive(Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub(crate) enum ToolKindDef {
    Vacuum,
    Gripper,
    Pen,
    Laser,
    Custom,
}

impl From<ToolKindDef> for EndEffectorKind {
    fn from(kind: ToolKindDef) -> Self {
        match kind {
            ToolKindDef::Vacuum => EndEffectorKind::Vacuum,
            ToolKindDef::Gripper => EndEffectorKind::Gripper,
            ToolKindDef::Pen => EndEffectorKind::Pen,
            ToolKindDef::Laser => EndEffectorKind::Laser,
            ToolKindDef::Custom => EndEffectorKind::Custom,
        }
    }
}

#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub(crate) struct TcpDef {
    /// Empty = the user types the address.
    #[serde(default)]
    pub host: String,
    pub port: u16,
}

#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields, default)]
pub(crate) struct WireDef {
    /// Acknowledgement text, compared trimmed and case-insensitively.
    pub ack: String,
    /// A received line starting with one of these fails the command in flight.
    pub error_prefixes: Vec<String>,
    /// Longest line the device accepts, in characters.
    pub max_line_len: usize,
}

impl Default for WireDef {
    fn default() -> Self {
        Self {
            ack: "Ok".into(),
            error_prefixes: vec!["Unknown:".into(), "Error:".into()],
            max_line_len: 79,
        }
    }
}

#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub(crate) struct HandshakeDef {
    pub send: String,
    pub expect: String,
    #[serde(default = "default_handshake_ms")]
    pub timeout_ms: u64,
}

fn default_handshake_ms() -> u64 {
    800
}

#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub(crate) struct IdentifyDef {
    pub send: String,
    #[serde(default = "default_identify_ms")]
    pub timeout_ms: u64,
}

fn default_identify_ms() -> u64 {
    1000
}

/// How `match_profile` recognises this profile from a device's identity.
#[derive(Deserialize, Clone, Debug, Default)]
#[serde(deny_unknown_fields, default)]
pub(crate) struct MatchDef {
    /// Regular expressions on the model string; one must match when the list is not empty.
    pub models: Vec<String>,
    /// Lowest firmware version accepted (inclusive).
    pub firmware_min: Option<String>,
    /// First firmware version no longer accepted (exclusive).
    pub firmware_below: Option<String>,
}

#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields, default)]
pub(crate) struct TimeoutsDef {
    /// Time limit of each stop line (the trait gives `stop_lines` no settings).
    pub stop_ms: u64,
    /// Motion time limit = estimate × factor + margin, at least `motion_min_ms`.
    pub motion_margin_factor: f64,
    pub motion_margin_ms: u64,
    pub motion_min_ms: u64,
}

impl Default for TimeoutsDef {
    fn default() -> Self {
        Self {
            stop_ms: 1000,
            motion_margin_factor: 2.0,
            motion_margin_ms: 3000,
            motion_min_ms: 5000,
        }
    }
}

#[derive(Deserialize, Clone, Copy, Debug)]
#[serde(deny_unknown_fields)]
pub(crate) struct RangeDef {
    pub min: f64,
    pub max: f64,
}

#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub(crate) struct WorkspaceDef {
    pub radius: f64,
    pub z_min: f64,
    pub z_max: f64,
    pub w: Option<RangeDef>,
    pub u: Option<RangeDef>,
    pub v: Option<RangeDef>,
}

impl WorkspaceDef {
    pub fn to_workspace(&self) -> Workspace {
        let range = |r: &Option<RangeDef>| {
            r.map(|r| AxisRange {
                min: r.min,
                max: r.max,
            })
        };
        Workspace {
            radius: self.radius,
            z_min: self.z_min,
            z_max: self.z_max,
            w: range(&self.w),
            u: range(&self.u),
            v: range(&self.v),
        }
    }
}

#[derive(Deserialize, Clone, Copy, Debug, Default)]
#[serde(deny_unknown_fields, default)]
pub(crate) struct MotionDef {
    pub feed: Option<f64>,
    pub accel: Option<f64>,
    pub jerk: Option<f64>,
    pub start_speed: Option<f64>,
    pub end_speed: Option<f64>,
}

impl MotionDef {
    pub fn to_params(self) -> MotionParams {
        MotionParams {
            feed: self.feed,
            accel: self.accel,
            jerk: self.jerk,
            start_speed: self.start_speed,
            end_speed: self.end_speed,
        }
    }
}

#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub(crate) struct MotionCapsDef {
    /// Smallest move the firmware executes (mm).
    pub min_step: f64,
    #[serde(default)]
    pub max: MotionDef,
    #[serde(default)]
    pub default: MotionDef,
    #[serde(default)]
    pub cautious: MotionDef,
}

#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub(crate) struct RobotDef {
    /// Lines of the Home action, in order: the line that leaves the software stop, the
    /// homing command, then the setup of the session. The entry `{motion}` stands for the
    /// motion setup: the cautious motion values when that setting is on, otherwise
    /// `motion_query`.
    pub home: Vec<String>,
    /// Home sends its first line (the one that leaves the software stop) only while the app
    /// knows the robot is stopped. For a firmware that answers every G/M code at once while
    /// stopped (`Delta:Stop`), so a stop the app missed shows up as a refused line instead
    /// of a hang; the refusal sets the stop latch, and the next Home resumes.
    #[serde(default)]
    pub resume_only_when_stopped: bool,
    /// Query that reads the motion parameters; part of Home when cautious motion is off.
    pub motion_query: Option<String>,
    /// Everything sent on connect: text queries only, because a robot in its software stop
    /// answers nothing else.
    #[serde(default)]
    pub connect_queries: Vec<String>,
    /// Answers to the state query (the command with the effect `state`) that mean the
    /// software stop is latched.
    #[serde(default)]
    pub stopped_states: Vec<String>,
    pub position_query: String,
    /// Lines of an immediate stop, sent out of band.
    #[serde(default)]
    pub stop: Vec<String>,
    pub motors_on: Option<String>,
    pub motors_off: Option<String>,
    /// Turning the motors off loses the XYZ reference.
    #[serde(default = "yes")]
    pub motors_off_unhomes: bool,
    /// Motion words are whole numbers on this firmware.
    #[serde(default)]
    pub integer_motion: bool,
    /// Smallest start/end speed the firmware can run with.
    #[serde(default)]
    pub start_speed_min: f64,
    /// Start and end speed must stay this far below the feed (`S`,`E` ≤ `F` − margin).
    pub edge_speed_margin: Option<f64>,
    /// Output number that stands for the selected end effector (`D4` on Delta X 3).
    pub tool_output: Option<u8>,
    /// Tool the firmware uses until another one is selected.
    pub default_tool: Option<ToolKindDef>,
    #[serde(default)]
    pub tools: Vec<ToolDef>,
    pub io: Option<IoDef>,
    pub geometry: Option<GeometryDef>,
    /// The firmware's own jog, which moves while a heartbeat keeps coming (Elbot). Without
    /// it, hold-to-jog moves in short segments.
    pub jog: Option<JogDef>,
    /// The question that answers with an arm's joint angles (Elbot `Angle`): asked with the
    /// position after a jog and after a move by joint angles.
    pub angles_query: Option<String>,
    /// A six-joint arm's Denavit–Hartenberg table and joint limits (Elbot): the app checks
    /// that the arm reaches a target and works out the joint angles of where the tool is.
    pub arm: Option<ArmDef>,
    /// A six-joint arm's joint buffer (Elbot `EBUF`): a move whose tool's tip must keep to
    /// its path is planned by the app and played from joint samples.
    pub buffer: Option<BufferDef>,
}

#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub(crate) struct BufferDef {
    /// Samples a second.
    pub hz: f64,
    /// How fast each joint may turn (degrees/s) and change its speed (degrees/s²).
    pub velocity: [f64; 6],
    pub acceleration: [f64; 6],
    /// The tip's acceleration along its path when the robot's own is not known (mm/s²).
    pub accel: f64,
    /// The output on a path: a beat every `beat_ms`, and the firmware turns it off (and stops
    /// the arm) when none came for `beat_timeout_ms`.
    pub beat_ms: u64,
    pub beat_timeout_ms: u64,
}

#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub(crate) struct ArmDef {
    /// Standard Denavit–Hartenberg `a`, `d` (mm) and `α` (degrees) of joints 1 to 6.
    pub a: [f64; 6],
    pub d: [f64; 6],
    pub alpha: [f64; 6],
    /// The chain's angle is `direction × joint angle + offset` (degrees).
    pub offset: [f64; 6],
    pub direction: [f64; 6],
    /// The robot's frame is the chain's turned this far about Z (degrees).
    pub base_turn: f64,
    /// The tool frame is the last link's frame times this rotation (rows).
    pub tool: [[f64; 3]; 3],
    /// Joint limits (degrees).
    pub min: [f64; 6],
    pub max: [f64; 6],
    /// The joint angles of the pose to work from (degrees): the Control panel's "Ready pose"
    /// sends them with the move by joint angles. Optional.
    #[serde(default)]
    pub ready: Option<[f64; 6]>,
}

#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub(crate) struct JogDef {
    /// The line that starts a jog: `{word}` is the axis's word, `{speed}` its signed speed.
    pub start: String,
    /// The line that starts turning one joint of an arm: `{index}` is the joint counted from
    /// 0, `{speed}` its signed speed in degrees/s. None: the joints are not jogged.
    pub joint_start: Option<String>,
    /// Axis (`x` … `v`) → the word the start line moves it with.
    pub words: BTreeMap<String, String>,
    /// The line that keeps the jog going.
    pub heartbeat: String,
    /// How often it is sent (ms).
    pub every_ms: u64,
    /// The line that stops the jog.
    pub stop: String,
    /// The firmware's fastest jog along X, Y, Z (mm/s) and about W, U, V (degrees/s).
    pub max_feed: f64,
    pub max_turn: f64,
    /// Words added to the start line for an arm's tool, so a turn turns about its tip:
    /// `{x}` `{y}` `{z}` are the tip in the flange's frame (mm). None: turns are about the
    /// flange.
    #[serde(default)]
    pub tool: Option<String>,
}

fn yes() -> bool {
    true
}

#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub(crate) struct ToolDef {
    pub kind: ToolKindDef,
    /// Line that selects this tool (`M360 E1`).
    pub select: Option<String>,
    /// Line that turns it on without a level.
    pub on: Option<String>,
    /// Line that turns it on at a level; `{value}` is replaced.
    pub on_value: Option<String>,
    pub off: Option<String>,
    pub value_min: Option<f64>,
    pub value_max: Option<f64>,
    /// Level used when the action gives none and `on` is not set.
    pub value_default: Option<f64>,
    /// Refuse "on" without a level (a laser must never default to full power).
    #[serde(default)]
    pub value_required: bool,
}

#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub(crate) struct IoDef {
    /// `{index}` is replaced in every template; `{value}` in `pwm_set`.
    pub digital_on: Option<String>,
    pub digital_off: Option<String>,
    pub pwm_set: Option<String>,
    pub pwm_set16: Option<String>,
    pub pwm_off: Option<String>,
    #[serde(default)]
    pub flange_inputs: u8,
    #[serde(default)]
    pub flange_outputs: u8,
    pub pwm_max: Option<f64>,
    /// Command that reads inputs; the pins are appended as ` I0 I1 …` / ` A0 A1 …`.
    pub read_inputs: Option<String>,
}

#[derive(Deserialize, Clone, Copy, Debug)]
#[serde(deny_unknown_fields)]
pub(crate) struct GeometryDef {
    pub f: f64,
    pub e: f64,
    pub rf: f64,
    pub re: f64,
    #[serde(default)]
    pub z_offset: f64,
    /// Joint limits in degrees, used by the reach check.
    pub theta_min: Option<f64>,
    pub theta_max: Option<f64>,
}

#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub(crate) struct ConveyorDef {
    /// Mode name (`output`, `position`, `velocity`, `input`, `manual`) → firmware number.
    pub modes: BTreeMap<String, u8>,
    /// Largest speed accepted by the typed actions (mm/s); none = the firmware's own limit.
    pub speed_max: Option<f64>,
    /// After a stop the firmware needs a mode change before the next position move.
    #[serde(default)]
    pub recycle_mode_after_stop: bool,
    /// Lines that stop the belt whatever its mode.
    #[serde(default)]
    pub stop: Vec<String>,
    #[serde(default)]
    pub connect_queries: Vec<String>,
}

#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub(crate) struct EncoderDef {
    /// Regular expression of a position report; group 1 is the value.
    pub report: String,
    pub period_min_ms: u32,
    pub period_max_ms: u32,
    #[serde(default)]
    pub connect_queries: Vec<String>,
}

#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub(crate) struct SliderDef {
    pub position_min: f64,
    pub position_max: f64,
    pub speed_max: Option<f64>,
    pub accel_max: Option<f64>,
    /// Lines that stop the slider (none documented).
    #[serde(default)]
    pub stop: Vec<String>,
}

/// A device without a command table: every line completes the same way.
#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub(crate) struct GenericDef {
    /// `reply`: the first received line ends the command. `ack`: the acknowledgement text
    /// ends it. `immediate`: nothing is awaited.
    pub completion: CompletionDef,
}

#[derive(Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub(crate) enum ClassDef {
    Query,
    Change,
    Motion,
}

#[derive(Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub(crate) enum CompletionDef {
    Ack,
    Reply,
    Immediate,
    /// A reply, unless the firmware does not know the command (see `Completion::Optional`).
    Optional,
}

/// `"command"`, `"motion"`, `"long"`, `"dwell"`, or a fixed number of milliseconds.
#[derive(Deserialize, Clone, Debug, PartialEq)]
#[serde(untagged)]
pub(crate) enum TimeoutDef {
    Kind(String),
    Ms(u64),
}

impl Default for TimeoutDef {
    fn default() -> Self {
        TimeoutDef::Kind("command".into())
    }
}

#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub(crate) struct CommandDef {
    /// Command name as documented (`G01`, `M317`, `Position`, `FEEDBACK:`).
    pub name: String,
    #[serde(default)]
    pub aliases: Vec<String>,
    /// Regular expression on the words after the name; picks one form of the command.
    pub rest: Option<String>,
    /// Name shown in the reference when it differs from `name`.
    pub title: Option<String>,
    pub signature: Option<String>,
    /// One line for the reference. Entries without a summary are not listed.
    pub summary: Option<String>,
    pub example: Option<String>,
    pub class: ClassDef,
    pub completion: CompletionDef,
    #[serde(default)]
    pub timeout: TimeoutDef,
    /// Regular expression of a data line that answers the command. `{n}` stands for the
    /// number of the command's first word.
    pub reply: Option<String>,
    /// Regular expression of the last line of a multi-line answer.
    pub reply_end: Option<String>,
    /// What the command does to the tracked state; the names are defined by the family.
    pub effect: Option<String>,
    /// Word letter → motion parameter it sets (`feed`, `accel`, `jerk`, `start`, `end`,
    /// `start_end`).
    #[serde(default)]
    pub params: BTreeMap<String, String>,
    /// Only the operator may send it: it rewrites what the device stores or how it is
    /// reached. AI clients and programs are refused.
    #[serde(default)]
    pub operator_only: bool,
    /// The firmware takes it also while its software stop is latched (Elbot `M463`, `M208`):
    /// it passes the stop latch even though it is a G/M code, and a question of that kind may
    /// go out on connect.
    #[serde(default)]
    pub while_stopped: bool,
    /// The operator confirms it before the console sends it; the reason is shown.
    pub confirm: Option<ConfirmReason>,
}

#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub(crate) struct UnsolicitedDef {
    /// Regular expression of the whole (trimmed) line.
    pub pattern: String,
    /// `report` (default): not tied to a command. `reject`: fails an acknowledged command in
    /// flight. `data`: extra data of the command in flight.
    #[serde(default)]
    pub role: RoleDef,
    /// What the line does to the tracked state; the names are defined by the family.
    pub effect: Option<String>,
}

#[derive(Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub(crate) enum RoleDef {
    #[default]
    Report,
    Reject,
    Data,
}

impl ProfileFile {
    pub fn parse(text: &str) -> Result<Self, String> {
        toml::from_str(text).map_err(|e| e.to_string())
    }

    pub fn device_kind(&self) -> DeviceKind {
        self.kind.into()
    }

    /// Conveyor modes in firmware-number order.
    pub fn conveyor_modes(&self) -> Result<Vec<(ConveyorMode, u8)>, String> {
        let Some(conveyor) = &self.conveyor else {
            return Ok(Vec::new());
        };
        let mut modes = Vec::new();
        for (name, number) in &conveyor.modes {
            let mode = match name.as_str() {
                "output" => ConveyorMode::Output,
                "position" => ConveyorMode::Position,
                "velocity" => ConveyorMode::Velocity,
                "input" => ConveyorMode::Input,
                "manual" => ConveyorMode::Manual,
                other => return Err(format!("unknown conveyor mode `{other}`")),
            };
            modes.push((mode, *number));
        }
        modes.sort_by_key(|(_, number)| *number);
        Ok(modes)
    }

    pub fn info(&self) -> Result<ProfileInfo, String> {
        let motion = self.motion.as_ref().map(|m| MotionCaps {
            max: m.max.to_params(),
            default: m.default.to_params(),
            cautious: m.cautious.to_params(),
            min_step: m.min_step,
        });
        let end_effectors: Vec<EndEffectorKind> =
            self.end_effectors.iter().map(|k| (*k).into()).collect();
        // How each end effector is switched, for the UI and for example programs. One that
        // the profile lists without a `[[robot.tools]]` table has nothing to switch.
        let tools = end_effectors
            .iter()
            .map(|kind| {
                let def = self.robot.as_ref().and_then(|robot| {
                    robot
                        .tools
                        .iter()
                        .find(|tool| EndEffectorKind::from(tool.kind) == *kind)
                });
                ToolInfo {
                    kind: *kind,
                    on: def.and_then(|tool| tool.on.clone()),
                    on_value: def.and_then(|tool| tool.on_value.clone()),
                    off: def.and_then(|tool| tool.off.clone()),
                    level: def.and_then(|tool| match (tool.value_min, tool.value_max) {
                        (Some(min), Some(max)) => Some(AxisRange { min, max }),
                        _ => None,
                    }),
                }
            })
            .collect();
        Ok(ProfileInfo {
            id: self.id.clone(),
            name: self.name.clone(),
            kind: self.device_kind(),
            family: self.family.clone(),
            description: self.description.clone(),
            docs_url: self.docs_url.clone(),
            baud: self.baud,
            tcp: self.tcp.as_ref().map(|t| TcpEndpoint {
                host: t.host.clone(),
                port: t.port,
            }),
            axes: self.axes.iter().map(|a| (*a).into()).collect(),
            workspace: self.workspace.as_ref().map(WorkspaceDef::to_workspace),
            motion,
            end_effectors,
            tools,
            digital_inputs: self.digital_inputs,
            digital_outputs: self.digital_outputs,
            analog_inputs: self.analog_inputs,
            pwm_outputs: self.pwm_outputs,
            conveyor_modes: self
                .conveyor_modes()?
                .into_iter()
                .map(|(mode, _)| mode)
                .collect(),
            simulated: self.simulated,
            travel: self.slider.as_ref().map(|s| AxisRange {
                min: s.position_min,
                max: s.position_max,
            }),
            geometry: self
                .robot
                .as_ref()
                .and_then(|r| r.geometry.as_ref())
                .map(|g| RobotGeometry {
                    f: g.f,
                    e: g.e,
                    rf: g.rf,
                    re: g.re,
                    z_offset: g.z_offset,
                    theta_min: g.theta_min,
                    theta_max: g.theta_max,
                }),
            confirm: self
                .commands
                .iter()
                .filter_map(|c| {
                    let reason = c.confirm?;
                    let words = std::iter::once(&c.name)
                        .chain(&c.aliases)
                        .cloned()
                        .collect();
                    Some(ConfirmCommand { words, reason })
                })
                .collect(),
            ready_pose: self
                .robot
                .as_ref()
                .and_then(|r| r.arm.as_ref())
                .and_then(|a| a.ready)
                .map(|q| q.to_vec())
                .unwrap_or_default(),
            joints: self
                .robot
                .as_ref()
                .and_then(|r| r.arm.as_ref())
                .map(|a| {
                    a.min
                        .iter()
                        .zip(&a.max)
                        .map(|(&min, &max)| AxisRange { min, max })
                        .collect()
                })
                .unwrap_or_default(),
        })
    }
}

/// Compare dotted firmware versions numerically (`1.08` < `2.0.0`, `V1.02` = `1.2`).
/// `None` when the text holds no number.
pub(crate) fn version_parts(text: &str) -> Option<Vec<u64>> {
    let text = text.trim().trim_start_matches(['v', 'V']);
    let mut parts = Vec::new();
    for part in text.split('.') {
        let digits: String = part.chars().take_while(|c| c.is_ascii_digit()).collect();
        if digits.is_empty() {
            break;
        }
        parts.push(digits.parse::<u64>().ok()?);
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts)
    }
}

pub(crate) fn version_cmp(a: &[u64], b: &[u64]) -> std::cmp::Ordering {
    let len = a.len().max(b.len());
    for i in 0..len {
        let x = a.get(i).copied().unwrap_or(0);
        let y = b.get(i).copied().unwrap_or(0);
        match x.cmp(&y) {
            std::cmp::Ordering::Equal => continue,
            other => return other,
        }
    }
    std::cmp::Ordering::Equal
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cmp::Ordering;

    #[test]
    fn versions_compare_numerically() {
        let cases = [
            ("1.08", "2.0.0", Ordering::Less),
            ("2.1.1", "2.0.0", Ordering::Greater),
            ("2.0", "2.0.0", Ordering::Equal),
            ("V1.02", "1.2", Ordering::Equal),
            ("1.1.3", "2", Ordering::Less),
            ("10.0", "9.9", Ordering::Greater),
        ];
        for (a, b, expected) in cases {
            let a = version_parts(a).unwrap();
            let b = version_parts(b).unwrap();
            assert_eq!(version_cmp(&a, &b), expected);
        }
        assert!(version_parts("unknown").is_none());
        assert_eq!(version_parts("1.08-beta"), Some(vec![1, 8]));
    }

    #[test]
    fn unknown_keys_are_rejected() {
        let text = r#"
            id = "x"
            name = "X"
            kind = "generic"
            family = "generic"
            description = "d"
            baud = 115200
            typo = 1
        "#;
        assert!(ProfileFile::parse(text).unwrap_err().contains("typo"));
    }
}
