//! Data shapes shared by every crate and mirrored 1:1 in `src/api/types.ts`.
//!
//! Rules: serde camelCase; tagged enums use `"type"`; timestamps are `u64` milliseconds since
//! the Unix epoch; lengths are millimetres, speeds mm/s, accelerations mm/s².

use crate::error::{Error, ErrorCode};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Project-unique device id chosen by the app: `robot0`, `conveyor0`, `encoder0`, `slider0`,
/// `device0`. It is also the device prefix in GScript (`robot0 G01 X10`).
pub type DeviceId = String;
/// Program id = file stem inside the project's `programs/` folder. One worker per program.
pub type ProgramId = String;
pub type CommandId = u64;

/// Milliseconds since the Unix epoch.
pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

// ───────────────────────────── App & settings ─────────────────────────────

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    pub name: String,
    pub version: String,
    pub os: String,
    pub arch: String,
    pub data_dir: String,
    /// Default parent folder for new projects.
    pub projects_dir: String,
    pub debug_build: bool,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    #[default]
    En,
    Vi,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum Theme {
    #[default]
    System,
    Light,
    Dark,
}

/// App-wide settings (not per project). Stored in `<data_dir>/settings.json`.
/// Every field has a default so old files keep loading.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub language: Language,
    pub theme: Theme,
    pub safety: SafetySettings,
    pub jog: JogSettings,
    pub console: ConsoleSettings,
    /// Changed only through the dedicated `mcp_*` calls, never through `set_settings`.
    pub mcp: McpSettings,
    /// Changed only through `set_line_settings`, never through `set_settings`.
    pub line: LineSettings,
    /// Changed only through the dedicated `remote_*` calls, never through `set_settings`.
    pub remote: RemoteSettings,
    pub updates: UpdateSettings,
    /// The safety checklist shown before the first connection to a real device was
    /// confirmed.
    pub safety_intro_done: bool,
    /// Changed only through `plugin_set_developer_mode`, never through `set_settings`.
    pub plugins: PluginSettings,
}

/// Plugins on this computer.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct PluginSettings {
    /// Plugins with a helper program may be installed from a file, and theirs run. Off by
    /// default: a helper program has the computer's full rights.
    pub developer_mode: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct SafetySettings {
    /// Block motion until the device is homed (safety rule 7).
    pub require_home: bool,
    /// Apply the profile's cautious motion parameters each time a robot is homed (rule 13).
    pub cautious_motion: bool,
    /// Reply time limit for non-motion commands.
    pub command_timeout_ms: u64,
    /// Upper bound for one motion command (homing, long moves).
    pub motion_timeout_ms: u64,
    /// Send the handshake to serial ports automatically to recognise devices.
    pub auto_probe_ports: bool,
    /// Cap the speed of every robot move (manual, program or AI) at `speed_limit`. Off by
    /// default: a move runs at the speed it asks for, as in Delta X Software 2. The
    /// operator opts in (Settings → Safety, or the first-connection checklist).
    pub limit_speed: bool,
    /// The cap in mm/s while `limit_speed` is on.
    pub speed_limit: f64,
}

impl Default for SafetySettings {
    fn default() -> Self {
        Self {
            require_home: true,
            cautious_motion: true,
            command_timeout_ms: 5_000,
            motion_timeout_ms: 60_000,
            auto_probe_ports: true,
            limit_speed: false,
            speed_limit: 50.0,
        }
    }
}

impl SafetySettings {
    /// The speed cap in force, if any.
    pub fn speed_cap(&self) -> Option<f64> {
        (self.limit_speed && self.speed_limit.is_finite() && self.speed_limit > 0.0)
            .then_some(self.speed_limit)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct JogSettings {
    /// Step sizes offered by the control panel (mm).
    pub steps: Vec<f64>,
    pub step: f64,
    /// Feed used for jog moves (mm/s).
    pub feed: f64,
    /// Feed of a hold-to-jog, the button held longer than a click (mm/s). Gentle, so the
    /// tool can be brought onto a mark by holding the button.
    pub hold_feed: f64,
}

impl Default for JogSettings {
    fn default() -> Self {
        Self {
            steps: vec![0.1, 1.0, 5.0, 10.0, 50.0],
            step: 5.0,
            feed: 100.0,
            hold_feed: 20.0,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct ConsoleSettings {
    pub timestamps: bool,
    /// Show lines the app sends on its own (status polls, handshake).
    pub show_system: bool,
}

impl Default for ConsoleSettings {
    fn default() -> Self {
        Self {
            timestamps: true,
            show_system: false,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct McpSettings {
    /// Built-in MCP server (loopback only). Off by default.
    pub enabled: bool,
    /// AI may move devices / run programs. Off = read-only tools only.
    pub allow_control: bool,
    pub port: u16,
}

impl Default for McpSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            allow_control: false,
            port: 38440,
        }
    }
}

/// The remote door: the app's own interface in the browser of a phone or laptop on the same
/// network. Off by default.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct RemoteSettings {
    pub enabled: bool,
    pub port: u16,
}

impl Default for RemoteSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            port: 8787,
        }
    }
}

/// Who is at the interface. An operator runs the cell from the operator screen; an engineer
/// sets it up and programs it.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Role {
    Operator,
    Engineer,
}

/// Which door an interface came through.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum AccessDoor {
    /// The window of the app, on the computer that runs it.
    Local,
    /// A paired browser, through the remote door.
    Remote,
}

/// What the interface asking may do.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AccessStatus {
    pub door: AccessDoor,
    pub role: Role,
    /// An engineer password is set. The password itself is never sent.
    pub has_password: bool,
    /// The name this browser was paired under (remote door only).
    pub device: Option<String>,
}

/// What a paired device may do beyond an operator, without the engineer password: the rights
/// of an Elbot pendant. Given one by one in Settings → Access; [`DeviceGrant::Jog`] is part
/// of all the others.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[serde(rename_all = "camelCase")]
pub enum DeviceGrant {
    /// Hold to jog, and steps of 1 mm or 1°.
    Jog,
    /// Switch digital outputs.
    Outputs,
    /// Turn the motors on, and release them after a review.
    Motors,
    /// Save the points P1 to P16.
    Teach,
    /// Connect and disconnect the Elbot of the project.
    Link,
    /// Dry run, run and finish saved programs.
    Programs,
}

/// A browser that was paired with the remote door.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PairedDevice {
    pub id: String,
    pub name: String,
    pub paired_at: u64,
    /// The last time it called, in ms since the Unix epoch.
    pub last_seen: Option<u64>,
    /// Its extra rights, if any.
    #[serde(default)]
    pub grants: Vec<DeviceGrant>,
}

/// One address of the door with the code, as a picture for a phone's camera.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PairingLink {
    /// The address, as in [`RemoteStatus::urls`].
    pub url: String,
    /// The QR code of the link that opens the address and pairs.
    pub qr_svg: String,
}

/// A pairing code that is waiting to be typed into a browser.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PairingCode {
    pub code: String,
    pub expires_at: u64,
    /// One for each address, the likeliest first.
    #[serde(default)]
    pub links: Vec<PairingLink>,
}

/// The remote door as it is now.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct RemoteStatus {
    pub enabled: bool,
    pub running: bool,
    pub port: u16,
    /// Addresses to type into a browser on the same network, e.g. `http://192.168.1.20:8787`.
    pub urls: Vec<String>,
    pub last_error: Option<String>,
    pub devices: Vec<PairedDevice>,
    /// The code shown now, if one is waiting. Only the interface that asked for it gets it.
    pub pairing: Option<PairingCode>,
    /// The app runs without a window (`deltax-pro serve`): the door cannot be closed from
    /// the interface.
    pub headless: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct UpdateSettings {
    pub auto_check: bool,
}

impl Default for UpdateSettings {
    fn default() -> Self {
        Self { auto_check: true }
    }
}

/// Live state of the built-in MCP server. `token` is shown to the user so they can paste the
/// client config; it is never exposed through MCP itself.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct McpStatus {
    pub enabled: bool,
    pub running: bool,
    pub allow_control: bool,
    pub port: u16,
    /// `http://127.0.0.1:<port>/mcp` while running.
    pub url: Option<String>,
    pub token: Option<String>,
    /// Ready-to-paste client config (JSON) for stdio clients such as Claude Desktop.
    pub client_config: Option<String>,
    pub last_error: Option<String>,
}

/// One AI tool call, shown in the UI activity chip.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct McpActivity {
    pub ts: u64,
    pub tool: String,
    /// Short human summary, e.g. `send_device_command robot0 "G28"`.
    pub summary: String,
    pub ok: bool,
    /// The tool can change device/program state (needs "Allow AI control").
    pub control: bool,
}

// ───────────────────────────── Links & ports ─────────────────────────────

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum LinkConfig {
    /// 8N1, no flow control. `port` is the OS name (`COM5`, `/dev/cu.usbserial-10`).
    Serial {
        port: String,
        baud: u32,
    },
    Tcp {
        host: String,
        port: u16,
    },
    /// Built-in simulator; `model` is a profile id (`delta-x-3`, `x-conveyor`, …).
    Simulated {
        model: String,
    },
    /// A Modbus TCP server (a PLC, an I/O module). `unit` is the unit id (1 on most).
    ModbusTcp {
        host: String,
        port: u16,
        unit: u8,
    },
    /// A Modbus RTU device on a serial port (RS-485 adapter): 8 data bits, one stop bit.
    ModbusRtu {
        port: String,
        baud: u32,
        parity: Parity,
        unit: u8,
    },
}

