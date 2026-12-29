import type { Axis, NamedTool, WorkFrame, DryRunPoint } from "../../shared/robot3d/types";
// Mirror of crates/deltax-contract/src/{types,error,events}.rs — keep 1:1.
// OWNER: lead (contract). Do not edit from a feature module; report a "contract issue".
//
// Rules: camelCase; tagged unions use `type` (events use `kind`); timestamps are
// milliseconds since the Unix epoch; lengths mm, speeds mm/s, accelerations mm/s².

export type DeviceId = string;
export type ProgramId = string;
export type CommandId = number;

// ───────────── errors ─────────────

export type ErrorCode =
  | "portBusy"
  | "permissionDenied"
  | "systemDenied"
  | "notFound"
  | "timeout"
  | "disconnected"
  | "notConnected"
  | "alreadyConnected"
  | "notRecognized"
  | "invalidArgument"
  | "unsupported"
  | "conflict"
  | "busy"
  | "cancelled"
  | "deviceRejected"
  | "quarantined"
  | "cellFaulted"
  | "cellAuto"
  | "notHomed"
  | "homeReadbackFailed"
  | "stopped"
  | "emergencyStop"
  | "driveFault"
  | "outOfWorkspace"
  | "scriptInvalid"
  | "scriptFault"
  | "controlDisabled"
  | "confirmRequired"
  | "io"
  | "internal";

/** Every rejected API call rejects with this shape. */
export interface ApiError {
  code: ErrorCode;
  message: string;
}

// ───────────── app & settings ─────────────

export interface AppInfo {
  name: string;
  version: string;
  os: string;
  arch: string;
  dataDir: string;
  projectsDir: string;
  debugBuild: boolean;
}

/** `checkUpdate()`: `notConfigured` in builds without an update key (development, forks). */
export type UpdateCheck =
  | { status: "notConfigured" }
  | { status: "upToDate"; currentVersion: string }
  | { status: "available"; version: string; currentVersion: string; notes: string | null };

export type Language = "en" | "vi";
export type Theme = "system" | "light" | "dark";

export interface Settings {
  language: Language;
  theme: Theme;
  safety: SafetySettings;
  jog: JogSettings;
  console: ConsoleSettings;
  /** Read-only here: changed through the `mcp*` calls, `setSettings` ignores it. */
  mcp: McpSettings;
  /** Read-only here: changed through `setLineSettings`, `setSettings` ignores it. */
  line: LineSettings;
  /** Read-only here: changed through `remoteSetEnabled` / `remoteSetPort`. */
  remote: RemoteSettings;
  updates: UpdateSettings;
  /** The safety checklist before the first connection to a real device was confirmed. */
  safetyIntroDone: boolean;
  /** Read-only here: changed through `pluginSetDeveloperMode`. */
  plugins: PluginSettings;
}

/** Plugins on this computer. */
export interface PluginSettings {
  /** Plugins with a helper program may be installed from a file, and theirs run. */
  developerMode: boolean;
}

/** The remote door: the interface in a browser on the same network. Off by default. */
export interface RemoteSettings {
  enabled: boolean;
  port: number;
}

/** Who is at the interface. */
export type Role = "operator" | "engineer";
/** Which door an interface came through: the app's window, or a paired browser. */
export type AccessDoor = "local" | "remote";

export interface AccessStatus {
  door: AccessDoor;
  role: Role;
  /** An engineer password is set. The password itself is never sent. */
  hasPassword: boolean;
  /** The name this browser was paired under (remote door only). */
  device: string | null;
}

/** What a paired device may do more than an operator's browser (an Elbot pendant). */
export type DeviceGrant = "jog" | "outputs" | "motors" | "teach" | "link" | "programs";

export interface PairedDevice {
  id: string;
  name: string;
  pairedAt: number;
  /** The last time it called, ms since the epoch. */
  lastSeen: number | null;
  /** Its extra rights: none without `jog`, and only one device at a time has any. */
  grants: DeviceGrant[];
}

/** One address of the door with the code, as a picture for a phone's camera. */
export interface PairingLink {
  /** The address, as in `RemoteStatus.urls`. */
  url: string;
  /** The QR code of the link that opens the address and pairs. */
  qrSvg: string;
}

export interface PairingCode {
  code: string;
  expiresAt: number;
  /** One for each address, the likeliest first. */
  links: PairingLink[];
}

export interface RemoteStatus {
  enabled: boolean;
  running: boolean;
  port: number;
  /** Addresses to type into a browser on the same network. */
  urls: string[];
  lastError: string | null;
  devices: PairedDevice[];
  /** The code shown now, if one is waiting. */
  pairing: PairingCode | null;
  /** The app runs without a window: the door cannot be closed from the interface. */
  headless: boolean;
}

export interface SafetySettings {
  requireHome: boolean;
  cautiousMotion: boolean;
  commandTimeoutMs: number;
  motionTimeoutMs: number;
  autoProbePorts: boolean;
  /** Cap the speed of every robot move (manual, program, AI) at `speedLimit` mm/s. */
  limitSpeed: boolean;
  speedLimit: number;
}

export interface JogSettings {
  steps: number[];
  step: number;
  feed: number;
  /** Speed while a jog button is held longer than a click (mm/s). */
  holdFeed: number;
}

export interface ConsoleSettings {
  timestamps: boolean;
  showSystem: boolean;
}

export interface McpSettings {
  enabled: boolean;
  allowControl: boolean;
  port: number;
}

/** Who else may run and stop the cell on this computer. Off by default, like AI control. */
export interface LineSettings {
  /** The PLC door: the app answers as a Modbus TCP server on `plcPort`. */
  plcDoor: boolean;
  plcPort: number;
  /** Only this address may use the door (the PLC's). `null` = any address. */
  plcOnlyFrom: string | null;
}

export interface UpdateSettings {
  autoCheck: boolean;
}

export interface McpStatus {
  enabled: boolean;
  running: boolean;
  allowControl: boolean;
  port: number;
  url: string | null;
  token: string | null;
  clientConfig: string | null;
  lastError: string | null;
}

export interface McpActivity {
  ts: number;
  tool: string;
  summary: string;
  ok: boolean;
  control: boolean;
}

export interface McpToolSummary {
  name: string;
  description: string;
  control: boolean;
}

// ───────────── links & ports ─────────────

export type LinkConfig =
  | { type: "serial"; port: string; baud: number }
  | { type: "tcp"; host: string; port: number }
  | { type: "simulated"; model: string }
  /** A Modbus TCP server (a PLC, an I/O module). `unit` is the unit id (1 on most). */
  | { type: "modbusTcp"; host: string; port: number; unit: number }
  /** A Modbus RTU device on a serial port (RS-485 adapter): 8 data bits, one stop bit. */
  | { type: "modbusRtu"; port: string; baud: number; parity: Parity; unit: number };

export type Parity = "none" | "even" | "odd";

export type PortKind = "usb" | "bluetooth" | "builtin" | "virtual" | "unknown";

export interface PortInfo {
  name: string;
  label: string;
  kind: PortKind;
  vid: number | null;
  pid: number | null;
  serialNumber: string | null;
  manufacturer: string | null;
  product: string | null;
}

/** `io`: a PLC or I/O module with a table of named signals. `generic`: any text device. */
export type DeviceKind = "robot" | "conveyor" | "encoder" | "slider" | "generic" | "io";

export interface DeviceIdentity {
  handshake: string;
  model: string | null;
  firmware: string | null;
  extra: Record<string, string>;
}

export interface ProbeResult {
  link: LinkConfig;
  kind: DeviceKind;
  profile: string | null;
  identity: DeviceIdentity;
}

export interface DetectedDevice {
  port: PortInfo;
  probe: ProbeResult | null;
  error: ApiError | null;
  device: DeviceId | null;
}

// ───────────── profiles ─────────────

export type { Axis } from "../../shared/robot3d/types";

export interface AxisRange {
  min: number;
  max: number;
}

export interface Workspace {
  radius: number;
  zMin: number;
  zMax: number;
  w: AxisRange | null;
  u: AxisRange | null;
  v: AxisRange | null;
}

export interface MotionParams {
  feed?: number | null;
  accel?: number | null;
  jerk?: number | null;
  startSpeed?: number | null;
  endSpeed?: number | null;
}

export interface MotionCaps {
  max: MotionParams;
  default: MotionParams;
  cautious: MotionParams;
  minStep: number;
}

export type EndEffectorKind = "none" | "vacuum" | "gripper" | "pen" | "laser" | "custom";

export interface TcpEndpoint {
  host: string;
  port: number;
}

/** One end effector a robot model can carry, and how a program switches it. */
export interface ToolInfo {
  kind: EndEffectorKind;
  /** Line that switches it on without a level (`M03 D4`); null when it needs a level or has no on/off. */
  on: string | null;
  /** Line that switches it on at a level, `{value}` standing for the number (`M03 S{value}`). */
  onValue: string | null;
  off: string | null;
  /** Range of the level (gripper opening, laser power); null when the tool is just on/off. */
  level: AxisRange | null;
}

export interface ProfileInfo {
  id: string;
  name: string;
  kind: DeviceKind;
  family: string;
  description: string;
  docsUrl: string | null;
  baud: number;
  tcp: TcpEndpoint | null;
  axes: Axis[];
  workspace: Workspace | null;
  motion: MotionCaps | null;
  endEffectors: EndEffectorKind[];
  /** Details of each entry of `endEffectors`, in the same order. */
  tools: ToolInfo[];
  digitalInputs: number;
  digitalOutputs: number;
  analogInputs: number;
  pwmOutputs: number;
  conveyorModes: ConveyorMode[];
  simulated: boolean;
  /** Travel of a linear axis (Slider X), in mm; null for other kinds. */
  travel: AxisRange | null;
  /** Arm geometry of a delta robot whose profile gives it; null for other models. */
  geometry?: RobotGeometry | null;
  /** Lines the operator confirms before the console sends them. */
  confirm?: ConfirmCommand[];
  /** A six-joint arm's joint limits (degrees), joint 1 first; absent for other robots. */
  joints?: AxisRange[];
  /** A six-joint arm's pose to work from (joint angles, degrees); absent when none. */
  readyPose?: number[];
}

/** Why a line asks first. */
export type ConfirmReason = "motorsOff" | "brakesRelease" | "homeReference" | "saveSettings" | "factoryReset" | "driveReset" | "outputMode";

export interface ConfirmCommand {
  /** The command's first word and its aliases. */
  words: string[];
  reason: ConfirmReason;
}

/** Arm geometry of a rotary delta robot (mm, degrees), as its profile gives it. */
export interface RobotGeometry {
  /** Side of the base triangle whose edge midpoints are the shoulder joints. */
  f: number;
  /** Side of the moving-platform triangle. */
  e: number;
  /** Upper arm length. */
  rf: number;
  /** Forearm length. */
  re: number;
  /** The robot's Z plus this is the Z of the platform's joints below the shoulders. */
  zOffset: number;
  thetaMin: number | null;
  thetaMax: number | null;
}

// ───────────── devices ─────────────

export interface DeviceOptions {
  ioNames?: Record<string, string>;
  workspace: Workspace | null;
  safeZ: number | null;
  endEffector: EndEffectorKind;
  /**
   * How many of the profile's extra axes (W, U, V, in that order) the robot has fitted: the
   * app shows only those. Missing or null: all of them. Nothing is sent to the device.
   */
  extraAxes?: number | null;
  /** The signals of a PLC or an I/O module (kind `io`). Changed with `setDeviceSignals`. */
  signals?: SignalTable;
  /**
   * A robot: the surface under it (the table, the belt), mm in its Z. A dry run reports a tool
   * that goes lower. Nothing is sent to the robot and a real run is not stopped by it.
   */
  tableZ?: number | null;
  /** A robot: boxes the tool must keep out of below their top (at most 20). Like `tableZ`. */
  keepOut?: KeepOut[];
  /**
   * A robot: its tool from the flange to the tip, mm. A delta reports the tip: there it is only
   * drawn. A six-joint arm reports its flange: there the app moves, reads and teaches the tip,
   * this far along the tool's axis (with `toolOffset`). Absent = not set (an arm's tip is its
   * flange; a usual tool of its kind is drawn).
   */
  toolLength?: number | null;
  /** A six-joint arm: how far the tool's tip lies off the flange's axis, X and Y in the flange's frame, mm. */
  toolOffset?: [number, number] | null;
  /**
   * A six-joint arm: its tools by name. The one in use is `toolName`; the core then sets
   * `toolLength` and `toolOffset` to its tip, and everything that reads the tip reads those.
   */
  tools?: NamedTool[];
  /** The tool of `tools` in use, by name. Absent: the tool in use has no name. */
  toolName?: string | null;
  /** A six-joint arm: work frames, each taught by three points of the tip (a jig, a pallet). */
  frames?: WorkFrame[];
  /**
   * The frame of `frames` that program and console moves are written in (`useFrame`). Absent:
   * the robot's own coordinates. Readouts and Go to use robot coordinates. Jogging
   * chooses its frame separately.
   */
  frameName?: string | null;
  /**
   * A simulated robot: where it truly stands in the practice hall. What the app believes comes
   * from calibrations; the practice world plays this, so a calibration that is off shows as
   * misses. Absent: at the hall's origin, unturned.
   */
  simPlace?: SimPlace | null;
}

/** Where a simulated thing truly is in the practice hall: X, Y (mm), turn (degrees, counter-clockwise from above). */
export interface SimPlace {
  x: number;
  y: number;
  turn: number;
}

/** A box standing on the table, robot mm. */
export interface KeepOut {
  name: string;
  xMin: number;
  xMax: number;
  yMin: number;
  yMax: number;
  topZ: number;
}

/** The USB adapter a serial device was last connected through (remembered by the core). */
export interface UsbIdentity {
  vid: number;
  pid: number;
  serialNumber?: string;
}

export interface DeviceConfig {
  id: DeviceId;
  name: string;
  kind: DeviceKind;
  profile: string;
  link: LinkConfig;
  /** Connect when the project opens (also when the app starts with it). */
  autoConnect: boolean;
  options: DeviceOptions;
  usb?: UsbIdentity;
}

/** What connecting the project's devices did with one device marked auto-connect. */
export interface DeviceReconnect {
  device: DeviceId;
  port: string | null;
  /** Its saved port, when it was found on another one (the new port is saved). */
  movedFrom: string | null;
  /** null: connected. `notFound`: not plugged in; `conflict`: several ports answer like it. */
  error: ApiError | null;
}

export interface NewDevice {
  name: string | null;
  kind: DeviceKind;
  profile: string;
  link: LinkConfig;
}

export type ConnectionState = "disconnected" | "connecting" | "identifying" | "connected" | "lost";

export interface QueueInfo {
  pending: number;
  inFlight: CommandId | null;
  quarantined: boolean;
  quarantineReason: string | null;
}

export type HomeState = "unknown" | "homing" | "homed";

export interface Position {
  x: number;
  y: number;
  z: number;
  w: number | null;
  u: number | null;
  v: number | null;
}

export interface PositionTarget {
  x?: number | null;
  y?: number | null;
  z?: number | null;
  w?: number | null;
  u?: number | null;
  v?: number | null;
}

export interface EndEffectorState {
  kind: EndEffectorKind;
  on: boolean;
  value: number | null;
}

export interface IoPoint {
  word16?: number;
  index: number;
  analog: boolean;
  value: number | null;
}

export interface RobotState {
  homed: HomeState;
  position: Position | null;
  positionTrusted: boolean;
  /** The firmware's stop is latched: only queries go out until the operator homes it. */
  stopped: boolean;
  /**
   * The robot ignored `Emergency:Resume` at its last Home: its firmware has no software stop,
   * so the app's STOP cannot halt a move already running (Delta X 2 firmware before 2024).
   */
  stopIgnored: boolean;
  moving: boolean;
  motorsEnabled: boolean | null;
  absolute: boolean;
  motion: MotionParams;
  endEffector: EndEffectorState;
  inputs: IoPoint[];
  outputs: IoPoint[];
  flangeInputs?: IoPoint[];
  flangeOutputs?: IoPoint[];
  /** Elbot controller bank D0–D7, read from M12. */
  outputMode?: "pnp" | "npn" | null;
  /** Following a conveyor (`SYNC`): the belt velocity in robot coordinates, mm/s. */
  tracking?: Tracking | null;
  /** What the robot's drives report, on a robot whose firmware says (Elbot). */
  drives?: DriveState | null;
  /** Joint angles J1 to J6 in degrees of a six-joint arm (Elbot), worked out from the tool's pose. */
  joints?: number[] | null;
  /** The robot ended its last jog by itself, in its own word (an arm: `IK`, `LIMIT`). */
  jogEnded?: string | null;
  /** An arm: the tool's tip in the flange's frame, mm, that `position` is of. None: the flange. */
  tool?: [number, number, number] | null;
}

/** The drives of a robot that reports them (Elbot). */
export interface DriveState {
  statusWords?: (number | null)[];
  /** A drive faulted: every drive stopped; the operator clears it (`M208`), then homes. */
  fault: string | null;
  /** The robot's emergency-stop button is pressed. */
  estopPressed: boolean;
  /** Held by `Motion:Stop`: only `Motion:Resume` from the console continues it. */
  motionStop: boolean;
}

export interface Tracking {
  velocity: [number, number, number];
}

export type ConveyorMode = "unknown" | "output" | "position" | "velocity" | "input" | "manual";

export interface ConveyorState {
  mode: ConveyorMode;
  speed: number | null;
  position: number | null;
  running: boolean;
  /** Acceleration the app set with M315 A (mm/s²); null until it set one. */
  accel?: number | null;
}

export interface EncoderState {
  position: number | null;
  updatedAt: number | null;
  autoReportMs: number | null;
}

export interface SliderState {
  homed: HomeState;
  position: number | null;
  speed: number | null;
  accel: number | null;
  moving: boolean;
}

/** Exactly the part matching the device kind is non-null. */
export interface DeviceState {
  robot: RobotState | null;
  conveyor: ConveyorState | null;
  encoder: EncoderState | null;
  slider: SliderState | null;
  /** The signals of a PLC or an I/O module, as last read. */
  signals?: SignalsState;
  /** What a text device said by itself (a barcode, a weight). */
  text?: TextState;
}

export interface DeviceInfo {
  config: DeviceConfig;
  connection: ConnectionState;
  lastError: ApiError | null;
  identity: DeviceIdentity | null;
  queue: QueueInfo;
  state: DeviceState;
}

// ───────────── commands & log ─────────────

export type CommandOrigin =
  | { type: "manual" }
  | { type: "script"; program: ProgramId }
  | { type: "mcp" }
  | { type: "api" }
  | { type: "system" }
  /** An installed plugin the person at the computer let control the cell. */
  | { type: "plugin"; plugin: string };

export type CommandState = "queued" | "sent" | "done" | "failed" | "timedOut" | "cancelled";

export interface CommandRecord {
  id: CommandId;
  device: DeviceId;
  text: string;
  origin: CommandOrigin;
  state: CommandState;
  replies: string[];
  error: ApiError | null;
  queuedAt: number;
  sentAt: number | null;
  finishedAt: number | null;
}

export type LogDir = "tx" | "rx" | "info" | "error";

export interface LogLine {
  seq: number;
  ts: number;
  device: DeviceId | null;
  dir: LogDir;
  text: string;
  origin: CommandOrigin | null;
  command: CommandId | null;
}