/// Parity of a serial line.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
#[serde(rename_all = "camelCase")]
pub enum Parity {
    #[default]
    None,
    Even,
    Odd,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum PortKind {
    Usb,
    Bluetooth,
    Builtin,
    Virtual,
    #[default]
    Unknown,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct PortInfo {
    /// OS port name, the value to put in [`LinkConfig::Serial`].
    pub name: String,
    /// Friendly label: USB product name when known, else the port name.
    pub label: String,
    pub kind: PortKind,
    pub vid: Option<u16>,
    pub pid: Option<u16>,
    pub serial_number: Option<String>,
    pub manufacturer: Option<String>,
    pub product: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[serde(rename_all = "camelCase")]
pub enum DeviceKind {
    Robot,
    Conveyor,
    Encoder,
    Slider,
    /// Any line-based device without a profile (raw console + scripts only): a barcode
    /// reader, a scale.
    Generic,
    /// A PLC or an I/O module: a table of named signals (Modbus).
    Io,
}

impl DeviceKind {
    /// Id prefix for new devices of this kind (`robot` → `robot0`, `robot1`, …).
    pub fn id_prefix(self) -> &'static str {
        match self {
            DeviceKind::Robot => "robot",
            DeviceKind::Conveyor => "conveyor",
            DeviceKind::Encoder => "encoder",
            DeviceKind::Slider => "slider",
            DeviceKind::Generic => "device",
            DeviceKind::Io => "io",
        }
    }
}

/// What the device said about itself during the handshake.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct DeviceIdentity {
    /// Raw handshake reply (`YesDelta`, `YesXConveyor`, …).
    pub handshake: String,
    pub model: Option<String>,
    pub firmware: Option<String>,
    /// Other identification replies, keyed by the query (`IMEI`, `MainboardVersion`, …).
    pub extra: BTreeMap<String, String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ProbeResult {
    pub link: LinkConfig,
    pub kind: DeviceKind,
    /// Best matching profile id, when the identity is enough to tell.
    pub profile: Option<String>,
    pub identity: DeviceIdentity,
}

/// One row of the start screen: a port and what was found on it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DetectedDevice {
    pub port: PortInfo,
    /// `None` when the port was not probed (busy, skipped) or nothing answered.
    pub probe: Option<ProbeResult>,
    pub error: Option<Error>,
    /// A device of the open project already bound to this port.
    pub device: Option<DeviceId>,
}

// ───────────────────────────── Profiles ─────────────────────────────

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[serde(rename_all = "camelCase")]
pub enum Axis {
    X,
    Y,
    Z,
    W,
    U,
    V,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AxisRange {
    pub min: f64,
    pub max: f64,
}

/// Reachable volume of a delta robot: a cylinder (XY radius, Z range) plus extra-axis ranges.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Workspace {
    pub radius: f64,
    pub z_min: f64,
    pub z_max: f64,
    pub w: Option<AxisRange>,
    pub u: Option<AxisRange>,
    pub v: Option<AxisRange>,
}

/// Motion parameters. `None` = leave unchanged / not supported by the model.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct MotionParams {
    /// Feed (mm/s).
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

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MotionCaps {
    /// Upper limits accepted by the firmware.
    pub max: MotionParams,
    /// Firmware defaults after power-on.
    pub default: MotionParams,
    /// Conservative values applied by Home when `safety.cautiousMotion` is on.
    pub cautious: MotionParams,
    /// Smallest move the firmware executes (mm).
    pub min_step: f64,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
#[serde(rename_all = "camelCase")]
pub enum EndEffectorKind {
    #[default]
    None,
    Vacuum,
    Gripper,
    Pen,
    Laser,
    Custom,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TcpEndpoint {
    pub host: String,
    pub port: u16,
}

/// One end effector a robot model can carry, and how a program switches it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ToolInfo {
    pub kind: EndEffectorKind,
    /// Line that switches it on without a level (`M03 D4`); `None` when it needs a level
    /// or has no on/off action (a pen).
    pub on: Option<String>,
    /// Line that switches it on at a level, `{value}` standing for the number
    /// (`M03 S{value}`).
    pub on_value: Option<String>,
    pub off: Option<String>,
    /// Range of the level (gripper opening, laser power); `None` when the tool is just
    /// on/off.
    pub level: Option<AxisRange>,
}

/// Public summary of a device profile (a declarative data file in `profiles/` plus the
/// protocol family that implements it). The UI builds the control panel from this.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ProfileInfo {
    /// `delta-x-2`, `delta-x-3`, `x-conveyor`, `x-encoder`, `slider-x`, `generic`.
    pub id: String,
    pub name: String,
    pub kind: DeviceKind,
    /// Protocol family implementing this profile (`delta-x2`, `delta-x3`, `x-conveyor`, …).
    pub family: String,
    pub description: String,
    pub docs_url: Option<String>,
    pub baud: u32,
    pub tcp: Option<TcpEndpoint>,
    /// Axes the model has, in display order.
    pub axes: Vec<Axis>,
    pub workspace: Option<Workspace>,
    pub motion: Option<MotionCaps>,
    pub end_effectors: Vec<EndEffectorKind>,
    /// Details of each entry of `end_effectors`, in the same order.
    #[serde(default)]
    pub tools: Vec<ToolInfo>,
    pub digital_inputs: u8,
    pub digital_outputs: u8,
    pub analog_inputs: u8,
    pub pwm_outputs: u8,
    /// Conveyor modes the model supports (empty for other kinds).
    pub conveyor_modes: Vec<ConveyorMode>,
    /// The built-in simulator can play this profile.
    pub simulated: bool,
    /// Travel of a linear axis (Slider X), in mm; `None` for other kinds.
    #[serde(default)]
    pub travel: Option<AxisRange>,
    /// Arm geometry of a delta robot whose profile gives it; `None` for other models.
    #[serde(default)]
    pub geometry: Option<RobotGeometry>,
    /// Lines the operator confirms before the console sends them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub confirm: Vec<ConfirmCommand>,
    /// A six-joint arm's joint limits (degrees), joint 1 first; empty for other robots. The
    /// Control panel jogs these joints one at a time.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub joints: Vec<AxisRange>,
    /// A six-joint arm's pose to work from (joint angles, degrees), joint 1 first; empty when
    /// the profile gives none. The Control panel moves there by joint angles.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ready_pose: Vec<f64>,
}

/// A line the operator confirms before it is sent, and why.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ConfirmCommand {
    /// The command's first word and its aliases, as the profile writes them.
    pub words: Vec<String>,
    /// What can happen: `motorsOff`, `brakesRelease`, `homeReference`, `saveSettings`,
    /// `factoryReset`, `driveReset` or `outputMode` (the UI words it).
    pub reason: ConfirmReason,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum ConfirmReason {
    /// The arm loses its holding torque and can fall.
    MotorsOff,
    /// With the motors off the arm can fall.
    BrakesRelease,
    /// The pose the arm is in becomes its Home: taught points change meaning.
    HomeReference,
    /// What the device stores changes.
    SaveSettings,
    /// The stored settings go back to their defaults.
    FactoryReset,
    /// A drive fault is cleared: its cause may still be there.
    DriveReset,
    /// Every output changes type and switches off: a gripper can let go.
    OutputMode,
}

/// Arm geometry of a rotary delta robot (mm, degrees), as its profile gives it.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RobotGeometry {
    /// Side of the base triangle whose edge midpoints are the shoulder joints.
    pub f: f64,
    /// Side of the moving-platform triangle.
    pub e: f64,
    /// Upper arm length.
    pub rf: f64,
    /// Forearm length.
    pub re: f64,
    /// The robot's Z plus this is the Z of the platform's joints below the shoulders.
    pub z_offset: f64,
    pub theta_min: Option<f64>,
    pub theta_max: Option<f64>,
}

// ───────────────────────────── Devices ─────────────────────────────

/// Per-device user options stored with the project.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct DeviceOptions {
    /// Display names by physical address. Never used to address a device.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub io_names: BTreeMap<String, String>,
    /// Tighter workspace than the profile's (never wider).
    pub workspace: Option<Workspace>,
    /// Z the robot retracts to before long travels started by the app.
    pub safe_z: Option<f64>,
    pub end_effector: EndEffectorKind,
    /// How many of the profile's extra axes (W, U, V, in that order) this robot has fitted:
    /// the app shows only those. `None`: all of them. Nothing is sent to the device: a Delta
    /// X S enables its axes with its own commands (`M60`–`M62`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub extra_axes: Option<u8>,
    /// The signals of a PLC or an I/O module (`DeviceKind::Io`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub signals: Option<SignalTable>,
    /// A robot: the surface under it (the table, the belt), mm in its Z. A move whose tool
    /// path goes lower (more than [`TABLE_TOLERANCE_MM`]) is refused before it is sent, and a
    /// dry run reports it. Nothing is sent to the robot about it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub table_z: Option<f64>,
    /// A robot: things in its reach the tool must keep out of below their top (a feeder, a
    /// camera stand, a fence), in its X, Y and Z. Like `table_z`, a move whose tool path goes
    /// in is refused before it is sent, and a dry run reports it.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub keep_out: Vec<KeepOut>,
    /// A robot: how long its tool is, from the flange to the tip, mm. A delta reports the
    /// tip itself: there it is only drawn. A six-joint arm reports its flange: there the app
    /// moves, reads and teaches the tip, this far along the tool's axis (with
    /// `tool_offset`). `None`: not set (an arm's tip is its flange; a usual tool of its kind
    /// is drawn).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_length: Option<f64>,
    /// A six-joint arm: how far the tool's tip lies off the flange's axis, X and Y in the
    /// flange's own frame, mm (a gripper mounted to one side). `None`: on the axis.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_offset: Option<[f64; 2]>,
    /// A six-joint arm: its tools by name (a gripper, a spray gun, a torch). The one in use is
    /// `tool_name`; `tool_length` and `tool_offset` are then its tip
    /// ([`DeviceOptions::with_tool_in_use`] keeps them so), and everything that moves, reads
    /// or draws the tip reads those two.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tools: Vec<NamedTool>,
    /// The tool of `tools` in use, by name. `None`: the tool in use has no name (or none is
    /// set).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_name: Option<String>,
    /// A six-joint arm: work frames, each taught by three points of the tip (a jig, a pallet).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub frames: Vec<WorkFrame>,
    /// The frame of `frames` that moves are written in (by a program's `useFrame`, or chosen
    /// in the Control panel). `None`: the robot's own coordinates. Positions read stay in the
    /// robot's own coordinates.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub frame_name: Option<String>,
    /// A simulated robot: where it truly stands in the practice hall (the practice world's
    /// coordinates). What the app believes comes from calibrations; this is what the practice
    /// world plays, so a calibration that is off shows as misses. `None`: at the hall's
    /// origin, unturned. Not used for a real device.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sim_place: Option<SimPlace>,
}