export interface LogQuery {
  device?: DeviceId | null;
  afterSeq?: number | null;
  beforeSeq?: number | null;
  /** 0 or omitted = default (500). */
  limit?: number;
  contains?: string | null;
}

export interface LogPage {
  lines: LogLine[];
  hasMore: boolean;
}

// ───────────── typed device actions ─────────────

export type DeviceAction =
  | { type: "home" }
  | { type: "jog"; axis: Axis; distance: number; feed: number | null }
  /** A step at the TCP along or about the axes of a named work frame. */
  | { type: "frameJog"; frame: string; axis: Axis; distance: number; feed: number | null }
  /** A six-joint arm: a step in its tool's frame, from the tip (mm along X Y Z, degrees about W U V). */
  | { type: "toolJog"; axis: Axis; distance: number; feed: number | null }
  /** A six-joint arm: its joints to these angles (degrees), joint 1 first; null leaves one where it is. */
  | { type: "moveJoints"; joints: (number | null)[]; feed: number | null }
  | { type: "moveTo"; target: PositionTarget; relative: boolean; motion: MotionParams | null }
  | { type: "setMotion"; motion: MotionParams }
  | { type: "setEndEffector"; on: boolean; value: number | null }
  | { type: "selectEndEffector"; kind: EndEffectorKind }
  | { type: "setOutput"; index: number; analog: boolean; value: number }
  | { type: "setOutput16"; index: number; value: number }
  | { type: "setFlangeOutput"; index: number; on: boolean }
  | { type: "readInputs" }
  /** Write a signal of a PLC or an I/O module by its name. */
  | { type: "writeSignal"; name: string; value: number }
  | { type: "setMotors"; enabled: boolean }
  | { type: "queryPosition" }
  | { type: "conveyorSetMode"; mode: ConveyorMode }
  | { type: "conveyorRun"; speed: number }
  | { type: "conveyorMoveTo"; position: number; speed: number | null }
  | { type: "encoderRead" }
  | { type: "encoderReset" }
  | { type: "encoderAutoReport"; intervalMs: number }
  | { type: "sliderHome" }
  | { type: "sliderMoveTo"; position: number; speed: number | null; accel: number | null }
  | { type: "sliderRelease" };

export interface ActionOutcome {
  commands: CommandRecord[];
  device: DeviceInfo;
}

export interface JogHoldRequest {
  device: DeviceId;
  axis: Axis;
  /** +1 or -1 */
  direction: number;
  feed: number | null;
  /** A six-joint arm's joint (1 to 6) to turn instead of moving along `axis`; feed in degrees/s. */
  joint?: number | null;
  /** A six-joint arm: along or about the tool's own axes, from its tip, instead of the robot's. */
  toolFrame?: boolean;
}

export interface JogLease {
  id: number;
  device: DeviceId;
  heartbeatMs: number;
  maxMs: number;
}

/** Start moving a robot after a target the caller keeps moving (the mouse). */
export interface FollowRequest {
  device: DeviceId;
  /** Top speed (mm/s); null = the working speed. */
  feed: number | null;
}

/** Where a follow goes now (mm, absolute). Each one is also the heartbeat. */
export interface FollowTarget {
  x: number;
  y: number;
  z: number;
  /** The tool's direction to turn to, [W, U, V] in degrees, on a six-axis arm; absent: kept. */
  turn?: [number, number, number];
}

// ───────────── a phone tracked in space (stage 39) ─────────────

/** The link a phone opens: the code, and the phone page's address per door address. */
export interface PhoneLink {
  code: string;
  links: PhoneLinkUrl[];
}

export interface PhoneLinkUrl {
  /** The phone page with the door's address and the code. */
  url: string;
  /** The door's address it carries, e.g. `http://192.168.1.20:8787`. */
  door: string;
  /** The QR code of `url`, as an SVG picture. */
  qrSvg: string;
}

/** A phone asks to connect: its WebRTC offer. */
export interface PhoneOffer {
  id: number;
  sdp: string;
}

/** One picture of a phone's camera to find the phone in. */
export interface PhonePoseRequest {
  /** The phone's own id: which taught camera to use. */
  phone: string;
  /** A JPEG, in base64. */
  frame: string;
  /** The printed sheet's square (mm). */
  squareMm: number;
}

export type PhoneCameraUse = "taught" | "guessed";

/**
 * Where the phone was, in the sheet's frame: origin at the printed sheet's bottom-left
 * corner, X right, Y up the sheet, Z out of the paper (mm).
 */
export interface PhonePose {
  found: boolean;
  /** The camera's centre (mm). */
  position: [number, number, number] | null;
  /** Rows: the camera's axes (x right in the picture, y down, z where it looks) in the sheet's frame. */
  rotation: [[number, number, number], [number, number, number], [number, number, number]] | null;
  rmsPx: number | null;
  corners: number;
  squares: number;
  camera: PhoneCameraUse;
  width: number;
  height: number;
  ms: number;
  why: string | null;
}

export interface PhoneCameraTeach {
  phone: string;
  label: string;
  /** JPEGs in base64, all the same size. */
  frames: string[];
  squareMm: number;
}

/** A phone's camera, taught: one per phone and picture size. */
export interface PhoneCamera {
  phone: string;
  label: string;
  width: number;
  height: number;
  focal: number;
  centre: [number, number];
  k1: number;
  k2: number;
  rmsPx: number;
  pictures: number;
  taughtAt: number;
}

// ───────────── cell ─────────────

export type CellMode = "ready" | "autoRunning" | "stopping" | "faulted" | "recovering";

export interface CellFault {
  code: ErrorCode;
  message: string;
  device: DeviceId | null;
  program: ProgramId | null;
  at: number;
}

/** `estopPressed`, `estopUnreadable`: the emergency-stop signal; `lineSetupUnreadable`: nobody
 *  can tell which signal it is; `projectOpening`: it is not watched yet. */
export type InterlockReason = "estopPressed" | "estopUnreadable" | "lineSetupUnreadable" | "projectOpening";

export interface CellInterlock {
  reason: InterlockReason;
  /** The whole story, in English. */
  message: string;
  /** The device the emergency-stop signal is wired to. */
  device?: DeviceId | null;
}

export interface CellState {
  mode: CellMode;
  fault: CellFault | null;
  quarantined: DeviceId[];
  running: ProgramId[];
  /** While set nothing may move, from any door: only questions and STOP work. */
  interlock?: CellInterlock | null;
}

// ───────────── GScript ─────────────

export type Severity = "error" | "warning" | "info";

export interface Diagnostic {
  code: string;
  severity: Severity;
  /** 1-based */
  line: number;
  /** 1-based */
  column: number;
  endColumn: number | null;
  message: string;
}

export interface ValidateResult {
  ok: boolean;
  diagnostics: Diagnostic[];
}

// ── dry runs (a program played on a simulated twin of the cell) ──

export interface DryRunRequest {
  /** A saved program's id, or `source`. */
  program?: ProgramId | null;
  source?: string | null;
  device?: DeviceId | null;
  /** Simulated seconds allowed (default 300, at most 3600). */
  maxSeconds?: number | null;
  /** Missing: as the real robots are; true: all homed at home; false: none homed. */
  homed?: boolean | null;
  path?: boolean;
  /** With `path`: at most this many points per robot (default 300, at most 3000). */
  pathPoints?: number | null;
  /** Temporary axial tool on the simulated Elbot twin, starting at home (mm). */
  previewToolLength?: number | null;
}

export type DryRunVerdict = "completed" | "failed" | "faulted" | "invalid" | "timeLimit" | "tooSlow";
export type DryRunObstacle = "table" | "keepOut" | "binWall" | "binFloor";

export type { DryRunPoint } from "../../shared/robot3d/types";

export interface DryRunRobot {
  start: DryRunPoint;
  end: DryRunPoint;
  min: DryRunPoint;
  max: DryRunPoint;
  travelMm: number;
  /** Delta X 2 and 3. */
  toolOn?: number;
  /** Delta X S. */
  outputsOn?: number;
  movingMs: number;
  homedAtStart: boolean;
  path?: DryRunPoint[];
}

export interface DryRunDevice {
  id: DeviceId;
  name: string;
  profile: string;
  simulated: boolean;
  linesSent: number;
  robot?: DryRunRobot;
}

export interface DryRunCollision {
  device: DeviceId;
  with: DryRunObstacle;
  name?: string;
  line?: number;
  at: DryRunPoint;
  depthMm: number;
  times: number;
}

export interface DryRunReport {
  verdict: DryRunVerdict;
  error?: { code: string; message: string; line?: number };
  line?: number;
  simulatedMs: number;
  realMs: number;
  devices: DryRunDevice[];
  collisions?: DryRunCollision[];
  output: { level: OutputLevel; line?: number; text: string }[];
  outputOmitted?: number;
  variables: { name: string; before?: VarValue; after: VarValue }[];
  variablesOmitted?: number;
  problems?: string[];
  diagnostics?: Diagnostic[];
  notes?: string[];
}

export type ReferenceCategory = "keyword" | "primitive" | "function" | "deviceCommand";

export interface ReferenceItem {
  name: string;
  category: ReferenceCategory;
  signature: string;
  summary: string;
  /** The summary in Vietnamese: every entry of the language has one, device commands none. */
  summaryVi?: string;
  example: string | null;
  profile: string | null;
}

export type WorkerState =
  | "idle"
  | "validating"
  | "running"
  | "waitingForDevice"
  | "waitingForTimer"
  | "waitingForCondition"
  | "stopping"
  | "completed"
  | "failed"
  | "faulted";

export interface WorkerInfo {
  program: ProgramId;
  state: WorkerState;
  line: number | null;
  revision: number | null;
  startedAt: number | null;
  finishedAt: number | null;
  error: Diagnostic | null;
}

export interface RunOptions {
  defaultDevice?: DeviceId | null;
  fromLine?: number | null;
}