/// Where a simulated thing truly is in the practice hall: X, Y (mm) and how far it is turned
/// (degrees, counter-clockwise seen from above). The hall's coordinates are those of a robot
/// standing at its origin, unturned.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct SimPlace {
    pub x: f64,
    pub y: f64,
    pub turn: f64,
}

impl SimPlace {
    /// The hall point of `p`, given in this thing's own coordinates.
    pub fn to_hall(&self, p: [f64; 2]) -> [f64; 2] {
        let (s, c) = self.turn.to_radians().sin_cos();
        [self.x + c * p[0] - s * p[1], self.y + s * p[0] + c * p[1]]
    }

    /// Hall point `p` in this thing's own coordinates.
    pub fn from_hall(&self, p: [f64; 2]) -> [f64; 2] {
        let (s, c) = self.turn.to_radians().sin_cos();
        let (dx, dy) = (p[0] - self.x, p[1] - self.y);
        [c * dx + s * dy, -s * dx + c * dy]
    }

    /// The numbers can be used: finite, within 100 m of the origin.
    pub fn is_valid(&self) -> bool {
        [self.x, self.y, self.turn]
            .iter()
            .all(|v| v.is_finite() && v.abs() <= 100_000.0)
    }
}

/// The most keep-out boxes a robot has.
pub const MAX_KEEP_OUT: usize = 20;

/// How far below the table the tool may go before a move is refused or a dry run reports it
/// (a pen, a spring-loaded tip pressed onto the surface), mm.
pub const TABLE_TOLERANCE_MM: f64 = 1.0;

/// A box standing on the table, robot mm: from `x_min` to `x_max`, `y_min` to `y_max`, up to
/// `top_z`.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct KeepOut {
    pub name: String,
    pub x_min: f64,
    pub x_max: f64,
    pub y_min: f64,
    pub y_max: f64,
    pub top_z: f64,
}

/// How many named tools and work frames a robot keeps.
pub const MAX_TOOLS: usize = 20;
pub const MAX_FRAMES: usize = 20;

/// A tool of an arm, by name: its tip in the flange's frame (`length` along the tool's axis,
/// `offset` across it, mm) and its mass (kg), which is written down for the person who sets
/// the arm up (the firmware is not told).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct NamedTool {
    pub name: String,
    pub length: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offset: Option<[f64; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mass: Option<f64>,
}

/// A work frame, taught by three points of the tool's tip in the robot's own coordinates
/// (mm): its origin, a point along its X axis, and a point in its XY plane on the side of
/// its +Y. Its Z is X × Y (up from a table taught from above).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct WorkFrame {
    pub name: String,
    pub origin: [f64; 3],
    pub x_point: [f64; 3],
    pub plane_point: [f64; 3],
}

/// How far apart a frame's three points must be (mm), so a slip of a few tenths while
/// teaching them does not turn the frame much.
pub const FRAME_MIN_SPAN: f64 = 10.0;

impl WorkFrame {
    /// The frame's axes in the robot's coordinates, as the columns of a rotation (X, Y, Z),
    /// or `None` when its points are too near each other or on one line.
    pub fn axes(&self) -> Option<[[f64; 3]; 3]> {
        let sub = |a: [f64; 3], b: [f64; 3]| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
        let cross = |a: [f64; 3], b: [f64; 3]| {
            [
                a[1] * b[2] - a[2] * b[1],
                a[2] * b[0] - a[0] * b[2],
                a[0] * b[1] - a[1] * b[0],
            ]
        };
        let norm = |a: [f64; 3]| (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt();
        let along = sub(self.x_point, self.origin);
        let side = sub(self.plane_point, self.origin);
        let points = [self.origin, self.x_point, self.plane_point];
        if points.iter().flatten().any(|v| !v.is_finite()) || norm(along) < FRAME_MIN_SPAN {
            return None;
        }
        let x = along.map(|v| v / norm(along));
        let up = cross(x, side);
        // The plane point's distance from the X line.
        if norm(up) < FRAME_MIN_SPAN {
            return None;
        }
        let z = up.map(|v| v / norm(up));
        let y = cross(z, x);
        Some([0, 1, 2].map(|i| [x[i], y[i], z[i]]))
    }
}

fn same_name(a: &str, b: &str) -> bool {
    a.trim().eq_ignore_ascii_case(b.trim())
}

impl DeviceOptions {
    /// The named tool `name`, the case and spaces around it ignored.
    pub fn tool_named(&self, name: &str) -> Option<&NamedTool> {
        self.tools.iter().find(|t| same_name(&t.name, name))
    }

    /// The work frame `name`, the case and spaces around it ignored.
    pub fn frame_named(&self, name: &str) -> Option<&WorkFrame> {
        self.frames.iter().find(|f| same_name(&f.name, name))
    }

    /// The work frame moves are written in, `None` for the robot's own coordinates.
    pub fn frame_in_use(&self) -> Option<&WorkFrame> {
        self.frame_name.as_deref().and_then(|n| self.frame_named(n))
    }

    /// These options with `tool_length` and `tool_offset` set from the named tool in use, so
    /// what reads the tip reads that tool. Fails when `tool_name` or `frame_name` names
    /// nothing.
    pub fn with_tool_in_use(mut self) -> crate::Result<Self> {
        if let Some(name) = self.frame_name.clone() {
            if self.frame_named(&name).is_none() {
                return Err(Error::invalid(format!(
                    "There is no work frame \"{}\".",
                    name.trim()
                )));
            }
        }
        let Some(name) = self.tool_name.clone() else {
            return Ok(self);
        };
        let tool = self
            .tool_named(&name)
            .cloned()
            .ok_or_else(|| Error::invalid(format!("There is no tool \"{}\".", name.trim())))?;
        self.tool_name = Some(tool.name.clone());
        self.tool_length = (tool.length.abs() > 1e-9).then_some(tool.length);
        self.tool_offset = tool.offset.filter(|o| o.iter().any(|v| v.abs() > 1e-9));
        Ok(self)
    }

    /// Refuse a table height or keep-out boxes that cannot be: not numbers, a box without
    /// size or name, too many.
    /// A six-joint arm's tool tip in the flange's frame (X Y across, Z along the tool, mm), or
    /// `None` when no tool is set (the tip is the flange).
    pub fn tool_tip(&self) -> Option<[f64; 3]> {
        let length = self.tool_length.filter(|v| v.is_finite());
        let offset = self.tool_offset.filter(|o| o.iter().all(|v| v.is_finite()));
        let [x, y] = offset.unwrap_or([0.0, 0.0]);
        let tip = [x, y, length.unwrap_or(0.0)];
        tip.iter().any(|v| v.abs() > 1e-9).then_some(tip)
    }

    pub fn check_cell(&self) -> crate::Result<()> {
        if self.io_names.len() > 128
            || self.io_names.iter().any(|(key, value)| {
                key.is_empty()
                    || key.len() > 16
                    || value.chars().count() > 40
                    || value.chars().any(char::is_control)
            })
        {
            return Err(Error::invalid("invalid I/O labels"));
        }
        if self.sim_place.is_some_and(|p| !p.is_valid()) {
            return Err(Error::invalid(
                "Where a simulator stands must be numbers within 100 m.",
            ));
        }
        if self.table_z.is_some_and(|z| !z.is_finite()) {
            return Err(crate::Error::invalid(
                "The table height must be a number (mm).",
            ));
        }
        if self
            .tool_length
            .is_some_and(|l| !l.is_finite() || !(0.0..=1000.0).contains(&l))
        {
            return Err(crate::Error::invalid(
                "The tool's length must be 0 to 1000 mm.",
            ));
        }
        if self
            .tool_offset
            .is_some_and(|o| o.iter().any(|v| !v.is_finite() || v.abs() > 500.0))
        {
            return Err(crate::Error::invalid(
                "The tool's tip must be within 500 mm of the flange's axis.",
            ));
        }
        self.check_tools_and_frames()?;
        if self.keep_out.len() > MAX_KEEP_OUT {
            return Err(crate::Error::invalid(format!(
                "A robot has at most {MAX_KEEP_OUT} keep-out boxes."
            )));
        }
        for b in &self.keep_out {
            let name = b.name.trim();
            if name.is_empty() || name.chars().count() > 40 {
                return Err(crate::Error::invalid(
                    "Give each keep-out box a name of 1 to 40 characters.",
                ));
            }
            let numbers = [b.x_min, b.x_max, b.y_min, b.y_max, b.top_z];
            if numbers.iter().any(|v| !v.is_finite()) || b.x_min >= b.x_max || b.y_min >= b.y_max {
                return Err(crate::Error::invalid(format!(
                    "Keep-out box \"{name}\": X from must be less than X to, and Y from less than Y to."
                )));
            }
        }
        Ok(())
    }

    fn check_tools_and_frames(&self) -> crate::Result<()> {
        if self.tools.len() > MAX_TOOLS {
            return Err(Error::invalid(format!(
                "A robot has at most {MAX_TOOLS} tools."
            )));
        }
        if self.frames.len() > MAX_FRAMES {
            return Err(Error::invalid(format!(
                "A robot has at most {MAX_FRAMES} work frames."
            )));
        }
        let names_ok = |names: Vec<&str>, what: &str| -> crate::Result<()> {
            for (i, name) in names.iter().enumerate() {
                let trimmed = name.trim();
                if trimmed.is_empty() || trimmed.chars().count() > 40 {
                    return Err(Error::invalid(format!(
                        "Give each {what} a name of 1 to 40 characters."
                    )));
                }
                if names[..i].iter().any(|other| same_name(other, name)) {
                    return Err(Error::invalid(format!(
                        "Two {what}s are called \"{trimmed}\": give each its own name."
                    )));
                }
            }
            Ok(())
        };
        names_ok(self.tools.iter().map(|t| t.name.as_str()).collect(), "tool")?;
        names_ok(
            self.frames.iter().map(|f| f.name.as_str()).collect(),
            "work frame",
        )?;
        for tool in &self.tools {
            let name = tool.name.trim();
            if !tool.length.is_finite() || !(0.0..=1000.0).contains(&tool.length) {
                return Err(Error::invalid(format!(
                    "Tool \"{name}\": its length must be 0 to 1000 mm."
                )));
            }
            if tool
                .offset
                .is_some_and(|o| o.iter().any(|v| !v.is_finite() || v.abs() > 500.0))
            {
                return Err(Error::invalid(format!(
                    "Tool \"{name}\": its tip must be within 500 mm of the flange's axis."
                )));
            }
            if tool
                .mass
                .is_some_and(|m| !m.is_finite() || !(0.0..=100.0).contains(&m))
            {
                return Err(Error::invalid(format!(
                    "Tool \"{name}\": its mass must be 0 to 100 kg."
                )));
            }
        }
        for frame in &self.frames {
            if frame.axes().is_none() {
                return Err(Error::invalid(format!(
                    "Work frame \"{}\": its three points must be at least {FRAME_MIN_SPAN} mm apart and not on one line.",
                    frame.name.trim()
                )));
            }
        }
        if let Some(name) = &self.tool_name {
            if self.tool_named(name).is_none() {
                return Err(Error::invalid(format!(
                    "There is no tool \"{}\".",
                    name.trim()
                )));
            }
        }
        if let Some(name) = &self.frame_name {
            if self.frame_named(name).is_none() {
                return Err(Error::invalid(format!(
                    "There is no work frame \"{}\".",
                    name.trim()
                )));
            }
        }
        Ok(())
    }
}

/// The USB adapter a serial device was last connected through. Port names follow the
/// socket (`/dev/cu.usbserial-1140`) or the computer (`COM5`); this lets the app find the
/// device again when its port name changed.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct UsbIdentity {
    pub vid: u16,
    pub pid: u16,
    /// Many adapters (CH340) have none: then the device itself is asked what it is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub serial_number: Option<String>,
}

/// A device of the project (persisted).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DeviceConfig {
    pub id: DeviceId,
    /// User-facing name, defaults to the profile name.
    pub name: String,
    pub kind: DeviceKind,
    pub profile: String,
    pub link: LinkConfig,
    /// Connect when the project opens (also when the app starts with it).
    pub auto_connect: bool,
    #[serde(default)]
    pub options: DeviceOptions,
    /// The USB adapter of the last connection over a serial port, remembered by the app.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usb: Option<UsbIdentity>,
}

/// Request to add a device; the app assigns the id (`robot0`, …).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct NewDevice {
    pub name: Option<String>,
    pub kind: DeviceKind,
    pub profile: String,
    pub link: LinkConfig,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum ConnectionState {
    #[default]
    Disconnected,
    /// Opening the link.
    Connecting,
    /// Link open, handshake in progress.
    Identifying,
    Connected,
    /// The link dropped unexpectedly; the device stays quarantined until reconnected.
    Lost,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct QueueInfo {
    /// Commands waiting behind the one in flight.
    pub pending: u32,
    pub in_flight: Option<CommandId>,
    /// Isolated after a timeout/disconnect: every command is refused until a new session.
    pub quarantined: bool,
    pub quarantine_reason: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum HomeState {
    #[default]
    Unknown,
    Homing,
    Homed,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Position {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub w: Option<f64>,
    pub u: Option<f64>,
    pub v: Option<f64>,
}

/// Move target: omitted axes keep their value.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct PositionTarget {
    pub x: Option<f64>,
    pub y: Option<f64>,
    pub z: Option<f64>,
    pub w: Option<f64>,
    pub u: Option<f64>,
    pub v: Option<f64>,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct EndEffectorState {
    pub kind: EndEffectorKind,
    pub on: bool,
    /// Analog level when the tool has one (gripper opening, laser power), else `None`.
    pub value: Option<f64>,
}

/// Shared controller bank mode reported by Elbot M12. The flange is independent.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ElbotOutputMode {
    Pnp,
    Npn,
}

/// One input or output point. `value` is `None` until read; digital points use 0/1.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct IoPoint {
    /// Exact M04 command value. The shared level in value remains on the 0..255 scale.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub word16: Option<u16>,
    pub index: u8,
    pub analog: bool,
    pub value: Option<f64>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct RobotState {
    pub homed: HomeState,
    /// Last known position (reported by the robot, or the target of the last finished move).
    pub position: Option<Position>,
    /// False after connect, a stop, a timeout or a failed home: the real position is unknown.
    pub position_trusted: bool,
    /// The firmware's software stop is latched (`Emergency:Stop` was sent, or the robot
    /// reported `Delta:Stop`). A stopped robot queues or refuses every command, so the app
    /// sends it nothing but queries until the operator homes it: Home resumes the firmware
    /// first. Connecting never clears it.
    #[serde(default)]
    pub stopped: bool,
    /// The robot ignored the line that leaves the software stop (`Emergency:Resume`) when it
    /// was last homed: its firmware has no software stop, so it ignores `Emergency:Stop`
    /// too and the app's STOP only stops what the app sends next, not a move already
    /// running. Delta X 2 firmware before February 2024 is like this. Known from the first
    /// Home of a session; `false` until then.
    #[serde(default)]
    pub stop_ignored: bool,
    pub moving: bool,
    pub motors_enabled: Option<bool>,
    /// `true` = absolute (G90), `false` = relative (G91).
    pub absolute: bool,
    /// Last motion parameters the app knows the robot uses.
    pub motion: MotionParams,
    pub end_effector: EndEffectorState,
    pub inputs: Vec<IoPoint>,
    pub outputs: Vec<IoPoint>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_mode: Option<ElbotOutputMode>,
    /// T1 addresses a separate bank. Controller consumers must never see it as D0 or I0.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub flange_inputs: Vec<IoPoint>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub flange_outputs: Vec<IoPoint>,
    /// The robot follows a conveyor (`SYNC`): the coordinates of the moves are on the moving
    /// object, and the app turns them into robot coordinates. `None` when it does not.
    #[serde(default)]
    pub tracking: Option<Tracking>,
    /// What the robot's drives report, on a robot whose firmware says (Elbot). `None` on the
    /// others.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drives: Option<DriveState>,
    /// The joint angles J1 to J6 in degrees of a six-joint arm (Elbot), worked out from where
    /// the tool is; `None` on other robots and while the tool's pose is not known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub joints: Option<[f64; 6]>,
    /// The robot ended its last jog by itself, and why, in its own word (an arm: `IK` when
    /// the tool cannot go on that way from its pose, `LIMIT` at a joint's limit). `None`
    /// while a jog runs or was stopped by the app.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub jog_ended: Option<String>,
    /// A six-joint arm: the tool's tip in the flange's frame (X Y Z, mm) that `position`
    /// is of; `None`: the position is the flange's. The robot itself only knows its flange.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool: Option<[f64; 3]>,
    /// Where the moves queued so far leave the robot's flange, while one of them has not
    /// ended: the next line is checked from there (reach, table, keep-out boxes). The app's
    /// own bookkeeping, never sent to the window.
    #[serde(skip)]
    pub queued_end: Option<Position>,
    /// A six-joint arm: where each move played from its joint buffer and not ended yet
    /// leaves the flange, and the joint angles there, oldest first. The app's bookkeeping.
    #[serde(skip)]
    pub buffered_ends: Vec<(Position, [f64; 6])>,
    /// The firmware's output watch for a path (Elbot `ARC`) faulted and waits to be cleared
    /// before it takes another path. The app's bookkeeping.
    #[serde(skip)]
    pub path_output_fault: bool,
}

/// The drives of a robot that reports them (Elbot).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct DriveState {
    /// Last M463 sample per axis. A missing or busy sample is unknown.
    #[serde(default)]
    pub status_words: [Option<u16>; 6],
    /// A drive faulted: the robot's own report of it. Every drive stopped and the robot takes
    /// no move until the fault is cleared (on Elbot `M208`, from the operator's console).
    pub fault: Option<String>,
    /// The robot's emergency-stop button is pressed.
    pub estop_pressed: bool,
    /// The robot is held by a controlled stop that only its own resume command continues
    /// (Elbot `Motion:Stop`, then `Motion:Resume` from the operator's console); Home is
    /// refused by the robot meanwhile.
    pub motion_stop: bool,
}

/// Conveyor tracking of one robot. From [`Tracking::anchor_s`] on, the coordinates of a move
/// are where the point is on an object carried by the belt, given as where that point was at
/// the anchor; the app adds the distance the belt travels until the robot gets there.
///
/// The fields after `velocity` are the app's own bookkeeping, on the device clock (seconds
/// since the device manager started); they are not sent to the screen.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Tracking {
    /// Belt velocity in robot coordinates, mm/s.
    pub velocity: [f64; 3],
    /// When the object frame was fixed (the moment the `SYNC` line was accepted).
    #[serde(skip)]
    pub anchor_s: f64,
    /// The program said that moment itself (`SYNC … AT t`): moves marked with `SYNC` at
    /// their end keep it. Without it, each run of marked moves fixes the frame anew, at the
    /// moment its first move is accepted.
    #[serde(skip)]
    pub anchor_given: bool,
    /// When the last move the app planned ends: a later move starts there.
    #[serde(skip)]
    pub busy_until_s: f64,
    /// Speed along the object of the moves without `F`, mm/s.
    #[serde(skip)]
    pub feed: Option<f64>,
    /// Robot velocity at the end of the last planned move, mm/s (zero when it stops there).
    #[serde(skip)]
    pub last_velocity: [f64; 3],
    /// Robot position where the last planned move ends.
    #[serde(skip)]
    pub last_target: Option<[f64; 3]>,
    /// The program marks moves with `SYNC` at their end (the older form): each marked move
    /// is one ordinary move that ends where the object will be at that moment. Its other
    /// moves stay where they say.
    #[serde(skip)]
    pub per_move: bool,
    /// Lines that go out before the next planned move and are not one (the robot's own
    /// start and end speed put back).
    #[serde(skip)]
    pub setup_lines: u8,
    /// No move has been planned since `SYNC`: the first one starts softly.
    #[serde(skip)]
    pub fresh: bool,
    /// The start and end speeds before `SYNC` changed them, put back by `SYNC OFF`.
    #[serde(skip)]
    pub saved_start: Option<f64>,
    #[serde(skip)]
    pub saved_end: Option<f64>,
    /// Planned moves admitted but not written yet, in order. Each is planned again for the
    /// moment it goes on the wire, so a reply that comes late does not add up.
    #[serde(skip)]
    pub queue: Vec<TrackedLeg>,
    /// Where and when the last move written ends, and the robot velocity there.
    #[serde(skip)]
    pub written: Option<WrittenEnd>,
}