export type OutputLevel = "print" | "info" | "warning" | "error";

export interface WorkerOutput {
  program: ProgramId;
  ts: number;
  level: OutputLevel;
  line: number | null;
  text: string;
}

export interface ProgramMeta {
  /** File-safe slug, unique in the project and stable: `pick-place`. */
  id: ProgramId;
  /** The name as the user typed it, in any language: `Pick & Place`, `Gắp thả`. */
  name: string;
  file: string;
  defaultDevice: DeviceId | null;
  /** Place in the start list of Run project (1 first); absent: not started by it. */
  startOrder?: number;
  /** The real devices a person checked it on, as it is now; absent: none. */
  checkedOn?: DeviceId[];
  revision: number;
  updatedAt: number;
}

export interface ProgramDoc {
  meta: ProgramMeta;
  source: string;
}

// ───────────── variables ─────────────

export interface Point2 {
  x: number;
  y: number;
}

/** A tool of an arm, by name: its tip in the flange's frame (mm) and its mass (kg, written down only). */
export type { NamedTool } from "../../shared/robot3d/types";

/**
 * A work frame, taught by three points of the tool's tip in the robot's coordinates (mm): its
 * origin, a point along its X axis, a point in its XY plane on the side of its +Y.
 */
export type { WorkFrame } from "../../shared/robot3d/types";

export interface Point3 {
  x: number;
  y: number;
  z: number;
  /** How the tool was turned (degrees), on a point taught on an arm. */
  w?: number;
  u?: number;
  v?: number;
}

export type VarValue =
  | { type: "null" }
  | { type: "number"; value: number }
  | { type: "text"; value: string }
  | { type: "bool"; value: boolean }
  | { type: "point2"; value: Point2 }
  | { type: "point3"; value: Point3 }
  | { type: "matrix"; value: number[][] }
  | { type: "list"; value: VarValue[] }
  | { type: "map"; value: Record<string, VarValue> };

export interface VarEntry {
  name: string;
  value: VarValue;
  persistent: boolean;
  updatedAt: number;
  /** The robot a point was taught with: its numbers are a place in that robot's coordinates only. Absent = not known. */
  taughtBy?: DeviceId | null;
}

// ───────────── project ─────────────

export interface ProjectInfo {
  name: string;
  path: string;
  isDefault: boolean;
  createdAt: number;
  updatedAt: number;
}

export interface RecentProject {
  name: string;
  path: string;
  openedAt: number;
  missing: boolean;
}

// ───────────── operator screen ─────────────

/** What the operator screen of a project shows, chosen by the engineer (`operator.json`). */
export interface OperatorSetup {
  /** Heading of the screen; empty: the project's name. */
  title: string;
  /** What the cell can make; empty: Run starts the project's start list. */
  products: OperatorProduct[];
  /** Id of the product chosen now. */
  product: string | null;
  /** Variables shown read-only, in order. */
  values: OperatorValue[];
  /** Number variables the operator may change, within limits. */
  inputs: OperatorInput[];
  /** Vision job whose picture is shown. */
  camera: string | null;
  /** Open the operator screen when the app starts with this project. */
  openAtStart: boolean;
  /** Leaving the screen asks for a PIN (the PIN itself never reaches the UI). */
  hasPin: boolean;
  /** Goes up with every change; a save sends the one it started from and is refused when someone else saved meanwhile. */
  revision?: number;
}

export interface OperatorProduct {
  /** Given by the core when empty. */
  id: string;
  name: string;
  programs: ProgramId[];
  /** What a code on the part or the tray, or a PLC, gives for this product (`selectProduct`); empty: none. */
  code: string;
  /** The Vision job each role names for this product: `detect("Top camera")` gets the chosen product's job. */
  jobs: ProductJob[];
}

/** A role the programs ask for, and the Vision job (its id) it is for one product. */
export interface ProductJob {
  role: string;
  job: string;
}

export interface OperatorValue {
  var: string;
  label: string;
  unit: string;
}

export interface OperatorInput {
  var: string;
  label: string;
  unit: string;
  min: number;
  max: number;
  /** Whole steps from `min`; null: any value. */
  step: number | null;
}

// ───────────── production ─────────────

/** Where a command to run or stop the cell came from. */
export type Door = "operator" | "app" | "ai" | "remote" | "system" | "plc" | "button" | "plugin";

/** How a run ended. `halted`: STOP; `failed`: a script error; `interrupted`: the project
 * or the app was closed while it ran. */
export type RunEnd = "finished" | "stopped" | "halted" | "failed" | "fault" | "interrupted" | "changeover";

/** What the project counts and when its shifts start (`production.json`). */
export interface ProductionSetup {
  /** The number variable the programs raise for every part (without `#`); null: no count. */
  countVar: string | null;
  /** Shift starts in minutes after midnight, in order; empty: no shifts. */
  shifts: number[];
}

/** One Run of the cell (Run on the operator screen, or Run project). */
export interface ProductionRun {
  id: number;
  /** Id of the product made; null: the project's start list. */
  product: string | null;
  /** The product's name when the run started; empty without a product. */
  name: string;
  programs: ProgramId[];
  /** Who started it. */
  door: Door;
  startedAt: number;
  /** null while it runs. */
  endedAt: number | null;
  end: RunEnd | null;
  /** Who stopped it, when someone did and the core knows who. */
  endedBy: Door | null;
  /** Parts counted over the whole run; null: nothing was counted then. */
  count: number | null;
  /** The part of `count` made inside the report's period. */
  countInRange: number | null;
  /** Why it ended in `failed` or `fault`. */
  message: string | null;
  /** Parts its programs wrote down (`logPart`), and how many of them failed. */
  parts: number;
  failed: number;
  /** What the practice world saw, for a run on the simulators (so far, while it runs). */
  practice?: PracticeTally | null;
}

/**
 * What the practice world saw during a run on the simulators: the parts the simulated tools
 * truly took, the switches that took nothing, the parts let go, and how far from a part's
 * centre the tool was on average. A set-up mistake shows as a number here.
 */
export interface PracticeTally {
  taken: number;
  missed: number;
  putDown: number;
  /** Mean distance from the tool to the centre of each part taken, mm; absent: none taken. */
  offsetMm?: number | null;
}

/** One part a program wrote down with `logPart` during a run. */
export interface ProductionPart {
  at: number;
  run: number;
  /** The Vision job that found it, by name. */
  job: string;
  /** Its kind (the part's name in the job). */
  label: string;
  /** null: its kind has no checks. */
  pass: boolean | null;
  /** The checks it failed, by name. */
  failed?: string[];
  /** A printed code read: its kind and what it says. */
  code?: string;
  text?: string;
  /** Each value its checks measured, with the check's limits. */
  values?: PartValue[];
  x?: number;
  y?: number;
  /** The picture of a failed part, relative to the project folder. */
  picture?: string;
}

export interface PartValue {
  name: string;
  value: number;
  min?: number;
  max?: number;
}

/** The parts written down in a period. */
export interface ProductionQuality {
  parts: number;
  passed: number;
  failed: number;
  codes: number;
  /** Each failed check and how many parts failed it, most first. */
  reasons: RejectReason[];
  /** One line per job, kind and check. */
  stats: MeasureStat[];
}

export interface RejectReason {
  job: string;
  label: string;
  check: string;
  count: number;
}

/** The spread of one value over the parts of a period. */
export interface MeasureStat {
  job: string;
  label: string;
  check: string;
  count: number;
  mean: number;
  /** Standard deviation of the sample. */
  spread: number;
  min: number;
  max: number;
  low: number | null;
  high: number | null;
  /** Distance from the mean to the nearer limit in three spreads; null without a limit or spread. */
  cpk: number | null;
  /** The latest values, oldest first (at most 200). */
  recent: number[];
}

export interface ProductionFault {
  at: number;
  /** An ErrorCode (`timeout`, `disconnected`, …). */
  code: string;
  message: string;
  device: DeviceId | null;
  program: ProgramId | null;
  /** The run it stopped. */
  run: number | null;
  /** null: not reset yet. */
  resetAt: number | null;
}

/** Totals of a period, for one product or for everything. */
export interface ProductionTotal {
  product: string | null;
  name: string;
  runs: number;
  /** Time programs ran inside the period, ms. */
  runMs: number;
  /** null: nothing was counted. */
  count: number | null;
  faults: number;
  /** From those faults to their reset (to now for one not reset), ms. */
  faultMs: number;
}

/** What the cell did between `from` (included) and `to` (excluded). */
export interface ProductionReport {
  from: number;
  to: number;
  total: ProductionTotal;
  /** One line per product made in the period. */
  products: ProductionTotal[];
  /** Newest first. */
  runs: ProductionRun[];
  /** Newest first. */
  faults: ProductionFault[];
  /** A table was cut to its newest entries; the totals count everything. */
  truncated: boolean;
  /** The parts programs wrote down in the period. */
  quality: ProductionQuality;
  /** Those parts, newest first. */
  parts: ProductionPart[];
  /** What plugins allowed to control the cell did in the period, newest first. */
  pluginCommands?: PluginCommand[];
}

/** One command a plugin gave the cell (`devices.control`), from the journal. */
export interface PluginCommand {
  at: number;
  /** The plugin's id, and its English name then. */
  plugin: string;
  name: string;
  /** `robot0 home`, `run program pick`. */
  what: string;
  /** Why it was refused or failed; absent when it was done. */
  error?: string;
}

export type ProductionTable = "runs" | "faults" | "parts";

// ───────────── vision ─────────────
// All image coordinates are pixels of the raw camera image (origin top-left, u right,
// v down). A job and a calibration record the image size they were made at.

export type CameraKind = "usb" | "simulated" | "file" | "folder" | "industrial" | "network";