/// One planned move of a robot following a conveyor, as admitted.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct TrackedLeg {
    /// The line as admitted.
    pub line: String,
    /// The point on the object it goes to and the speed along the object; `None` for a move
    /// in robot coordinates (speeding up, a wait).
    pub goal: Option<([f64; 3], f64)>,
    /// Robot position where it ends, its duration and the robot velocity at its end.
    pub to: [f64; 3],
    pub seconds: f64,
    pub end_velocity: [f64; 3],
    /// Words of the line that go out with the move as they are (` W30`): the tool's angle.
    pub extra: String,
}

/// The end of the last move written for a robot following a conveyor.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct WrittenEnd {
    pub at: [f64; 3],
    pub until_s: f64,
    pub velocity: [f64; 3],
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
#[serde(rename_all = "camelCase")]
pub enum ConveyorMode {
    #[default]
    Unknown,
    /// Output-pin mode.
    Output,
    Position,
    Velocity,
    /// The conveyor's own inputs control it.
    Input,
    /// A knob / potentiometer on the device controls it (Desktop and Short conveyors).
    Manual,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct ConveyorState {
    pub mode: ConveyorMode,
    /// Commanded speed, signed (mm/s).
    pub speed: Option<f64>,
    /// Last commanded/known position in position mode (mm).
    pub position: Option<f64>,
    pub running: bool,
    /// Acceleration the app set with `M315 A` (mm/s²); `None` until it set one.
    #[serde(default)]
    pub accel: Option<f64>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct EncoderState {
    /// Last reported position (mm or counts, as the encoder is configured).
    pub position: Option<f64>,
    pub updated_at: Option<u64>,
    /// Automatic report period, `None`/0 = off.
    pub auto_report_ms: Option<u32>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct SliderState {
    pub homed: HomeState,
    pub position: Option<f64>,
    pub speed: Option<f64>,
    pub accel: Option<f64>,
    pub moving: bool,
}

/// Kind-specific live state. Exactly the part matching the device kind is `Some`.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct DeviceState {
    pub robot: Option<RobotState>,
    pub conveyor: Option<ConveyorState>,
    pub encoder: Option<EncoderState>,
    pub slider: Option<SliderState>,
    /// The signals of a PLC or an I/O module, as last read.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub signals: Option<SignalsState>,
    /// What a device without a profile said by itself (a barcode, a weight).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<TextState>,
}

impl DeviceState {
    /// Whether something on this device moves by itself now, as far as the app knows. The
    /// one place that says so: the emergency stop and the end of a program both ask it.
    pub fn moves(&self) -> bool {
        self.robot
            .as_ref()
            .is_some_and(|r| r.moving || r.homed == HomeState::Homing || r.tracking.is_some())
            || self.conveyor.as_ref().is_some_and(|c| c.running)
            || self
                .slider
                .as_ref()
                .is_some_and(|s| s.moving || s.homed == HomeState::Homing)
    }
}

/// Live snapshot of a device, sent whole in every `device` event.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DeviceInfo {
    pub config: DeviceConfig,
    pub connection: ConnectionState,
    /// Why the last connect attempt or session ended, if it failed.
    pub last_error: Option<Error>,
    pub identity: Option<DeviceIdentity>,
    pub queue: QueueInfo,
    pub state: DeviceState,
}

// ───────────────────────────── Commands & log ─────────────────────────────

/// Who asked for a command. Replies go back only to the owner (safety rule 1).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum CommandOrigin {
    /// The operator, from the control panel or the console.
    Manual,
    Script {
        program: ProgramId,
    },
    /// An AI client through MCP.
    Mcp,
    /// A person in a browser (or at a pendant) paired with the remote door.
    Api,
    /// The app itself (handshake, status queries, cautious-motion setup).
    System,
    /// An installed plugin the person at the computer let control the cell
    /// (`devices.control`), by its id.
    Plugin {
        plugin: String,
    },
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum CommandState {
    Queued,
    /// Written to the wire, waiting for completion.
    Sent,
    Done,
    /// The device answered with an error.
    Failed,
    /// No completion in time: outcome unknown, the device is quarantined.
    TimedOut,
    /// Called off by a stop, a disconnect or a fault: either removed from the queue before
    /// it was sent, or abandoned while in flight (the device may still have executed it).
    Cancelled,
}

impl CommandState {
    pub fn is_final(self) -> bool {
        !matches!(self, CommandState::Queued | CommandState::Sent)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CommandRequest {
    pub device: DeviceId,
    /// One wire line without the terminator.
    pub text: String,
    pub origin: CommandOrigin,
    /// Overrides the protocol's time limit for this command.
    pub timeout_ms: Option<u64>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CommandRecord {
    pub id: CommandId,
    pub device: DeviceId,
    pub text: String,
    pub origin: CommandOrigin,
    pub state: CommandState,
    /// Lines received while this command was in flight (data lines and the final ack).
    pub replies: Vec<String>,
    pub error: Option<Error>,
    pub queued_at: u64,
    pub sent_at: Option<u64>,
    pub finished_at: Option<u64>,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum LogDir {
    /// Sent to the device.
    Tx,
    /// Received from the device.
    Rx,
    /// App note (connected, quarantined, …).
    Info,
    Error,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LogLine {
    /// Monotonic across all devices.
    pub seq: u64,
    pub ts: u64,
    pub device: Option<DeviceId>,
    pub dir: LogDir,
    pub text: String,
    pub origin: Option<CommandOrigin>,
    pub command: Option<CommandId>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct LogQuery {
    pub device: Option<DeviceId>,
    /// Return lines with `seq` greater than this (forward paging).
    pub after_seq: Option<u64>,
    /// Return lines with `seq` lower than this (backward paging).
    pub before_seq: Option<u64>,
    /// Max lines; 0 = default (500).
    pub limit: u32,
    pub contains: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct LogPage {
    /// Oldest first.
    pub lines: Vec<LogLine>,
    pub has_more: bool,
}

// ───────────────────────────── Typed device actions ─────────────────────────────

/// What the control panel (and MCP) asks a device to do. The protocol layer turns an action
/// into wire lines for the device's model; raw lines go through `send_command` instead.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum DeviceAction {
    // -- robot
    Home,
    /// Relative step along one axis (mm, signed).
    Jog {
        axis: Axis,
        distance: f64,
        feed: Option<f64>,
    },
    /// A six-joint arm: a step in its tool's frame, from the tool's tip: along the tool's X Y
    /// Z (mm) or about them (W U V, degrees), signed.
    ToolJog {
        axis: Axis,
        distance: f64,
        feed: Option<f64>,
    },
    /// A single step at the tip along or about a taught frame's axes.
    FrameJog {
        frame: String,
        axis: Axis,
        distance: f64,
        feed: Option<f64>,
    },
    /// A six-joint arm: turn its joints to these angles (degrees), joint 1 first; `None`
    /// leaves a joint where it is. The angles are the ones to go to, whatever mode a program
    /// left the robot in.
    MoveJoints {
        joints: [Option<f64>; 6],
        /// Degrees per second.
        feed: Option<f64>,
    },
    /// Linear move. `relative` = offsets from the current position.
    MoveTo {
        target: PositionTarget,
        relative: bool,
        motion: Option<MotionParams>,
    },
    /// Set default motion parameters for the following moves.
    SetMotion {
        motion: MotionParams,
    },
    SetEndEffector {
        on: bool,
        value: Option<f64>,
    },
    SelectEndEffector {
        kind: EndEffectorKind,
    },
    SetOutput {
        index: u8,
        analog: bool,
        value: f64,
    },
    SetFlangeOutput {
        index: u8,
        on: bool,
    },
    SetOutput16 {
        index: u8,
        value: u16,
    },
    /// Read every input the profile declares.
    ReadInputs,
    SetMotors {
        enabled: bool,
    },
    QueryPosition,
    // -- conveyor
    ConveyorSetMode {
        mode: ConveyorMode,
    },
    /// Velocity mode: signed mm/s, 0 stops the belt.
    ConveyorRun {
        speed: f64,
    },
    /// Position mode: absolute target (mm) at an optional speed.
    ConveyorMoveTo {
        position: f64,
        speed: Option<f64>,
    },
    // -- encoder
    EncoderRead,
    EncoderReset,
    /// Automatic position reports every `intervalMs`; 0 turns them off.
    EncoderAutoReport {
        interval_ms: u32,
    },
    // -- slider
    SliderHome,
    SliderMoveTo {
        position: f64,
        speed: Option<f64>,
        accel: Option<f64>,
    },
    SliderRelease,
    // -- PLC, I/O module
    /// Write one signal of the device's table, by name (a coil or a holding register).
    WriteSignal {
        name: String,
        value: f64,
    },
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ActionOutcome {
    /// The commands the action expanded to, in order, all final.
    pub commands: Vec<CommandRecord>,
    pub device: DeviceInfo,
}

/// Start a hold-to-jog (the robot moves while the button is held).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct JogHoldRequest {
    pub device: DeviceId,
    pub axis: Axis,
    /// `+1` or `-1`.
    pub direction: i8,
    pub feed: Option<f64>,
    /// A six-joint arm's joint (1 to 6) to turn instead of moving along `axis`; `feed` is then
    /// in degrees/s. Only a robot whose firmware jogs its joints (Elbot) takes it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub joint: Option<u8>,
    /// A six-joint arm: move along or about the tool's own axes, from its tip, instead of the
    /// robot's.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub tool_frame: bool,
}

/// Lease for a hold-to-jog: call `jog_pulse` at least every `heartbeat_ms`, else it stops.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct JogLease {
    pub id: u64,
    pub device: DeviceId,
    /// 450 ms (safety rule 10).
    pub heartbeat_ms: u64,
    /// One hold lasts at most this long (30 s).
    pub max_ms: u64,
}

/// Start moving a robot after a target the caller keeps moving (the mouse in the workspace
/// view). The robot goes there along a smooth path, never faster than `feed`, and stops
/// when the caller lets go (`follow_stop`) or stops sending targets. The lease it returns
/// is a [`JogLease`]: every target counts as a pulse.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct FollowRequest {
    pub device: DeviceId,
    /// Top speed (mm/s). Default: the working speed, else the profile's cautious feed.
    pub feed: Option<f64>,
}

/// Where a follow goes now (mm, absolute).
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct FollowTarget {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    /// The tool's direction to turn to, `[W, U, V]` in degrees, on a robot that turns its
    /// tool (a six-axis arm). `None`: the direction is kept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn: Option<[f64; 3]>,
}

/// One segment of a follow: a straight move to `x y z` whose speed goes from `start_speed`
/// to `end_speed` (mm/s), in a run that never goes faster than `top_speed`.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct FollowSegment {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub start_speed: f64,
    pub end_speed: f64,
    pub top_speed: f64,
    /// The tool's direction at the end, `[W, U, V]` in degrees; `None` keeps it. A turn is
    /// counted in degrees as a move is in mm (the speeds above cover both).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn: Option<[f64; 3]>,
}

// ───────────────────────────── Cell (safety supervisor) ─────────────────────────────

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum CellMode {
    /// Manual control allowed.
    #[default]
    Ready,
    /// At least one program is running: manual / remote motion is blocked.
    AutoRunning,
    Stopping,
    /// A timeout, disconnect or runtime fault happened: everything is stopped until an
    /// operator resets the fault.
    Faulted,
    /// A quarantined device is being reconnected.
    Recovering,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CellFault {
    pub code: ErrorCode,
    pub message: String,
    pub device: Option<DeviceId>,
    pub program: Option<ProgramId>,
    pub at: u64,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct CellState {
    pub mode: CellMode,
    pub fault: Option<CellFault>,
    /// Devices that must be reconnected before the fault can be reset.
    pub quarantined: Vec<DeviceId>,
    /// Programs currently holding the cell in Auto.
    pub running: Vec<ProgramId>,
    /// Why nothing may move or switch now, whatever the mode says: only questions are taken.
    /// STOP, connecting and recovering always work.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interlock: Option<CellInterlock>,
}

/// Why the cell is locked (see [`CellState::interlock`]).
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum InterlockReason {
    /// The emergency-stop signal says "pressed".
    EstopPressed,
    /// The emergency-stop signal cannot be read: nobody can tell whether it is pressed.
    EstopUnreadable,
    /// `line.json` is damaged: nobody can tell which signal is the emergency stop.
    LineSetupUnreadable,
    /// Another project is being opened: its emergency-stop signal is not watched yet.
    ProjectOpening,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CellInterlock {
    pub reason: InterlockReason,
    pub message: String,
    /// The device an unreadable signal is wired to, when the project has it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device: Option<DeviceId>,
}

// ───────────────────────────── GScript ─────────────────────────────

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Severity {
    /// Blocks running (GS1xxx) or stopped the run (GSR1xxx).
    Error,
    /// GS2xxx.
    Warning,
    Info,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Diagnostic {
    /// `GS1004`, `GS2001`, `GSR1002`, …
    pub code: String,
    pub severity: Severity,
    /// 1-based.
    pub line: u32,
    /// 1-based.
    pub column: u32,
    /// Exclusive end column on the same line, when known.
    pub end_column: Option<u32>,
    pub message: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct ValidateResult {
    /// No diagnostic of severity `error`.
    pub ok: bool,
    pub diagnostics: Vec<Diagnostic>,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum ReferenceCategory {
    Keyword,
    /// Built-in primitive (`M98 P…` or called by name).
    Primitive,
    Function,
    /// A firmware command of a device profile.
    DeviceCommand,
}

/// One entry of the in-app reference / autocomplete list (English, with Vietnamese for the language).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ReferenceItem {
    pub name: String,
    pub category: ReferenceCategory,
    pub signature: String,
    pub summary: String,
    /// The summary in Vietnamese, for the language (not device commands): the app's own text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary_vi: Option<String>,
    pub example: Option<String>,
    /// For device commands: the profile id it belongs to.
    pub profile: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum WorkerState {
    #[default]
    Idle,
    Validating,
    Running,
    WaitingForDevice,
    WaitingForTimer,
    WaitingForCondition,
    Stopping,
    Completed,
    /// Stopped by a script error (GSR1xxx) that is not a device fault.
    Failed,
    /// Stopped by a device fault (timeout, disconnect): the cell is Faulted.
    Faulted,
}

impl WorkerState {
    pub fn is_active(self) -> bool {
        !matches!(
            self,
            WorkerState::Idle | WorkerState::Completed | WorkerState::Failed | WorkerState::Faulted
        )
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct WorkerInfo {
    pub program: ProgramId,
    pub state: WorkerState,
    /// 1-based line being executed (or where it stopped).
    pub line: Option<u32>,
    /// Program revision that is running / last ran.
    pub revision: Option<u64>,
    pub started_at: Option<u64>,
    pub finished_at: Option<u64>,
    /// Why it ended in `failed`/`faulted`.
    pub error: Option<Diagnostic>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct RunOptions {
    /// Device used by lines without a device prefix; overrides the program's default.
    pub default_device: Option<DeviceId>,
    /// Start at this 1-based line instead of the top.
    pub from_line: Option<u32>,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum OutputLevel {
    /// `PRINT` / `ECHO` output of the script.
    Print,
    Info,
    Warning,
    Error,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct WorkerOutput {
    pub program: ProgramId,
    pub ts: u64,
    pub level: OutputLevel,
    pub line: Option<u32>,
    pub text: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ProgramMeta {
    /// File-safe slug, unique in the project and stable: `pick-place`.
    pub id: ProgramId,
    /// The name as the user typed it, in any language: `Pick & Place`, `Gắp thả`.
    #[serde(default)]
    pub name: String,
    /// File name inside the project's `programs/` folder, e.g. `pick-place.gscript`.
    pub file: String,
    /// Device used by lines without a device prefix.
    pub default_device: Option<DeviceId>,
    /// Place in the project's start list (1 first): **Run project** starts the programs that
    /// have one, in this order. `None`: not started by it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_order: Option<u32>,
    /// The devices a person has checked this program on, for the text it has now
    /// (`Engine::set_program_check`). Only a program that asks for it needs one.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub checked_on: Vec<DeviceId>,
    /// Incremented on every saved change.
    pub revision: u64,
    pub updated_at: u64,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ProgramDoc {
    pub meta: ProgramMeta,
    pub source: String,
}

// ───────────────────────────── Variables ─────────────────────────────

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Default)]
pub struct Point2 {
    pub x: f64,
    pub y: f64,
}

/// A point; a point taught on an arm also keeps how its tool was turned (W U V, degrees).
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Default)]
pub struct Point3 {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub w: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub u: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub v: Option<f64>,
}

impl Point3 {
    /// A point without a tool turn.
    pub const fn at(x: f64, y: f64, z: f64) -> Self {
        Point3 {
            x,
            y,
            z,
            w: None,
            u: None,
            v: None,
        }
    }

    /// The tool's turn, when the point has one.
    pub fn turn(&self) -> Option<[f64; 3]> {
        Some([self.w?, self.u?, self.v?])
    }
}

/// A GScript / project variable value. JSON: `{ "type": "number", "value": 12.5 }`.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(tag = "type", content = "value", rename_all = "camelCase")]
pub enum VarValue {
    #[default]
    Null,
    Number(f64),
    Text(String),
    Bool(bool),
    Point2(Point2),
    Point3(Point3),
    /// Row-major matrix (calibration transforms).
    Matrix(Vec<Vec<f64>>),
    List(Vec<VarValue>),
    Map(BTreeMap<String, VarValue>),
}

impl VarValue {
    pub fn as_number(&self) -> Option<f64> {
        match self {
            VarValue::Number(n) => Some(*n),
            VarValue::Bool(b) => Some(if *b { 1.0 } else { 0.0 }),
            _ => None,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct VarEntry {
    /// Dotted name without the `#` sigil: `count`, `robot0.x`, `pick.offset`.
    pub name: String,
    pub value: VarValue,
    /// Saved with the project (`true`) or kept only until the app closes (`false`).
    pub persistent: bool,
    pub updated_at: u64,
    /// The robot a point was taught with: its numbers are a place in that robot's
    /// coordinates only. `None` = not known (written by a program, a plugin or an older app).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub taught_by: Option<DeviceId>,
}

// ───────────────────────────── Project ─────────────────────────────

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ProjectInfo {
    pub name: String,
    /// Absolute folder path.
    pub path: String,
    /// The implicit project created on first launch.
    pub is_default: bool,
    pub created_at: u64,
    pub updated_at: u64,
}

/// What connecting the project's devices did with one device marked auto-connect.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DeviceReconnect {
    pub device: DeviceId,
    /// The serial port it is on now, when it has one.
    pub port: Option<String>,
    /// Its saved port, when it was found on another one (the new port is saved).
    pub moved_from: Option<String>,
    /// `None`: connected (or it already was). `notFound`: not plugged in; `conflict`: two
    /// ports answer like it and nothing tells which is which; else why the connection failed.
    pub error: Option<Error>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RecentProject {
    pub name: String,
    pub path: String,
    pub opened_at: u64,
    /// The folder no longer exists.
    pub missing: bool,
}

// ───────────────────────────── Operator screen ─────────────────────────────

/// What the operator screen of a project shows, chosen by the engineer. Saved in the
/// project folder (`operator.json`), so it travels with the project.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct OperatorSetup {
    /// Heading of the screen; empty: the project's name.
    #[serde(default)]
    pub title: String,
    /// What the cell can make, each with the programs it starts. Empty: **Run** starts the
    /// project's start list (Run project).
    #[serde(default)]
    pub products: Vec<OperatorProduct>,
    /// Id of the product chosen now; `None` while there are no products.
    #[serde(default)]
    pub product: Option<String>,
    /// Variables shown read-only, in this order (counters, results).
    #[serde(default)]
    pub values: Vec<OperatorValue>,
    /// Number variables the operator may change, each within its limits.
    #[serde(default)]
    pub inputs: Vec<OperatorInput>,
    /// Id of the vision job whose picture the screen shows.
    #[serde(default)]
    pub camera: Option<String>,
    /// Open the operator screen when the app starts with this project.
    #[serde(default)]
    pub open_at_start: bool,
    /// Leaving the operator screen asks for a PIN. The PIN itself is never sent to the UI.
    #[serde(default)]
    pub has_pin: bool,
    /// Goes up with every change; given by the core. A save sends the revision it started
    /// from and is refused (`Conflict`) when the setup was changed meanwhile. Choosing a
    /// product and setting the PIN do not raise it.
    #[serde(default)]
    pub revision: u64,
}

/// One thing the cell makes: the programs to start for it, in order, each on its own device,
/// and the Vision jobs its programs use.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct OperatorProduct {
    /// Stable id; given by the core when empty.
    #[serde(default)]
    pub id: String,
    pub name: String,
    pub programs: Vec<ProgramId>,
    /// What a code on the part or the tray, or a PLC, gives for this product
    /// (`selectProduct`); empty: none.
    #[serde(default)]
    pub code: String,
    /// The Vision job each role names for this product: a program that asks for the role
    /// (`detect("Top camera")`) gets the job of the product chosen now.
    #[serde(default)]
    pub jobs: Vec<ProductJob>,
}

/// A role the programs ask for, and the Vision job it is for one product.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ProductJob {
    /// The name programs use, in place of a job's name.
    pub role: String,
    /// The Vision job's id.
    pub job: String,
}

/// A variable the operator sees.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct OperatorValue {
    pub var: String,
    /// Shown instead of the variable's name; empty: the name.
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub unit: String,
}

/// A number variable the operator may change, never outside `min..=max`.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct OperatorInput {
    pub var: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub unit: String,
    pub min: f64,
    pub max: f64,
    /// Values must be whole steps from `min`; `None`: any value.
    #[serde(default)]
    pub step: Option<f64>,
}

// ───────────────────────────── Line connection ─────────────────────────────

/// Where a signal lives in a Modbus device.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[serde(rename_all = "camelCase")]
pub enum SignalArea {
    /// One bit, read and written (function codes 1, 5).
    Coil,
    /// One bit, read only (function code 2).
    DiscreteInput,
    /// 16-bit words, read and written (function codes 3, 6, 16).
    HoldingRegister,
    /// 16-bit words, read only (function code 4).
    InputRegister,
}

impl SignalArea {
    pub fn writable(self) -> bool {
        matches!(self, SignalArea::Coil | SignalArea::HoldingRegister)
    }

    pub fn is_bit(self) -> bool {
        matches!(self, SignalArea::Coil | SignalArea::DiscreteInput)
    }
}

/// How the words of a register signal are read. Bit areas are always [`SignalData::Bit`].
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
#[serde(rename_all = "camelCase")]
pub enum SignalData {
    Bit,
    #[default]
    U16,
    I16,
    /// Two registers.
    U32,
    I32,
    /// Two registers, IEEE 754.
    F32,
}

impl SignalData {
    /// Registers (or bits) the value takes.
    pub fn words(self) -> u16 {
        match self {
            SignalData::Bit | SignalData::U16 | SignalData::I16 => 1,
            SignalData::U32 | SignalData::I32 | SignalData::F32 => 2,
        }
    }
}

/// One named signal of a PLC or an I/O module. Programs read it as `#<device>.<name>` and
/// write it with a line to the device, `<device> <name>=<value>`.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SignalDef {
    /// A letter, then letters, digits and `_`; unique in the device, case ignored.
    pub name: String,
    pub area: SignalArea,
    /// Address on the wire, from 0 (register 40001 of a PLC manual is holding register 0).
    pub address: u16,
    #[serde(default)]
    pub data: SignalData,
    /// The value programs see is the raw value times this (0.1 for tenths). `None` = 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scale: Option<f64>,
}

/// The signals of one device and how they are read.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct SignalTable {
    /// How often every signal is read, in ms (20 – 10 000).
    pub poll_ms: u32,
    /// 32-bit values have their low word first (many PLCs), not the high word.
    pub low_word_first: bool,
    pub signals: Vec<SignalDef>,
}

impl Default for SignalTable {
    fn default() -> Self {
        Self {
            poll_ms: 100,
            low_word_first: false,
            signals: Vec::new(),
        }
    }
}

/// The signals of a connected PLC or I/O module, by name. A signal that was not read yet is
/// missing.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct SignalsState {
    pub values: BTreeMap<String, f64>,
}

/// The last line a device without a profile sent by itself.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct TextState {
    pub line: Option<String>,
    /// Lines received by themselves in this connection.
    pub count: u64,
    pub at: Option<u64>,
}

/// Who else may run and stop the cell on this computer. Off by default, like AI control.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct LineSettings {
    /// The PLC door: the app answers as a Modbus TCP server on `plc_port`, on every network
    /// of this computer. A PLC writes Run, Stop and Home and reads the state of the cell.
    pub plc_door: bool,
    pub plc_port: u16,
    /// Only this address may use the door (the PLC's). `None` = any address.
    pub plc_only_from: Option<String>,
}

impl Default for LineSettings {
    fn default() -> Self {
        Self {
            plc_door: false,
            // 502 needs administrator rights on Linux and macOS.
            plc_port: 1502,
            plc_only_from: None,
        }
    }
}

/// A file of the project or of the app that is damaged or cannot be saved. Shown until
/// someone has seen it, or until saving works.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct FileProblem {
    /// Names this problem for `file_problem_seen`.
    pub id: String,
    /// The file's name.
    pub file: String,
    pub state: FileState,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum FileState {
    /// It could not be read; the file as it was is kept under this name beside it.
    Damaged { kept_as: String },
    /// The last save failed. The app keeps trying.
    NotSaved { reason: String },
}

/// `<prefix>-N` for something new in a project, with a number never given before: `next` is
/// kept with the project and only grows, so what still names a deleted thing finds nothing
/// instead of another one. `taken` covers projects saved before there was a counter.
pub fn next_id(prefix: &str, next: &mut u32, taken: impl Fn(&str) -> bool) -> String {
    loop {
        *next = next.saturating_add(1);
        let id = format!("{prefix}-{next}");
        if !taken(&id) {
            return id;
        }
    }
}

/// Buttons and the emergency-stop signal of the cell, kept with the project
/// (`line.json`). A signal is `<device>.<name>`: a signal of a PLC or I/O module
/// (`io0.Start`) or a digital input of a robot (`robot0.I2`).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct LineSetup {
    /// Runs the cell when it goes from 0 to 1, like Run on the operator screen.
    pub start: Option<String>,
    /// Stops the cell when it goes from 0 to 1.
    pub stop: Option<String>,
    /// Watched all the time: everything stops and the cell faults when it says "pressed".
    /// While it does, or while it cannot be read, nothing moves or switches, whoever asks
    /// ([`CellState::interlock`]).
    pub estop: Option<String>,
    /// The emergency-stop signal is 1 while everything is fine (a normally closed contact:
    /// a broken wire reads as pressed). `false`: 1 means pressed.
    pub estop_ok_high: bool,
}

impl Default for LineSetup {
    fn default() -> Self {
        Self {
            start: None,
            stop: None,
            estop: None,
            estop_ok_high: true,
        }
    }
}

/// What a button or the emergency-stop signal reads now.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct LineInput {
    /// The signal, as set up (`io0.Start`).
    pub signal: String,
    /// `None`: not readable (the device is not connected, or has no such signal).
    pub value: Option<f64>,
    /// Why it cannot be read or used, in English.
    pub problem: Option<String>,
}

/// One command a PLC or a button gave.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LineCommand {
    pub at: u64,
    pub door: Door,
    /// `run`, `stop`, `home`, `product 2`, `emergency stop`.
    pub what: String,
    /// Why it was refused; `None` when it was done.
    pub error: Option<Error>,
}

/// Live state of the line connection: the PLC door and the buttons.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct LineStatus {
    /// The PLC door answers on `plc_port`.
    pub plc_listening: bool,
    pub plc_port: u16,
    /// Why the door could not open (the port is taken…).
    pub plc_error: Option<String>,
    /// Addresses of the PLCs connected now.
    pub plc_clients: Vec<String>,
    pub start: Option<LineInput>,
    pub stop: Option<LineInput>,
    pub estop: Option<LineInput>,
    /// Why the setup (`line.json`) could not be read. The cell stays locked until someone
    /// saves it again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub setup_problem: Option<String>,
    /// The last commands from a PLC or a button, newest first (at most 20).
    pub commands: Vec<LineCommand>,
}

// ───────────────────────────── Production ─────────────────────────────

/// Where a command to run or stop the cell came from. Every door calls the same commands;
/// the journal keeps which one it was.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Door {
    /// The operator screen.
    Operator,
    /// The workbench: Run project, STOP.
    App,
    /// An AI client through MCP.
    Ai,
    /// A remote client (reserved).
    Remote,
    /// The app itself: the project or the app was closed.
    System,
    /// A PLC through the PLC door (the cell as a Modbus server).
    Plc,
    /// A Start or Stop button, or the emergency-stop signal, wired to an input.
    Button,
    /// A plugin allowed to control the cell.
    Plugin,
}

impl From<&CommandOrigin> for Door {
    fn from(origin: &CommandOrigin) -> Self {
        match origin {
            CommandOrigin::Manual | CommandOrigin::Script { .. } => Door::App,
            CommandOrigin::Mcp => Door::Ai,
            CommandOrigin::Api => Door::Remote,
            CommandOrigin::System => Door::System,
            CommandOrigin::Plugin { .. } => Door::Plugin,
        }
    }
}

/// How a run ended.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum RunEnd {
    /// Every program reached its end.
    Finished,
    /// Someone stopped its programs (Stop).
    Stopped,
    /// STOP: every device and program was halted.
    Halted,
    /// A script error stopped a program.
    Failed,
    /// A device fault stopped the cell.
    Fault,
    /// The project or the app was closed while it ran.
    Interrupted,
    /// The product changed while it ran (its programs go on, in the next run).
    Changeover,
}

/// What the project counts and when its shifts start. Chosen by the engineer.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct ProductionSetup {
    /// The number variable the programs raise for every part made (without the `#`).
    /// `None`: runs are timed but not counted.
    pub count_var: Option<String>,
    /// When each shift starts, in minutes after midnight, in order. Empty: no shifts.
    pub shifts: Vec<u16>,
}

/// What the practice world saw during a run on the simulators: the parts the simulated
/// tools truly took, the switches that took nothing, the parts let go, and how far from a
/// part's centre the tool was on average. A set-up mistake shows as a number here.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct PracticeTally {
    pub taken: u64,
    pub missed: u64,
    pub put_down: u64,
    /// Mean distance from the tool to the centre of each part taken, mm; `None`: none taken.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offset_mm: Option<f64>,
}

/// One **Run** of the cell (Run on the operator screen, or Run project), from the journal.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ProductionRun {
    pub id: u64,
    /// Id of the product made; `None`: the project's start list.
    pub product: Option<String>,
    /// The product's name when the run started; empty without a product.
    pub name: String,
    pub programs: Vec<ProgramId>,
    /// Who started it.
    pub door: Door,
    pub started_at: u64,
    /// `None` while it runs.
    pub ended_at: Option<u64>,
    pub end: Option<RunEnd>,
    /// Who stopped it, when someone did and the core knows who.
    pub ended_by: Option<Door>,
    /// Parts counted over the whole run; `None`: the project counted nothing then.
    pub count: Option<f64>,
    /// The part of `count` made inside the report's period.
    pub count_in_range: Option<f64>,
    /// Why it ended in `failed` or `fault`.
    pub message: Option<String>,
    /// Parts its programs wrote down (`logPart`), and how many of them failed.
    #[serde(default)]
    pub parts: u32,
    #[serde(default)]
    pub failed: u32,
    /// What the practice world saw, for a run on the simulators (so far, while it runs).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub practice: Option<PracticeTally>,
}