export interface CameraInfo {
  /** `usb:<name>`, `sim`, `file:<path>`, `folder:<path>`, `gige:<serial>`, `u3v:<serial>`. */
  id: string;
  name: string;
  kind: CameraKind;
  /** An industrial camera's address: its IPv4 address (GigE), or `USB`. */
  address?: string;
  /**
   * A GigE camera whose address is outside the network of the computer's card that found it:
   * that network (`192.168.1.10/24`). It cannot be opened until it gets an address there.
   */
  offNetwork?: string;
  /** The exposure an industrial camera takes, µs [min, max]; known once it has been opened. */
  exposureRange?: [number, number];
  /** The gain it takes, in its own unit [min, max]; as `exposureRange`. */
  gainRange?: [number, number];
  /** Not found now: listed only because a job uses it (unplugged, or another camera in its place). */
  missing?: boolean;
  /** A folder of pictures: the one it shows now. */
  folder?: FolderPlace;
}

/** The picture a folder camera shows now. */
export interface FolderPlace {
  /** Its place among the folder's pictures, from 0. */
  at: number;
  /** How many pictures the folder holds (png, jpg, jpeg, bmp). */
  count: number;
  /** Its file name; empty when the folder holds none. */
  name: string;
}

/**
 * What the app sets on an industrial camera each time it opens it. `null` leaves the camera's
 * own value. Automatic exposure and gain are turned off for a value given.
 */
export interface CameraSettings {
  camera: string;
  /** Exposure time, µs. */
  exposureUs: number | null;
  /** Gain, in the camera's unit (dB on most cameras). */
  gain: number | null;
  /**
   * Each picture merged from three exposures (a quarter, the one set, four times it), for
   * scenes with burnt-out and dark areas. Needs an exposure on an industrial camera.
   */
  hdr?: boolean;
  /** A practice camera: where it truly hangs in the practice hall. Absent: over the hall's origin, unturned. */
  simPlace?: SimPlace | null;
  /** The practice table or belt: which of the project's practice parts it carries. Absent: the parts built into the app. */
  simParts?: PracticeLayout | null;
  /** The practice belt: its speed, mm/s, while its job names no encoder. Absent: 30. */
  simSpeed?: number | null;
}

/** A practice part made from a 3D file the user uploaded; its file is `objects/<id>.glb` in the project. */
export interface PracticePart {
  id: string;
  name: string;
  /** Length (along its direction), width and height, mm. */
  size: [number, number, number];
  triangles: number;
  /** The file has a texture. */
  textured: boolean;
  /** Why the part cannot be drawn now (its file is missing or damaged). */
  problem?: string | null;
}

/** One practice part on a practice ground, and how many of it come in each round. */
export interface PracticeShare {
  part: string;
  /** 1 to 20. */
  share: number;
}

/** What a practice ground carries instead of the parts built into the app. */
export interface PracticeLayout {
  parts: PracticeShare[];
  /** The belt: belt run from one part to the next, mm (10 to 2000). */
  spacingMm: number;
  /** Each part lies turned at random. */
  turned: boolean;
  /** The table: how many parts lie on it (1 to 40). */
  count: number;
}

/** What the simulated robots did to the practice parts since they were laid out. */
export interface PracticeWorld {
  feeder?: [number, number, number][];
  taken: number;
  /** A tool switched on and took nothing (beside every part, or too high above one). */
  missed: number;
  putDown: number;
  /** The latest tool switches, oldest first. */
  events: PracticeEvent[];
  /** What each simulated robot holds now. */
  holding: PracticeHeld[];
  /** The simulated robots whose tools the world plays now (connected, with a practice table or belt in the hall): their grips are what `holding` says. */
  robots: string[];
}

export type PracticeEventKind = "taken" | "missed" | "putDown";

export interface PracticeEvent {
  robot: string;
  kind: PracticeEventKind;
  /** Where the tool was, in that robot's own coordinates, mm. */
  x: number;
  y: number;
  atMs: number;
  part?: string;
  /** Taken: from the part's centre. Missed: from the nearest part. mm. */
  offMm?: number;
  tooHigh?: boolean;
}

export interface PracticeHeld {
  robot: string;
  part: string;
  color: [number, number, number];
}

/** One pair "this pixel is this robot position". */
export interface CalibrationPoint {
  image: [number, number];
  /** Robot X, Y in mm. */
  robot: [number, number];
  /** A check point is not used for the fit: it only measures the error. */
  check: boolean;
  /** A mark that rode the belt from the camera to the robot: belt mm when the picture was taken… */
  beltImage?: number | null;
  /** …and when the robot touched it (`robot` is where it was then). */
  beltRobot?: number | null;
}

/** One belt mark touched a second time after the belt carried it further. */
export interface TouchAgain {
  /** Index in `points` of the mark. */
  point: number;
  /** Where it was the second time, robot mm. */
  robot: [number, number];
  /** Belt mm then. */
  belt: number;
}

/** `board`: a chessboard maps the camera onto the table (lens included), 2+ points place it. */
export type FitKind = "similarity" | "affine" | "homography" | "board";

export interface CalibrationFit {
  kind: FitKind;
  /** Row-major 3×3, pixels to mm. */
  matrix: number[][];
  rmsMm: number;
  maxMm: number;
  /** Error of every point, same order as the points, mm. */
  residualsMm: number[];
  /** Largest error among the check points; null without check points. */
  checkMaxMm: number | null;
  mmPerPx: number;
  /** Lens `[k1, k2]` the board measured; null without a board. */
  lens: [number, number] | null;
  /** Robot mm per board mm; far from 1: wrong square size or the print was scaled. */
  boardScale: number | null;
  /** Marks that rode the belt: robot mm per belt mm, the way the belt carries parts. With a tool along the belt: its direction (unit). */
  belt?: [number, number] | null;
  /** With a tool laid along the belt: what its placements measured. */
  tool?: ToolFit | null;
}

/**
 * A straight tool with 4 marks P1 … P4 laid on the still belt along its run: P1, P2 under the
 * camera (clicked), P3, P4 where the robot reaches (touched). Needs the chessboard.
 */
export interface ToolCalibration {
  /** Gaps P1–P2, P2–P3, P3–P4, mm. */
  gapsMm: [number, number, number];
  placements: ToolPlacement[];
}

export interface ToolPlacement {
  /** P1 then P2 clicked on a picture, raw-image pixels; fills in order. */
  image: [number, number][];
  /** P3 then P4 touched with the robot, robot mm; fills in order. */
  robot: [number, number][];
  /** Only measures, not used for the fit. */
  check: boolean;
}

export interface ToolFit {
  /** The belt's direction in robot coordinates (unit), from P3 → P4; [0, 0] while no placement is complete. */
  direction: [number, number];
  /** One per placement; null fields for one not complete. */
  placements: ToolPlacementFit[];
}

export interface ToolPlacementFit {
  /** P3–P4 as touched, mm. */
  touchedMm: number | null;
  /** P1–P2 as the camera sees them on the board, mm. */
  seenMm: number | null;
  /** Turn of this placement's line from the belt direction, degrees. */
  turnDeg: number | null;
  /** Largest error of P1, P2 after the fit, mm. */
  errorMm: number | null;
}

/**
 * A printed chessboard: `cols` × `rows` inner corners (where four squares meet). To find
 * one, both may be 0: the corners are then counted in the picture, and the board found
 * says how many there are.
 */
export interface BoardSpec {
  cols: number;
  rows: number;
  /** Side of one square as printed, mm. */
  squareMm: number;
}

/** The camera mapped onto the table by one picture of a chessboard lying on it. */
export interface BoardCalibration {
  spec: BoardSpec;
  imageSize: [number, number];
  /** Inner corners, row by row, pixels. */
  corners: [number, number][];
  /** Radial lens distortion `[k1, k2]`. */
  lens: [number, number];
  /** Ideal (undistorted) pixels → board mm. */
  matrix: number[][];
  rmsMm: number;
  maxMm: number;
  mmPerPx: number;
  /** Share of the picture diagonal the board spans. */
  coverage: number;
  /** Markers read on a Delta X calibration sheet (ChArUco); 0 on a plain chessboard. */
  markers?: number;
}

/** The camera → robot mapping of one camera, shared by every job on it. */
export interface Calibration {
  points: CalibrationPoint[];
  /** Only matters with exactly 2 points. False: the camera looks down at the table. */
  mirrored: boolean;
  robot: DeviceId | null;
  imageSize: [number, number] | null;
  /** With a chessboard, `points` are only the 2+ marks that place the table. */
  board: BoardCalibration | null;
  /** Marks that rode the belt: one touched again further along. */
  again?: TouchAgain | null;
  /** A tool with 4 marks laid along the still belt (needs `board`). */
  tool?: ToolCalibration | null;
  /** Worked out by the core; null with fewer than 2 fit points. */
  fit: CalibrationFit | null;
  updatedMs: number | null;
  /**
   * The camera rides on the robot, looking down: where the robot stood (X, Y, Z, mm) for the
   * calibration's picture. Pictures are taken at that Z; parts move with the robot. Absent: a
   * fixed camera.
   */
  onArm?: [number, number, number] | null;
  /** Goes up with every change; a save sends the one it started from and is refused when someone else saved meanwhile. */
  revision?: number;
}

export interface CameraSetup {
  camera: string;
  calibration: Calibration;
}