/// One part a program wrote down with `logPart` during a run, from the journal.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct ProductionPart {
    pub at: u64,
    pub run: u64,
    /// The Vision job that found it, by name.
    pub job: String,
    /// Its kind (the part's name in the job).
    pub label: String,
    /// `None`: the kind has no checks.
    pub pass: Option<bool>,
    /// The checks it failed, by name.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub failed: Vec<String>,
    /// A printed code read: its kind (QR, DataMatrix …) and what it says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// Each value its checks measured, with the check's limits.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub values: Vec<PartValue>,
    /// Where it was, robot mm.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub y: Option<f64>,
    /// The picture of a failed part, relative to the project folder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture: Option<String>,
}

/// One value a check measured on a part, with its limits.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct PartValue {
    pub name: String,
    pub value: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
}

/// The parts written down in a period: how many passed, why the others failed, and the
/// spread of each value measured.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct ProductionQuality {
    pub parts: u64,
    /// Parts whose kind is checked: passed and failed.
    pub passed: u64,
    pub failed: u64,
    /// Codes read.
    pub codes: u64,
    /// Each failed check and how many parts failed it, most first.
    pub reasons: Vec<RejectReason>,
    /// One line per job, kind and check.
    pub stats: Vec<MeasureStat>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct RejectReason {
    pub job: String,
    pub label: String,
    pub check: String,
    pub count: u64,
}