/** How a part is told apart from the background. Hue in degrees, the rest 0–1. */
export type Finder =
  | { kind: "color"; hue: number; hueTolerance: number; saturationMin: number; valueMin: number }
  | { kind: "brightness"; brighter: boolean; threshold: number }
  /** Found by its outline (`VisionPart.model`), turned any way; `minScore` (0–1): the share of the
   *  outline that must be seen. */
  | { kind: "shape"; minScore: number }
  /** A printed code of one of `kinds`, read with its text, turned any way. Size and tolerance are not used. */
  | { kind: "code"; kinds: CodeKind[] }
  /** A printed line of text (`VisionPart.font`) that reads in `format`: `9` a digit, `A` a letter,
   *  `*` any character, `\x` the character x, anything else itself; empty: any line of taught
   *  characters. `minScore` (0–1): how much each character must look like its taught one. */
  | { kind: "text"; format: string; minScore: number }
  /** Found by the job's external detector: the objects it reports with this type (its class number). */
  | { kind: "external"; type: number }
  /** On top of the pile in a bin, by the size of its top (`sizeMm`, `tolerance`): a job with a `bin`. */
  | { kind: "top" };

/** The printed codes a job can read. `ean13` also reads UPC-A codes when `upcA` is not asked for. */
export type CodeKind = "qr" | "dataMatrix" | "code128" | "ean13" | "upcA" | "code39";

export type PartShape = "any" | "circle" | "marked";

export interface VisionPart {
  /** Number programs see as `Type`. */
  id: number;
  name: string;
  /** Outline colour, `#rrggbb`. */
  color: string;
  finder: Finder;
  shape: PartShape;
  /** Short and long side, pixels of the image the job was taught on. */
  width: number;
  length: number;
  /** Allowed difference in size, 0.3 = ±30 %. */
  tolerance: number;
  /** Short and long side in mm when taught on a calibrated camera: sizes are compared in mm. */
  sizeMm: [number, number] | null;
  /**
   * Where the sample was when the part was taught. On a calibrated camera the core measures
   * the size in mm there. Missing on parts taught before this was kept: they stay in pixels.
   */
  taughtAt?: TaughtAt | null;
  enabled: boolean;
  /** The outline of a part found by its shape. */
  model?: ShapeModel | null;
  /** What is checked on every part of this kind found: each then passes or fails. */
  checks?: PartCheck[];
  /** The characters taught for a part found as text. */
  font?: TextFont | null;
  /** Kinds that look alike, all found as this part, told apart by examples named on the picture. */
  kinds?: PartKinds | null;
}

/** The kinds a part is sorted into, learned in the app from named examples. */
export interface PartKinds {
  names: string[];
  samples: KindSample[];
  /** Null until trained after the last change: parts then get no kind. */
  trained?: KindModel | null;
  /** The share of the nearest examples that must agree, 0.5–1; below it the part is unclear. */
  minAgree: number;
}

export interface KindSample {
  kind: string;
  features: number[];
}

export interface KindModel {
  mean: number[];
  scale: number[];
  usual: number;
  /** The share of the examples the others put in another kind, each left out in turn. */
  error: number;
  samples: number;
  trainedMs: number;
}

/** The characters a text part knows. */
export interface TextFont {
  /** Height of a line of capitals, pixels of the image the job was taught on. */
  height: number;
  /** The ink is darker than the label. */
  dark: boolean;
  glyphs: TextGlyph[];
}

/** One character's picture: 12 × 16 cells row by row, each a darkness 0–f. */
export interface TextGlyph {
  ch: string;
  cells: string;
}

/** One thing checked on every part of a kind. Positions are pixels of the part's sample. */
export interface PartCheck {
  /** Unique among the part's checks, never reused. */
  id: number;
  /** Shown on the picture and to programs (`#VisionLists.<list>.<n>.Checks.<name>`). */
  name: string;
  kind: CheckKind;
  /** Smallest and largest value that passes; null: no limit on that side. */
  min: number | null;
  max: number | null;
  enabled: boolean;
}

/** What a check measures: mm on a calibrated camera, else frame pixels. */
export type CheckKind =
  /** The short or long side of a part found by colour or brightness. */
  | { type: "width" }
  | { type: "length" }
  /** From the first to the last edge along a line across the part, sample pixels. */
  | { type: "distance"; from: [number, number]; to: [number, number] }
  /** The diameter of a round hole or boss in an area; its centre within `maxOffset` of where it is on the sample. */
  | { type: "circle"; area: VisionRegion; maxOffset: number | null }
  /** How much an area looks like it does on the good sample, 0–100 %. */
  | { type: "present"; area: VisionRegion }
  /** Spots that differ from the good sample: the largest, mm² (px² uncalibrated). */
  | { type: "compare"; area: VisionRegion | null; threshold: number }
  /** Spots outside how good parts vary, learned from good parts: a pixel counts when further from their mean than `tolerance` times their spread. */
  | { type: "learned"; area: VisionRegion | null; tolerance: number; look: LearnedLook | null };

/** How good parts look, learned one at a time: the mean and spread at each sample pixel (grey PNGs, base64). */
export interface LearnedLook {
  /** How many good parts were learned. */
  parts: number;
  mean: string;
  /** A quarter of a grey level a step. */
  spread: string;
}

export type CheckUnit = "mm" | "px" | "percent" | "mm2" | "px2";
export type CheckFail = "low" | "high" | "notFound" | "moved" | "notLearned";

/** The outcome of one check on one part. */
export interface CheckResult {
  check: number;
  name: string;
  /** null when nothing could be measured (`fail` is then notFound). */
  value: number | null;
  unit: CheckUnit;
  fail: CheckFail | null;
  /** What to draw, frame pixels: a distance's two edges, a circle's centre, an area's corners. */
  points?: [number, number][];
  /** Radius of a circle found, frame pixels. */
  radius?: number | null;
  /** Spots that differ, frame pixels: [u, v, radius], largest first. */
  spots?: [number, number, number][];
}

/** The outline a part found by its shape was taught with. Sample pixels unless said. */
export interface ShapeModel {
  /** The sample, a grey PNG, base64. */
  sample: string;
  /** Size of one sample pixel in pixels of the job's image. */
  pixel: number;
  /** The box drawn: only edges inside it are the outline. */
  area: VisionRegion;
  /** Areas whose edges are left out. */
  ignore?: VisionRegion[];
  /** Edges weaker than this (grey levels across the edge) are not the outline. */
  contrast: number;
  centre: [number, number];
  /** Direction of the sample's long side, degrees. */
  angle: number;
  /** How many times in a turn it looks the same: 1, 2, 4, or 0 (round). */
  turns: number;
  /** Where the robot picks it, turned with each part found; absent: the middle of the box
   * (`centre`), always for a round part. */
  pick?: [number, number] | null;
}

/** The taught sample: centre in pixels of the job's image, direction of its long side (degrees). */
export interface TaughtAt {
  u: number;
  v: number;
  angle: number;
}

export interface VisionRegion {
  x: number;
  y: number;
  width: number;
  height: number;
}

export type PickOrder = "nearestRobot" | "byX" | "byY" | "largest" | "highest" | "firstToLeave";

export interface JobOutput {
  /** Programs read `#VisionLists.<list>`. */
  list: string;
  order: PickOrder;
  maxParts: number | null;
  /** Keep the picture of each failed part a program writes down (`logPart`) in a run. */
  keepFailed?: boolean;
}

export interface VisionJob {
  /** Empty when asking the core to create it. */
  id: string;
  name: string;
  camera: string | null;
  imageSize: [number, number] | null;
  region: VisionRegion | null;
  parts: VisionPart[];
  output: JobOutput;
  /** The parts ride on a conveyor: each picture lists only parts not listed before. */
  belt: Belt | null;
  /** Who finds the parts; absent = the app, by colour or brightness. One way per job. */
  detector?: Detector | null;
  /** How the parts are lit; absent = plain light. */
  light?: Light;
  /** The parts lie in a bin, seen by a depth camera; its parts are found on top of the pile. */
  bin?: BinPick | null;
  /** Cameras besides `camera` over other parts of the same area, each calibrated: a part two see is listed once. */
  moreCameras?: string[];
  /** Goes up with every change; a save sends the one it started from and is refused when someone else saved meanwhile. */
  revision?: number;
}

/** Picking from a bin with a depth camera, robot mm. */
export interface BinPick {
  /** The inside of the bin: its middle, size across (`width`) and along (`length`, in the direction `angle`). */
  x: number;
  y: number;
  width: number;
  length: number;
  angle: number;
  floorZ: number;
  /** The top of its walls. */
  topZ: number;
  /** Radius of what goes into the bin around the pick point, and how far it keeps from walls and higher parts. */
  toolRadius: number;
  clearance: number;
  /** A height difference this large separates two parts. */
  step: number;
  /** The most a part's top may be tilted from level for the tool to take it, degrees; null: any tilt. */
  maxTilt: number | null;
  /** The lens of a depth picture file. */
  lens: DepthLens | null;
  /** Points touched with the tool to calibrate the depth camera. */
  points: DepthPoint[];
  /** Where the camera sits on the robot, fitted from `points` (three or more) when saved. */
  fit: DepthFit | null;
}

export interface DepthLens {
  fx: number;
  fy: number;
  cx: number;
  cy: number;
  mmPerUnit: number;
}

export interface DepthPoint {
  /** The pixel it was seen at, and the camera point there, mm. */
  pixel: [number, number];
  camera: [number, number, number];
  /** The tool's position when it touched it, robot mm. */
  robot: [number, number, number];
}

export interface DepthFit {
  rotation: [[number, number, number], [number, number, number], [number, number, number]];
  translation: [number, number, number];
  rmsMm: number;
}

/** How the parts of a job are lit. */
export interface Light {
  /** Glossy parts: small burnt-out spots (reflections) are filled in before parts are looked for. */
  glare: boolean;
  /** Clear parts on a backlight: what a part found by colour or brightness encloses is part of it. */
  backlight: boolean;
}

/** A program outside the app that finds the parts: a small HTTP server (the Delta X Detector API). */
export type Detector = { kind: "external" } & ExternalDetector;

export interface ExternalDetector {
  /** Longest wait for the answer to one picture, ms. */
  timeoutMs: number;
  /** Objects less sure than this (0–1) are left out. */
  minConfidence: number;
  /** Wider pictures are scaled down before they are sent. */
  maxImageWidth?: number | null;
  /** Where it answers, `http://host:port` (a path may follow); absent = on this computer, at
   *  the port the app gives the command it starts. */
  url?: string | null;
  /** How the app starts the detector itself; absent = the operator starts it (or it runs on
   *  another computer, at `url`). */
  start?: DetectorStart | null;
  /** The finder of an installed plugin (its helper program), by plugin id: `url` and `start`
   *  are not used, and a part out of every robot's reach is left out. */
  plugin?: string | null;
}

/** `{host}` and `{port}` in `args` become the address the app listens on. */
export interface DetectorStart {
  command: string;
  args: string[];
  /** Relative to the project folder. */
  folder?: string | null;
  env?: Record<string, string>;
}

/** How the parts of a job move. */
export interface Belt {
  /** Belt velocity in robot coordinates, mm/s (X, Y). With an encoder only its direction counts. */
  velocity: [number, number];
  /** The encoder (device id) on this belt, reporting mm; null = the belt runs steadily at `velocity`. */
  encoder: DeviceId | null;
  /** Belt mm per encoder unit: 1, or −1 when it counts down while the belt runs along `velocity`. */
  encoderScale: number;
  /** With no encoder: the X Conveyor that runs this belt; the app follows it from the speeds it gives (M311, ramped at M315 A). */
  conveyor?: DeviceId | null;
  /** How long before the app gets a picture the camera took it, ms (a robot behind its parts by d mm at v mm/s needs d / v × 1000 more). */
  pictureDelayMs?: number;
  /** When the camera takes its pictures; absent = when a program asks. */
  pictures?: PictureTrigger;
  /** How wide the belt is, mm; absent = not set (drawn as wide as what it carries, with a margin). */
  width?: number | null;
  /** Where the belt lies in the drawing of the cell, set by hand; nothing but the drawing reads it. */
  drawn?: BeltDrawing | null;
  /** A sensor beside the belt (a light barrier): the app keeps where the belt was each time it switched (`waitSensor`, `addCarton`). */
  sensor?: BeltSensor | null;
}

/** Where a belt lies in the drawing of the cell, as someone put it there. A drawing only. */
export interface BeltDrawing {
  /** Moved sideways from where the app would draw it, mm: positive to the left of the way it runs. */
  shift: number;
  /** Where it starts and ends, mm along the way it runs, from the robot its velocity is given for; absent = as far as the app draws it. */
  from?: number | null;
  to?: number | null;
}

/** The sensor of a belt: `device.signal` (a PLC's `io0.Box`, a robot's `robot0.I2`); `falling`: it sees something when the signal goes to 0. */
export interface BeltSensor {
  signal: string;
  falling?: boolean;
  /** On a simulated device: the practice world plays the sensor, a light barrier that goes dark while a practice carton passes. */
  practice?: SensorPractice | null;
}

/** The practice cartons a simulated belt sensor sees: one every `everyMm` of belt travel, each `lengthMm` long. */
export interface SensorPractice {
  everyMm: number;
  lengthMm: number;
}

/**
 * When the camera of a job on a belt takes its pictures: when a program asks; every `mm` of
 * belt travel (at least once a second); or when the camera's input line `Line<line>` fires
 * (a sensor), its output line `Line<strobe>` on during the exposure. The practice belt has a
 * simulated sensor across the middle of its picture.
 */
export type PictureTrigger =
  | { kind: "asked" }
  | { kind: "travel"; mm: number }
  | { kind: "line"; line: number; falling?: boolean; strobe?: number | null };

export type Unclear = "tooBig" | "atEdge" | "covered" | "outOfReach" | "tilted" | "kind";

export interface FoundPart {
  part: number;
  name: string;
  /** Where it is picked and its sides, pixels of the frame: the middle of its box, or the
   * pick point taught with a part found by its shape. */
  u: number;
  v: number;
  /** The middle of its box (frame pixels) when it is picked elsewhere; absent: at u, v. */
  boxCentre?: [number, number] | null;
  width: number;
  length: number;
  /** Direction of the long side on screen, degrees counter-clockwise; null when round.
   * For a square, the direction of one of its sides. An axis in (−90, 90], except for a part
   * found by its shape: the way it faces, in (−period / 2, period / 2]. */
  angle: number | null;
  /** The angle repeats every this many degrees (360: front and back differ); absent: 180. */
  anglePeriod?: number | null;
  /** 0–1, how sure the finder is: how well the size or the outline fits, or what the
   * external detector or the text reader says; 1 for a code. */
  score: number;
  /** Set when it must not be picked. */
  unclear: Unclear | null;
  /** Robot coordinates, mm; null while the camera is not calibrated. */
  x: number | null;
  y: number | null;
  /** Robot Z of its top, mm: parts in a bin. */
  z?: number | null;
  /** How far its top is tilted from level, degrees: parts in a bin. */
  tilt?: number | null;
  /** The robot direction its tilted top faces (downhill), degrees from robot X: parts in a bin. */
  lean?: number | null;
  widthMm: number | null;
  lengthMm: number | null;
  angleRobot: number | null;
  /** `boxCentre` in robot coordinates, mm. */
  boxCentreMm?: [number, number] | null;
  /** Whether it passed every check of its kind; absent: nothing checked. */
  pass?: boolean | null;
  /** The outcome of each check, in the order of the part's checks. */
  checks?: CheckResult[];
  /** The text of a printed code read (a part found by a code finder). */
  text?: string | null;
  /** Which kind of code it is. */
  code?: CodeKind | null;
  /** The code's corners as read, frame pixels: top left, top right, bottom right, bottom left. */
  corners?: [[number, number], [number, number], [number, number], [number, number]] | null;
  /** The kind it was sorted into, and the share of the nearest examples that agreed. */
  kind?: string | null;
  kindScore?: number | null;
}

export interface FrameOptions {
  detect?: boolean;
  image?: boolean;
  /** Scale the returned picture down to this width; coordinates stay in frame pixels. */
  maxWidth?: number | null;
  /** Which of the job's cameras takes the picture (`moreCameras`); absent: its first one. */
  camera?: string | null;
}

export interface VisionFrame {
  job: string;
  camera: string;
  frameId: number;
  /** Size of the raw frame: the unit of every coordinate. */
  width: number;
  height: number;
  /** Base64 JPEG, maybe scaled down; empty when not asked for. */
  jpeg: string;
  found: FoundPart[];
  tookMs: number;
  /** 0–100, higher is sharper. */
  sharpness: number;
  /** Share of burnt-out pixels, percent. */
  clipped: number;
  calibrated: boolean;
  capturedMs: number;
  /** How far the job's belt had run when the picture was taken (belt mm); null without a belt or when not known. */
  belt?: number | null;
  /** Why nothing could be looked for (the external detector did not answer…); the picture is still shown. */
  problem?: string | null;
  /** Objects of the external detector no part takes, frame pixels; drawn greyed. */
  ignored?: IgnoredObject[];
}

/** Why an object of the external detector is not a found part. */
export type IgnoredWhy = "noPart" | "partOff" | "lowConfidence" | "outOfReach";

export interface IgnoredObject {
  /** The detector's object type. */
  type: number;
  label: string | null;
  confidence: number;
  u: number;
  v: number;
  width: number;
  length: number;
  angle: number | null;
  why: IgnoredWhy;
}

export interface TeachBox {
  x: number;
  y: number;
  width: number;
  height: number;
  /** How to find the part; absent: by its look when it stands out, else by its shape. */
  by?: TeachBy | null;
  /** For a part found by its shape: areas inside the box whose edges are not the part, frame pixels. */
  ignore?: VisionRegion[];
  /** For text: what the line in the box says. */
  text?: string | null;
  /** For text: the part whose characters the sample adds to; absent: a new part. */
  part?: number | null;
  /** For text: the way the line in the box reads on the picture; absent: left to right. */
  reads?: TextReads | null;
}

export type TeachBy = "look" | "shape" | "text";

/** The way a line of text reads on the picture: left to right, top to bottom, right to left, bottom to top. */
export type TextReads = "right" | "down" | "left" | "up";

export type TeachQuality = "good" | "fair" | "poor";

export interface TeachProposal {
  part: VisionPart;
  /** How many parts like the sample are on the picture. */
  found: number;
  quality: TeachQuality;
  /** For a part found by its shape: points of the outline taught, frame pixels. */
  edges?: [number, number][];
  /** The parts like the sample on that picture, the unclear ones too. Absent for a line of text. */
  like?: FoundPart[];
}

export interface Detection {
  job: string;
  list: string;
  frameId: number;
  capturedMs: number;
  parts: FoundPart[];
  /** Blobs left out because they are unclear. */
  unclear: number;
}

/** The belt velocity measured with the camera: parts followed over pictures in a row. */
/** The cell laid out in one robot's coordinates, worked out once by the core for every view
 * (the cell map, the 3D view). Read-only. */
export interface CellLayout {
  /** The robot whose coordinates these are; null with no robot in the project. */
  robot: string | null;
  /** The other robots that share a calibrated camera with it. */
  robots: PlacedRobot[];
  cameras: LayoutCamera[];
  belts: LayoutBelt[];
}

/** Where another robot stands: its origin and how far its X axis is turned, degrees. */
export interface PlacedRobot {
  id: string;
  x: number;
  y: number;
  turn: number;
}

/** What a calibrated camera sees, mm. */
export interface LayoutCamera {
  camera: string;
  /** The jobs that look through it, by name. */
  jobs: string[];
  /** The whole picture's border. */
  outline: [number, number][];
  /** The areas the jobs look in, when smaller than the picture. */
  regions: [number, number][][];
}