/// The spread of one value over the parts of a period.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct MeasureStat {
    pub job: String,
    pub label: String,
    pub check: String,
    pub count: u64,
    pub mean: f64,
    /// Standard deviation of the sample.
    pub spread: f64,
    pub min: f64,
    pub max: f64,
    /// The check's limits (the last ones written down).
    pub low: Option<f64>,
    pub high: Option<f64>,
    /// Process capability: the distance from the mean to the nearer limit in three
    /// spreads. `None` without a limit or without spread.
    pub cpk: Option<f64>,
    /// The latest values, oldest first (at most 200), for a chart.
    pub recent: Vec<f64>,
}

/// One fault of the cell, from the journal.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ProductionFault {
    pub at: u64,
    /// The error code, as in [`ErrorCode`] (`timeout`, `disconnected`, …).
    pub code: String,
    pub message: String,
    pub device: Option<DeviceId>,
    pub program: Option<ProgramId>,
    /// The run it stopped.
    pub run: Option<u64>,
    /// When the operator reset it; `None`: not yet.
    pub reset_at: Option<u64>,
}

/// Totals of a period, for one product or for everything.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct ProductionTotal {
    pub product: Option<String>,
    pub name: String,
    /// Runs that were running at some time in the period.
    pub runs: u32,
    /// Time programs ran inside the period, ms.
    pub run_ms: u64,
    /// Parts counted inside the period; `None`: nothing was counted.
    pub count: Option<f64>,
    /// Faults raised inside the period.
    pub faults: u32,
    /// Time from those faults to their reset (to now for one not reset), ms.
    pub fault_ms: u64,
}

/// What the cell did between `from` (included) and `to` (excluded).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct ProductionReport {
    pub from: u64,
    pub to: u64,
    pub total: ProductionTotal,
    /// One line per product made in the period, in the order they were first made.
    pub products: Vec<ProductionTotal>,
    /// Newest first.
    pub runs: Vec<ProductionRun>,
    /// Newest first.
    pub faults: Vec<ProductionFault>,
    /// `runs` or `faults` was cut to its newest entries; the totals count everything.
    pub truncated: bool,
    /// The parts programs wrote down in the period (`logPart`).
    #[serde(default)]
    pub quality: ProductionQuality,
    /// Those parts, newest first (cut like `runs`).
    #[serde(default)]
    pub parts: Vec<ProductionPart>,
    /// What plugins allowed to control the cell did in the period, newest first (cut like
    /// `runs`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub plugin_commands: Vec<PluginCommand>,
}

/// One command a plugin gave the cell (`devices.control`), from the journal.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PluginCommand {
    pub at: u64,
    /// The plugin's id, and its English name then.
    pub plugin: String,
    pub name: String,
    /// `home robot0`, `move robot0 to X10 Y0 Z-300 F100`, `run program pick`.
    pub what: String,
    /// Why it was refused or failed; `None` when it was done.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Which table an export writes.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum ProductionTable {
    Runs,
    Faults,
    /// The parts programs wrote down.
    Parts,
}