/** A belt: the way it runs and the strip it covers through the cell. */
export interface LayoutBelt {
  /** Its vision job, by name. */
  job: string;
  /** The list its parts or places go on. */
  list: string;
  /** It has a camera (else a program puts places on its list). */
  camera: boolean;
  /** The way the parts ride, a unit vector. */
  direction: [number, number];
  /** mm/s; null with an encoder. */
  speed: number | null;
  /** Its four corners. */
  band: [number, number][];
  /** Its width is the job's setting (else as wide as what it carries, with a margin). */
  widthSet: boolean;
  /** What the job sets of where it is drawn; `band` has it already. */
  drawn?: BeltDrawing | null;
  /** Where `drawn.from` and `drawn.to` are measured from: the origin of the robot the belt's velocity is given for. */
  origin: [number, number];
}

/** What one tracking table holds now, for drawing the cell: parts a camera saw on a belt, or
 * places a program put on a list (cartons a sensor saw). Read-only. */
export interface TrackedList {
  /** The vision job's name; null for a list a program made by hand (addObject). */
  job: string | null;
  list: string;
  /** The job looks with a camera: its rows are parts. Without one they are places. */
  camera: boolean;
  /** Which way the belt carries them, a unit vector in the robot's coordinates; zero when they lie still. */
  direction: [number, number];
  /** How fast the belt runs now, along robot X and Y, mm/s. */
  velocity: [number, number];
  /** Every row still in the table, picked ones too, oldest first. */
  objects: TrackedObject[];
}

/** One row of a tracking table, where it is now in the robot's coordinates. */
export interface TrackedObject {
  uid: number;
  /** The job's part number (Type in programs). */
  kind: number;
  label: string;
  x: number;
  y: number;
  z: number;
  /** Sides, mm; 0 when not known. */
  width: number;
  length: number;
  /** Direction of the long side, degrees counter-clockwise in robot coordinates. */
  angle: number;
  /** TENTATIVE, CONFIRMED, LOST, CLAIMED or PICKED (a place: filled). */
  state: string;
  /** Who holds it now (the owner of claimObject). */
  owner: string | null;
}

export interface BeltMeasurement {
  /** Along robot X and Y, mm/s. */
  velocity: [number, number];
  speed: number;
  /** How much the parts followed disagree, mm/s. */
  spread: number;
  tracks: number;
  pictures: number;
  seconds: number;
}

export interface VisionState {
  cameras: CameraInfo[];
  setups: CameraSetup[];
  jobs: VisionJob[];
  /** The practice cameras show a chessboard instead of parts. */
  practiceBoard: boolean;
  /** Exposure and gain of the industrial cameras, one entry per camera that has any. */
  cameraSettings: CameraSettings[];
  /** The external detectors of the jobs, and those the app runs. */
  external?: ExternalState;
  /** The project's practice parts made from 3D files. */
  practiceParts?: PracticePart[];
}

export interface ExternalState {
  /** One per job with an external detector, in the order of the jobs. */
  detectors: ExternalDetectorInfo[];
  /** The detectors the app starts itself (jobs with `detector.start`), one per job. */
  runs?: DetectorRun[];
}

/** A detector the app starts itself, for one job of the open project. */
export interface DetectorRun {
  /** Job id. */
  job: string;
  jobName: string;
  state: DetectorRunState;
  /** The command as it runs (`{host}`/`{port}` filled in). */
  commandLine: string;
  /** The folder it runs in. */
  folder: string;
  env?: Record<string, string>;
  pid: number | null;
  startedMs: number | null;
  /** Starts again after it ended on its own. */
  restarts: number;
  /** Why it does not run, or how it ended last. */
  problem: string | null;
  /** Last lines of its output (stdout and stderr), oldest first. */
  output: string[];
}

/** needsApproval: not allowed on this computer yet; restarting: it ended and starts again;
 *  stopped: by the operator; failed: could not start or ended too often. */
export type DetectorRunState = "needsApproval" | "running" | "restarting" | "stopped" | "failed";

/** The external detector of one job, as the app last heard from it. */
export interface ExternalDetectorInfo {
  /** Job id and name. */
  job: string;
  jobName: string;
  /** Where the app asks it; null = nowhere yet (no address, no command). */
  url: string | null;
  /** It answered the last time the app asked (`/info` or a picture). */
  ready: boolean;
  /** The name from its `/info`. */
  name: string | null;
  sent: number;
  answered: number;
  /** No answer in time, an error, a broken answer. */
  failed: number;
  lastMs: number | null;
  /** Types it reported or listed, with their labels. */
  classes: { type: number; label: string | null }[];
  problem: string | null;
}

// ───────────── line connection ─────────────

/** Where a signal lives in a Modbus device. Coils and holding registers can be written. */
export type SignalArea = "coil" | "discreteInput" | "holdingRegister" | "inputRegister";

/** How the words of a register signal are read. Bit areas are always `bit`. */
export type SignalData = "bit" | "u16" | "i16" | "u32" | "i32" | "f32";

/** One named signal. Programs read it as `#io0.Name` and write it with `io0 Name=value`. */
export interface SignalDef {
  /** A letter, then letters, digits and `_`; unique in the device, case ignored. */
  name: string;
  area: SignalArea;
  /** Address on the wire, from 0 (register 40001 of a PLC manual is holding register 0). */
  address: number;
  data: SignalData;
  /** The value programs see is the raw value times this (0.1 for tenths). */
  scale?: number;
}

export interface SignalTable {
  /** How often every signal is read, in ms (20 – 10 000). */
  pollMs: number;
  /** 32-bit values have their low word first. */
  lowWordFirst: boolean;
  signals: SignalDef[];
}

/** Signals by name. A signal that was not read yet is missing. */
export interface SignalsState {
  values: Record<string, number>;
}

export interface TextState {
  line: string | null;
  /** Lines received by themselves in this connection. */
  count: number;
  at: number | null;
}

/** Buttons and the emergency-stop signal of the cell, kept with the project. A signal is
 *  `<device>.<name>`: `io0.Start`, or a digital input of a robot, `robot0.I2`. */
export interface LineSetup {
  /** Runs the cell when it goes from 0 to 1. */
  start: string | null;
  /** Stops the cell when it goes from 0 to 1. */
  stop: string | null;
  /** Watched all the time: pressed stops and faults the cell; pressed or unreadable locks it. */
  estop: string | null;
  /** The emergency-stop signal is 1 while everything is fine (normally closed contact). */
  estopOkHigh: boolean;
}

export interface LineInput {
  signal: string;
  /** `null`: not readable. */
  value: number | null;
  /** Why it cannot be read, in English. */
  problem: string | null;
}

export interface LineCommand {
  at: number;
  door: Door;
  /** `run`, `stop`, `home`, `product 2`, `emergency stop`. */
  what: string;
  /** Why it was refused; `null` when it was done. */
  error: ApiError | null;
}

export interface LineStatus {
  plcListening: boolean;
  plcPort: number;
  /** Why the door could not open (the port is taken…). */
  plcError: string | null;
  /** Addresses of the PLCs connected now. */
  plcClients: string[];
  start: LineInput | null;
  stop: LineInput | null;
  estop: LineInput | null;
  /** Why the setup of this project cannot be read (`null`: it can). Saving it ends that. */
  setupProblem?: string | null;
  /** The last commands from a PLC or a button, newest first. */
  commands: LineCommand[];
}

// ───────────── files ─────────────

/** A file that is damaged (until someone has seen it) or cannot be saved (until it can). */
export interface FileProblem {
  id: string;
  file: string;
  state: { type: "damaged"; keptAs: string } | { type: "notSaved"; reason: string };
}

// ───────────── events ─────────────

export type CoreEvent =
  | { kind: "ports"; ports: PortInfo[] }
  | { kind: "device"; device: DeviceInfo }
  | { kind: "deviceRemoved"; id: DeviceId }
  | { kind: "log"; line: LogLine }
  | { kind: "command"; command: CommandRecord }
  | { kind: "cell"; cell: CellState }
  | { kind: "worker"; worker: WorkerInfo }
  | { kind: "workerOutput"; output: WorkerOutput }
  | { kind: "program"; program: ProgramMeta }
  | { kind: "programRemoved"; id: ProgramId }
  | { kind: "vars"; changed: VarEntry[]; removed: string[] }
  | { kind: "project"; project: ProjectInfo }
  | { kind: "settings"; settings: Settings }
  | { kind: "mcpStatus"; status: McpStatus }
  | { kind: "mcpActivity"; activity: McpActivity }
  /** The production journal changed: ask for the report again. */
  | { kind: "production" }
  /** The Vision setup changed, whoever changed it: ask for the Vision state again. */
  | { kind: "vision" }
  /** Files that are damaged or cannot be saved changed: ask for `fileProblems` again. */
  | { kind: "files" }
  /** The PLC door, a button or the emergency stop changed: ask for the line status again. */
  | { kind: "line" }
  /** The product chosen changed (the operator, a PLC, a program): ask for the operator setup again. */
  | { kind: "operator" }
  /** The installed plugins changed (installed, removed, turned on or off, withdrawn by the store). */
  | { kind: "plugins" };

export * from "./pluginTypes";

// One read-only frame from the virtual Elbot camera, including alternate J6 turns.
export type HomeBoard = keyof typeof import("../../shared/vision/charuco.json").maxSquare;
export type HomePaper = keyof typeof import("../../shared/vision/charuco.json").paper;
export type HomeSquares = Record<HomeBoard, number>;
export interface HomePrint {
  board: HomeBoard;
  paper: HomePaper;
  squares: HomeSquares;
  format: "pdf" | "svg";
}
export type HomeView = "live" | "example" | "straight" | "obscured";
export interface HomeObservation {
  jpeg: string;
  quality: "measured" | "moving" | "poorView" | "singular" | "unreachable";
  reported: number[];
  candidates: number[][];
  flange: number[] | null;
  rmsPx: number | null;
  size: number[];
  boards: number[][][];
}
