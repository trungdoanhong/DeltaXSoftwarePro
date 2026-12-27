// The frontend contract: every call the UI can make to the core.
// OWNER: lead (contract). The Tauri command name is the snake_case of the method name
// (`quickConnect` → `quick_connect`), arguments are passed by the names used below.
// Import `api` from "./index" — never from this file — so the browser mock can stand in.

import { Channel, convertFileSrc, invoke } from "@tauri-apps/api/core";
import type {
  AccessStatus,
  ActionOutcome,
  AppInfo,
  BeltMeasurement,
  BoardCalibration,
  BoardSpec,
  Calibration,
  CameraSettings,
  CellState,
  CommandId,
  CommandRecord,
  CoreEvent,
  DetectedDevice,
  Detection,
  DeviceAction,
  DeviceConfig,
  DeviceGrant,
  DeviceId,
  DeviceInfo,
  DeviceReconnect,
  FileProblem,
  DryRunReport,
  DryRunRequest,
  ExternalState,
  FollowRequest,
  FollowTarget,
  PhoneCamera,
  PhoneCameraTeach,
  PhoneLink,
  PhoneOffer,
  PhonePose,
  PhonePoseRequest,
  FrameOptions,
  JogHoldRequest,
  JogLease,
  LineSettings,
  LineSetup,
  LineStatus,
  LinkConfig,
  LogPage,
  LogQuery,
  McpStatus,
  McpToolSummary,
  NewDevice,
  OperatorSetup,
  PluginFrameSource,
  PluginInfo,
  PluginPreview,
  PluginStoreView,
  PortInfo,
  ProbeResult,
  ProductionPart,
  ProductionReport,
  ProductionSetup,
  ProductionTable,
  ProfileInfo,
  ProgramDoc,
  ProgramId,
  ProgramMeta,
  ProjectInfo,
  RecentProject,
  ReferenceItem,
  RemoteStatus,
  RunOptions,
  Settings,
  SignalTable,
  TeachBox,
  TeachProposal,
  TrackedList,
  CellLayout,
  PracticeWorld,
  UpdateCheck,
  ValidateResult,
  Point3,
  VarEntry,
  VarValue,
  HomeObservation,
  HomePrint,
  HomeSquares,
  HomeView,
  VisionFrame,
  VisionJob,
  VisionState,
  WorkerInfo,
} from "./types";

/** Extension of a project file (a project folder in one file), without the dot. */
export const PROJECT_FILE_EXTENSION = "dxproject";

export interface PickFileOptions {
  title?: string;
  /** Extensions without dot, e.g. ["gscript", "gcode"]. */
  extensions?: string[];
  multiple?: boolean;
}

export interface Api {
  /** Resolves once the core has started (the window opens before it); rejects with the
   * reason when it could not. Call it before anything else. */
  waitUntilReady(): Promise<void>;
  /** Start receiving core events (batched). Resolves to an unsubscribe function. */
  subscribeEvents(onBatch: (batch: CoreEvent[]) => void): Promise<() => void>;

  // ── app & settings ──
  appInfo(): Promise<AppInfo>;
  /** Is there a newer release? */
  checkUpdate(): Promise<UpdateCheck>;
  /** Download, install and restart the app. Rejected with `busy` while a device is connected
   * or a program runs; resolves never (the app restarts), rejects on failure. */
  installUpdate(): Promise<void>;
  getSettings(): Promise<Settings>;
  /** Saves everything except `settings.mcp` (use the mcp* calls). */
  setSettings(settings: Settings): Promise<Settings>;

  // ── roles & the remote door ──
  /** Who is at this interface: the door it came through and its role. */
  accessStatus(): Promise<AccessStatus>;
  /** Become the engineer. Rejects with `permissionDenied` when the password is wrong. */
  accessUnlock(password: string): Promise<AccessStatus>;
  /** Back to operator. */
  accessLock(): Promise<AccessStatus>;
  /** Set, change (`current` needed) or remove (`next` null) the engineer password. */
  accessSetPassword(current: string | null, next: string | null): Promise<AccessStatus>;
  /** The remote door: open or not, its addresses, the paired browsers, the pairing code. */
  remoteStatus(): Promise<RemoteStatus>;
  /** Open or close the door. Only at the computer that runs the app. */
  remoteSetEnabled(enabled: boolean): Promise<RemoteStatus>;
  /** Only at the computer that runs the app. */
  remoteSetPort(port: number): Promise<RemoteStatus>;
  /** Show a new six-digit code a browser pairs with (valid a few minutes). */
  remoteStartPairing(): Promise<RemoteStatus>;
  remoteCancelPairing(): Promise<RemoteStatus>;
  /** Unpair a browser. */
  remoteRemoveDevice(id: string): Promise<RemoteStatus>;
  /** Give a paired device exactly these extra rights (an Elbot pendant's). */
  remoteSetGrants(id: string, grants: DeviceGrant[]): Promise<RemoteStatus>;

  // ── AI control (MCP) — operator UI only ──
  mcpStatus(): Promise<McpStatus>;
  mcpSetEnabled(enabled: boolean): Promise<McpStatus>;
  mcpSetAllowControl(allow: boolean): Promise<McpStatus>;
  mcpSetPort(port: number): Promise<McpStatus>;
  mcpRegenerateToken(): Promise<McpStatus>;
  mcpTools(): Promise<McpToolSummary[]>;

  // ── ports & discovery ──
  listPorts(): Promise<PortInfo[]>;
  listProfiles(): Promise<ProfileInfo[]>;
  /** Ask whatever is on the link what it is (handshake + identity only). */
  probe(link: LinkConfig): Promise<ProbeResult>;
  /** Start screen list: every serial port with what was found on it. */
  scanDevices(): Promise<DetectedDevice[]>;

  // ── devices ──
  listDevices(): Promise<DeviceInfo[]>;
  addDevice(device: NewDevice): Promise<DeviceInfo>;
  updateDevice(config: DeviceConfig): Promise<DeviceInfo>;
  removeDevice(id: DeviceId): Promise<void>;
  connectDevice(id: DeviceId): Promise<DeviceInfo>;
  disconnectDevice(id: DeviceId): Promise<DeviceInfo>;
  /** Two-click path: probe (unless `profile` is given), add and connect. */
  quickConnect(link: LinkConfig, profile?: string): Promise<DeviceInfo>;
  /** Review and confirm one fixed Home write on the selected Elbot. */
  reviewElbotHome(device: DeviceId): Promise<string>;
  saveElbotHome(device: DeviceId, nonce: string): Promise<CommandRecord>;
  /** "Try the simulator": add and connect a simulated device (default model: Delta X 3). */
  startDemo(model?: string): Promise<DeviceInfo>;

  // ── commands ──
  /** Queue a raw line; follow it with `command` events. */
  sendCommand(device: DeviceId, text: string): Promise<CommandId>;
  /** Queue a raw line and wait until it is final. Rejects unless it ended `done`. */
  sendCommandWait(device: DeviceId, text: string, timeoutMs?: number): Promise<CommandRecord>;
  commandStatus(id: CommandId): Promise<CommandRecord>;
  deviceAction(device: DeviceId, action: DeviceAction): Promise<ActionOutcome>;
  /** Hold-to-jog: start, then call `jogPulse` at least every `lease.heartbeatMs`. */
  jogStart(request: JogHoldRequest): Promise<JogLease>;
  jogPulse(lease: number): Promise<void>;
  jogStop(lease: number): Promise<void>;
  /**
   * Follow: the robot goes after a target the caller keeps moving (the mouse), smoothly.
   * Send targets at least every `lease.heartbeatMs` (each is also the heartbeat);
   * `followStop` lets go and the robot slows down to a stop.
   */
  followStart(request: FollowRequest): Promise<JogLease>;
  followTarget(lease: number, target: FollowTarget): Promise<void>;
  followStop(lease: number): Promise<void>;

  // ── a phone tracked in space (stage 39) ──
  /** A new link for a phone (the old code stops working): its code and QR codes. */
  phoneLinkOpen(): Promise<PhoneLink>;
  phoneLinkClose(): Promise<void>;
  /** The newest phone offer after `after`, if any (poll it while the Phone panel is open). */
  phoneOfferTake(after: number): Promise<PhoneOffer | null>;
  /** The window's answer to a phone's offer. */
  phoneAnswerPut(id: number, sdp: string): Promise<void>;
  /** The phone's pose in one picture of its camera. */
  phonePose(request: PhonePoseRequest): Promise<PhonePose>;
  /** Teach a phone's camera from pictures of the sheet seen from several sides, and keep it. */
  phoneCameraTeach(request: PhoneCameraTeach): Promise<PhoneCamera>;
  phoneCameras(): Promise<PhoneCamera[]>;
  phoneCameraForget(phone: string): Promise<PhoneCamera[]>;
  /** The Delta X sheet to print, as an SVG page at true size. */
  phoneSheetSvg(squareMm: number): Promise<string>;

  stopDevice(device: DeviceId): Promise<void>;
  /** The STOP button: every device and every program. */
  stopAll(): Promise<void>;
  logQuery(query: LogQuery): Promise<LogPage>;
  logClear(device?: DeviceId): Promise<void>;

  // ── cell ──
  cellState(): Promise<CellState>;
  /** Operator confirms the cell is safe. Rejects with `confirmRequired` when false. */
  cellResetFault(confirmSafe: boolean): Promise<CellState>;
  cellRecoverDevice(id: DeviceId): Promise<DeviceInfo>;

  // ── GScript & programs ──
  gscriptValidate(source: string): Promise<ValidateResult>;
  /**
   * Play a saved program or a text on a simulated twin of the cell and say how it went. The
   * app, its project and its devices are left as they were. One at a time (`busy`).
   */
  dryRun(request: DryRunRequest): Promise<DryRunReport>;
  gscriptReference(profile?: string): Promise<ReferenceItem[]>;
  listPrograms(): Promise<ProgramMeta[]>;
  getProgram(id: ProgramId): Promise<ProgramDoc>;
  createProgram(name: string, source?: string): Promise<ProgramMeta>;
  /** Copy an existing .gcode/.gscript/.nc/.dtgc/.txt file into the project. */
  importProgram(path: string): Promise<ProgramMeta>;
  /** Rejects with `conflict` when `expectedRevision` is stale. */
  saveProgram(id: ProgramId, source: string, expectedRevision?: number): Promise<ProgramMeta>;
  setProgramDevice(id: ProgramId, device: DeviceId | null): Promise<ProgramMeta>;
  /** A person says that the program, as it is at `revision`, was checked on the machine. */
  setProgramCheck(id: ProgramId, checked: boolean, device: DeviceId | null, revision: number): Promise<ProgramMeta>;
  renameProgram(id: ProgramId, name: string): Promise<ProgramMeta>;
  deleteProgram(id: ProgramId): Promise<void>;
  listWorkers(): Promise<WorkerInfo[]>;
  /** Runs the saved text. Rejects with `scriptInvalid` when it has blocking diagnostics. */
  runProgram(id: ProgramId, options?: RunOptions): Promise<WorkerInfo>;
  finishProgram(id: ProgramId): Promise<void>;
  stopProgram(id: ProgramId): Promise<WorkerInfo>;
  stopAllPrograms(): Promise<void>;
  /** The programs Run project starts, in order. */
  projectStartList(): Promise<ProgramMeta[]>;
  /** Choose them, in order (empty: none). */
  setProjectStartList(programs: ProgramId[]): Promise<ProgramMeta[]>;
  /** Start them, each with its own device; refused while one runs or a device is off. */
  runProject(): Promise<WorkerInfo[]>;

  // ── operator screen (only from the app, never AI control) ──
  operatorSetup(): Promise<OperatorSetup>;
  /** The engineer chooses what the screen shows. The PIN is not changed here. */
  setOperatorSetup(setup: OperatorSetup): Promise<OperatorSetup>;
  /** 4 to 8 digits, or null to remove it. */
  setOperatorPin(pin: string | null): Promise<OperatorSetup>;
  /** Whether the PIN lets someone leave the screen (always true without one). */
  checkOperatorPin(pin: string): Promise<boolean>;
  /** Refused with `busy` while the cell makes something. */
  operatorSelectProduct(id: string): Promise<OperatorSetup>;
  /** Start the chosen product's programs (or the start list), like Run project. */
  operatorRun(): Promise<WorkerInfo[]>;
  /** Stop the programs Run started, and only those. */
  operatorStop(): Promise<void>;
  /** Change one of the values the operator may change, within its limits. */
  operatorSetValue(variable: string, value: number): Promise<void>;

  // ── production (the journal of runs and faults, kept in the project) ──
  productionSetup(): Promise<ProductionSetup>;
  /** What is counted and when shifts start. */
  setProductionSetup(setup: ProductionSetup): Promise<ProductionSetup>;
  /** What the cell did between `from` (included) and `to` (excluded), ms since the epoch. */
  productionReport(from: number, to: number): Promise<ProductionReport>;
  /** The parts written down whose code's text holds `text` (case ignored), newest first. */
  productionFindParts(text: string): Promise<ProductionPart[]>;
  /** The picture of a failed part, as a `data:` URL. */
  productionPicture(path: string): Promise<string>;
  /** Save one table of that period as a CSV file; times at `utcOffsetMin` minutes from UTC. */
  exportProduction(dest: string, table: ProductionTable, from: number, to: number, utcOffsetMin: number): Promise<void>;
  /** Start the history over (only from the app; refused with `busy` while the cell runs). */
  clearProduction(): Promise<void>;

  // line connection
  /** The buttons and the emergency-stop signal of the open project. */
  lineSetup(): Promise<LineSetup>;
  /** Refused while the cell runs. */
  setLineSetup(setup: LineSetup): Promise<LineSetup>;
  /** The PLC door, the buttons and the emergency stop as they are now (see the `line` event). */
  lineStatus(): Promise<LineStatus>;

  /** Files of the project and of the app that are damaged or cannot be saved. */
  fileProblems(): Promise<FileProblem[]>;
  /** Someone has seen that a file was damaged: it leaves the list, the kept copy stays. */
  fileProblemSeen(id: string): Promise<void>;
  /** Open, move or close the PLC door. Only this call changes it. */
  setLineSettings(line: LineSettings): Promise<Settings>;
  /** Replace the signal table of a PLC or I/O module; a connected one is reconnected. */
  setDeviceSignals(id: DeviceId, table: SignalTable): Promise<DeviceInfo>;

  // ── variables ──
  listVars(prefix?: string): Promise<VarEntry[]>;
  /** `robot`: the one a point was taught with; without it a changed point is of no known robot. */
  setVar(name: string, value: VarValue, persistent: boolean, robot?: DeviceId | null): Promise<void>;
  /** Edit a taught point and update all saved programs. Returns the number changed. */
  renamePoint(old: string, name: string, updatedAt: number, point: Point3): Promise<number>;
  deleteVar(name: string): Promise<void>;

  // ── project ──
  projectInfo(): Promise<ProjectInfo>;
  recentProjects(): Promise<RecentProject[]>;
  newProject(name: string, parentDir?: string): Promise<ProjectInfo>;
  /** A project folder, or a project file (`.dxproject`), unpacked next to the others. */
  openProject(path: string): Promise<ProjectInfo>;
  renameProject(name: string): Promise<ProjectInfo>;
  /** Save the open project as one file, to open on another computer. */
  exportProject(dest: string): Promise<void>;
  /** Connect the devices marked auto-connect; says what happened with each. */
  connectProjectDevices(): Promise<DeviceReconnect[]>;
  /** Opaque UI layout blob of the open project. */
  getLayout(): Promise<unknown | null>;
  setLayout(layout: unknown): Promise<void>;

  // ── vision ──
  /** Read the virtual camera of a connected local Elbot simulator. */
  visionHome(device: DeviceId, view: HomeView, squares: HomeSquares): Promise<HomeObservation>;
  exportHomeBoard(device: DeviceId, request: HomePrint, dest: string): Promise<void>;
  /** Cameras, calibrations and vision jobs of the open project. */
  visionState(): Promise<VisionState>;
  /** The external detectors of the open project's jobs, and those the app runs. */
  visionDetectors(): Promise<ExternalState>;
  /** The operator allows the command a job starts its detector with, on this computer (not
   *  in the project); it starts at once. Only from the app's own UI, never AI control. */
  visionAllowDetector(job: string): Promise<ExternalState>;
  /** A detector to start from: `detectors/detector.py` (+ its helper) written into the project
   *  folder, set as the job's command, allowed and started. Only from the app's own UI. */
  visionCreateDetector(job: string): Promise<VisionJob>;
  /** Save the picture the job's detector would get now into the project's detectors/samples/; its path there. */
  visionSaveDetectorSample(job: string): Promise<string>;
  /** The operator starts or stops the detector the app runs for a job. */
  visionRunDetector(job: string, on: boolean): Promise<ExternalState>;
  /** Create a job (empty `id`) or replace one. */
  visionSaveJob(job: VisionJob): Promise<VisionJob>;
  visionDeleteJob(id: string): Promise<void>;
  /** Store a camera's calibration; the answer carries the fit and every point's error. */
  visionSetCalibration(camera: string, calibration: Calibration): Promise<Calibration>;
  /** Take a picture for a job and look for its parts. */
  visionFrame(job: string, options?: FrameOptions): Promise<VisionFrame>;
  /** What the sample in the box would be as a part of the job. Saves nothing. */
  visionTeach(job: string, sample: TeachBox): Promise<TeachProposal>;
  /** Learn good parts into a check learned from good parts, on the picture last shown: the part found nearest `at` (frame pixels), or every part found whole. Saves the job. */
  visionLearnCheck(job: string, part: number, check: number, at: [number, number] | null): Promise<VisionJob>;
  /** What a program's `detect` gets: parts that may be picked, in pick order, robot mm. */
  visionDetect(job: string): Promise<Detection>;
  /** The ready-made practice job: on the practice table, on the belt, checking plates or reading codes. */
  visionPractice(belt?: boolean, checks?: boolean, codes?: boolean, shiny?: boolean, bin?: boolean, text?: boolean, wide?: boolean, kinds?: boolean): Promise<VisionJob>;
  /** Name the part found nearest `at` (frame pixels of the picture last shown) as an example of `kind`. */
  visionAddKindExample(job: string, part: number, kind: string, at: [number, number]): Promise<VisionJob>;
  /** Train the kinds of a part on their examples. */
  visionTrainKinds(job: string, part: number): Promise<VisionJob>;
  /** Lay the look-alike practice discs out anew; answers the layout's number. */
  visionPracticeLayout(): Promise<number>;
  /** Where the depth camera of `job` sees `pixel` of its last picture, camera mm. */
  visionDepthPoint(job: string, pixel: [number, number]): Promise<[number, number, number]>;
  /** Find a printed chessboard in a picture of the camera. Saves nothing. */
  visionFindBoard(camera: string, spec: BoardSpec): Promise<BoardCalibration>;
  /** Show a chessboard on the practice cameras instead of parts. */
  visionPracticeBoard(on: boolean): Promise<VisionState>;
  /** Measure the belt velocity under the job's camera by following its parts. Saves nothing. */
  visionMeasureBelt(job: string, seconds?: number): Promise<BeltMeasurement>;
  /** How far the job's belt has run now (belt mm), for a calibration mark the robot touches on the belt; null when not known. */
  visionBeltPosition(job: string): Promise<number | null>;
  /** What every belt and list of the tracking carries now, in `robot`'s coordinates (the tables' own without one). Reads only. */
  trackedObjects(robot?: string | null): Promise<TrackedList[]>;
  /** The cell laid out in `robot`'s coordinates (the project's first robot's without one): the other robots, the cameras, the belts. The one place the views take the cell's shape from. Reads only. */
  cellLayout(robot?: string | null): Promise<CellLayout>;
  /** What the simulated robots did to the practice parts: taken, missed, put down, the latest tool switches and what each holds. Reads only. */
  practiceWorld(): Promise<PracticeWorld>;
  /** Lay the practice parts out again and count from zero. */
  practiceWorldReset(): Promise<PracticeWorld>;
  /** Search for industrial cameras (GigE Vision, USB3 Vision) now. */
  visionFindCameras(): Promise<VisionState>;
  /** Exposure and gain of an industrial camera, set with its next picture. */
  visionSetCameraSettings(settings: CameraSettings): Promise<VisionState>;
  /** Add a practice part from a 3D file: a GLB in base64 (the window turns other formats into one). */
  visionAddPracticePart(name: string, glbBase64: string): Promise<VisionState>;
  /** Remove a practice part, from the project and from the practice table and belt. */
  visionRemovePracticePart(id: string): Promise<VisionState>;
  /** The GLB file of a practice part, in base64. */
  visionPracticePartFile(id: string): Promise<string>;
  /** A practice part as the practice cameras see it from above: a PNG data address. */
  visionPracticePartTop(id: string): Promise<string>;
  /** Give a GigE camera outside the computer's network an address in it (until switched off). */
  visionCameraTakeAddress(camera: string): Promise<VisionState>;
  /** Move a folder camera `by` pictures on (back when negative), round from the last to the first. */
  visionStepFolder(camera: string, by: number): Promise<VisionState>;

  // ── plugins (only at the computer that runs the app) ──
  pluginList(): Promise<PluginInfo[]>;
  /** Read a plugin file without installing it: what installing it would grant. */
  pluginInspect(path: string): Promise<PluginPreview>;
  /** Install a plugin file, granting what it asks for (shown first with `pluginInspect`). */
  pluginInstall(path: string): Promise<PluginInfo>;
  pluginSetEnabled(id: string, enabled: boolean): Promise<PluginInfo>;
  /** Remove a plugin; what it wrote (points, programs) stays. */
  pluginUninstall(id: string): Promise<void>;
  /** What the plugin store offers; with `refresh`, its signed list is read again first. */
  pluginStore(refresh: boolean): Promise<PluginStoreView>;
  /** Fetch a plugin of the store, checked against its list: what installing it would grant. */
  pluginStoreInspect(id: string): Promise<PluginPreview>;
  /** Install or update a plugin from the store (shown first with `pluginStoreInspect`). */
  pluginStoreInstall(id: string): Promise<PluginInfo>;
  /** A call from a plugin's page; the core checks the plugin's permissions. */
  pluginCall(id: string, method: string, params: unknown): Promise<unknown>;
  /** Let a plugin with `devices.control` control the cell, or not. Off whenever the app starts. */
  pluginSetControl(id: string, on: boolean): Promise<PluginInfo>;
  /** Developer mode: plugins with a helper program may be installed from a file. */
  pluginSetDeveloperMode(on: boolean): Promise<Settings>;
  /** Where the sealed frame of a plugin that is on gets its page. */
  pluginFrame(id: string): Promise<PluginFrameSource>;

  // ── native helpers ──
  /** Native open dialog. Resolves to [] when cancelled. */
  pickFiles(options?: PickFileOptions): Promise<string[]>;
  pickFolder(title?: string): Promise<string | null>;
  /** Native save dialog. Resolves to null when cancelled. */
  pickSaveFile(options: { title?: string; defaultName?: string; extension: string }): Promise<string | null>;
  revealPath(path: string): Promise<void>;
  openExternal(url: string): Promise<void>;
}

async function pickFiles(options?: PickFileOptions): Promise<string[]> {
  const { open } = await import("@tauri-apps/plugin-dialog");
  const picked = await open({
    title: options?.title,
    multiple: options?.multiple ?? false,
    filters: options?.extensions?.length
      ? [{ name: options.extensions.join(", "), extensions: options.extensions }]
      : undefined,
  });
  if (picked == null) return [];
  return Array.isArray(picked) ? picked : [picked];
}

async function pickSaveFile(options: {
  title?: string;
  defaultName?: string;
  extension: string;
}): Promise<string | null> {
  const { save } = await import("@tauri-apps/plugin-dialog");
  const picked = await save({
    title: options.title,
    defaultPath: options.defaultName,
    filters: [{ name: options.extension, extensions: [options.extension] }],
  });
  return typeof picked === "string" ? picked : null;
}

async function pickFolder(title?: string): Promise<string | null> {
  const { open } = await import("@tauri-apps/plugin-dialog");
  const picked = await open({ title, directory: true, multiple: false });
  return typeof picked === "string" ? picked : null;
}

/** Sends one call to the core and resolves to its answer, or rejects with an `ApiError`. */
export type Invoke = <T>(name: string, args?: Record<string, unknown>) => Promise<T>;

/** How an interface reaches the core: the app's own window, or the remote door. */
export interface Transport {
  invoke: Invoke;
  subscribeEvents: Api["subscribeEvents"];
  /** What needs the computer itself: file dialogs, the file manager, the web browser. */
  native: Pick<Api, "pickFiles" | "pickFolder" | "pickSaveFile" | "revealPath" | "openExternal" | "pluginFrame">;
}

/** The API over a transport: every call is a snake_case name with camelCase arguments. */
export function makeApi({ invoke, subscribeEvents, native }: Transport): Api {
  return {
  waitUntilReady: () => invoke("wait_until_ready"),
  subscribeEvents,

  accessStatus: () => invoke("access_status"),
  accessUnlock: (password) => invoke("access_unlock", { password }),
  accessLock: () => invoke("access_lock"),
  accessSetPassword: (current, next) => invoke("access_set_password", { current, next }),
  remoteStatus: () => invoke("remote_status"),
  remoteSetEnabled: (enabled) => invoke("remote_set_enabled", { enabled }),
  remoteSetPort: (port) => invoke("remote_set_port", { port }),
  remoteStartPairing: () => invoke("remote_start_pairing"),
  remoteCancelPairing: () => invoke("remote_cancel_pairing"),
  remoteRemoveDevice: (id) => invoke("remote_remove_device", { id }),
  remoteSetGrants: (id, grants) => invoke("remote_set_grants", { id, grants }),

  appInfo: () => invoke("app_info"),
  checkUpdate: () => invoke("check_update"),
  installUpdate: () => invoke("install_update"),
  getSettings: () => invoke("get_settings"),
  setSettings: (settings) => invoke("set_settings", { settings }),

  mcpStatus: () => invoke("mcp_status"),
  mcpSetEnabled: (enabled) => invoke("mcp_set_enabled", { enabled }),
  mcpSetAllowControl: (allow) => invoke("mcp_set_allow_control", { allow }),
  mcpSetPort: (port) => invoke("mcp_set_port", { port }),
  mcpRegenerateToken: () => invoke("mcp_regenerate_token"),
  mcpTools: () => invoke("mcp_tools"),

  listPorts: () => invoke("list_ports"),
  listProfiles: () => invoke("list_profiles"),
  probe: (link) => invoke("probe", { link }),
  scanDevices: () => invoke("scan_devices"),

  listDevices: () => invoke("list_devices"),
  addDevice: (device) => invoke("add_device", { device }),
  updateDevice: (config) => invoke("update_device", { config }),
  removeDevice: (id) => invoke("remove_device", { id }),
  connectDevice: (id) => invoke("connect_device", { id }),
  disconnectDevice: (id) => invoke("disconnect_device", { id }),
  quickConnect: (link, profile) => invoke("quick_connect", { link, profile: profile ?? null }),
  reviewElbotHome: (device) => invoke("review_elbot_home", { device }),
  saveElbotHome: (device, nonce) => invoke("save_elbot_home", { device, nonce, confirmed: true }),
  startDemo: (model) => invoke("start_demo", { model: model ?? null }),

  sendCommand: (device, text) => invoke("send_command", { device, text }),
  sendCommandWait: (device, text, timeoutMs) =>
    invoke("send_command_wait", { device, text, timeoutMs: timeoutMs ?? null }),
  commandStatus: (id) => invoke("command_status", { id }),
  deviceAction: (device, action) => invoke("device_action", { device, action }),
  jogStart: (request) => invoke("jog_start", { request }),
  jogPulse: (lease) => invoke("jog_pulse", { lease }),
  jogStop: (lease) => invoke("jog_stop", { lease }),
  followStart: (request) => invoke("follow_start", { request }),
  followTarget: (lease, target) => invoke("follow_target", { lease, target }),
  followStop: (lease) => invoke("follow_stop", { lease }),
  phoneLinkOpen: () => invoke("phone_link_open"),
  phoneLinkClose: () => invoke("phone_link_close"),
  phoneOfferTake: (after) => invoke("phone_offer_take", { after }),
  phoneAnswerPut: (id, sdp) => invoke("phone_answer_put", { id, sdp }),
  phonePose: (request) => invoke("phone_pose", { request }),
  phoneCameraTeach: (request) => invoke("phone_camera_teach", { request }),
  phoneCameras: () => invoke("phone_cameras"),
  phoneCameraForget: (phone) => invoke("phone_camera_forget", { phone }),
  phoneSheetSvg: (squareMm) => invoke("phone_sheet_svg", { squareMm }),
  stopDevice: (device) => invoke("stop_device", { device }),
  stopAll: () => invoke("stop_all"),
  logQuery: (query) => invoke("log_query", { query }),
  logClear: (device) => invoke("log_clear", { device: device ?? null }),

  cellState: () => invoke("cell_state"),
  cellResetFault: (confirmSafe) => invoke("cell_reset_fault", { confirmSafe }),
  cellRecoverDevice: (id) => invoke("cell_recover_device", { id }),

  gscriptValidate: (source) => invoke("gscript_validate", { source }),
  dryRun: (request) => invoke("dry_run", { request }),
  gscriptReference: (profile) => invoke("gscript_reference", { profile: profile ?? null }),
  listPrograms: () => invoke("list_programs"),
  getProgram: (id) => invoke("get_program", { id }),
  createProgram: (name, source) => invoke("create_program", { name, source: source ?? null }),
  importProgram: (path) => invoke("import_program", { path }),
  saveProgram: (id, source, expectedRevision) =>
    invoke("save_program", { id, source, expectedRevision: expectedRevision ?? null }),
  setProgramDevice: (id, device) => invoke("set_program_device", { id, device }),
  setProgramCheck: (id, checked, device, revision) => invoke("set_program_check", { id, checked, device, revision }),
  renameProgram: (id, name) => invoke("rename_program", { id, name }),
  deleteProgram: (id) => invoke("delete_program", { id }),
  listWorkers: () => invoke("list_workers"),
  runProgram: (id, options) => invoke("run_program", { id, options: options ?? {} }),
  finishProgram: (id) => invoke("finish_program", { id }),
  stopProgram: (id) => invoke("stop_program", { id }),
  stopAllPrograms: () => invoke("stop_all_programs"),
  projectStartList: () => invoke("project_start_list"),
  setProjectStartList: (programs) => invoke("set_project_start_list", { programs }),
  runProject: () => invoke("run_project"),

  operatorSetup: () => invoke("operator_setup"),
  setOperatorSetup: (setup) => invoke("set_operator_setup", { setup }),
  setOperatorPin: (pin) => invoke("set_operator_pin", { pin }),
  checkOperatorPin: (pin) => invoke("check_operator_pin", { pin }),
  operatorSelectProduct: (id) => invoke("operator_select_product", { id }),
  operatorRun: () => invoke("operator_run"),
  operatorStop: () => invoke("operator_stop"),
  operatorSetValue: (variable, value) => invoke("operator_set_value", { var: variable, value }),

  productionSetup: () => invoke("production_setup"),
  setProductionSetup: (setup) => invoke("set_production_setup", { setup }),
  productionReport: (from, to) => invoke("production_report", { from, to }),
  productionFindParts: (text) => invoke("production_find_parts", { text }),
  productionPicture: (path) => invoke("production_picture", { path }),
  exportProduction: (dest, table, from, to, utcOffsetMin) =>
    invoke("export_production", { dest, table, from, to, utcOffsetMin }),
  clearProduction: () => invoke("clear_production"),
  lineSetup: () => invoke("line_setup"),
  setLineSetup: (setup) => invoke("set_line_setup", { setup }),
  lineStatus: () => invoke("line_status"),
  fileProblems: () => invoke("file_problems"),
  fileProblemSeen: (id) => invoke("file_problem_seen", { id }),
  setLineSettings: (line) => invoke("set_line_settings", { line }),
  setDeviceSignals: (id, table) => invoke("set_device_signals", { id, table }),

  listVars: (prefix) => invoke("list_vars", { prefix: prefix ?? null }),
  setVar: (name, value, persistent, robot) => invoke("set_var", { name, value, persistent, robot: robot ?? null }),
  renamePoint: (old, name, updatedAt, point) => invoke("rename_point", { old, new: name, updatedAt, point }),
  deleteVar: (name) => invoke("delete_var", { name }),

  projectInfo: () => invoke("project_info"),
  recentProjects: () => invoke("recent_projects"),
  newProject: (name, parentDir) => invoke("new_project", { name, parentDir: parentDir ?? null }),
  openProject: (path) => invoke("open_project", { path }),
  renameProject: (name) => invoke("rename_project", { name }),
  exportProject: (dest) => invoke("export_project", { dest }),
  connectProjectDevices: () => invoke("connect_project_devices"),
  getLayout: () => invoke("get_layout"),
  setLayout: (layout) => invoke("set_layout", { layout }),

  visionHome: (device, view, squares) => invoke("vision_home", { device, view, squares }),
  exportHomeBoard: (device, request, dest) => invoke("export_home_board", { device, request, dest }),
  visionState: () => invoke("vision_state"),
  visionDetectors: () => invoke("vision_detectors"),
  visionAllowDetector: (job) => invoke("vision_allow_detector", { job }),
  visionCreateDetector: (job) => invoke("vision_create_detector", { job }),
  visionSaveDetectorSample: (job) => invoke("vision_save_detector_sample", { job }),
  visionRunDetector: (job, on) => invoke("vision_run_detector", { job, on }),
  visionSaveJob: (job) => invoke("vision_save_job", { job }),
  visionDeleteJob: (id) => invoke("vision_delete_job", { id }),
  visionSetCalibration: (camera, calibration) => invoke("vision_set_calibration", { camera, calibration }),
  visionFrame: (job, options) => invoke("vision_frame", { job, options: options ?? null }),
  visionTeach: (job, sample) => invoke("vision_teach", { job, sample }),
  visionLearnCheck: (job, part, check, at) => invoke("vision_learn_check", { job, part, check, at }),
  visionDetect: (job) => invoke("vision_detect", { job }),
  visionAddKindExample: (job, part, kind, at) => invoke("vision_add_kind_example", { job, part, kind, at }),
  visionTrainKinds: (job, part) => invoke("vision_train_kinds", { job, part }),
  visionPracticeLayout: () => invoke("vision_practice_layout"),
  visionPractice: (belt, checks, codes, shiny, bin, text, wide, kinds) =>
    invoke("vision_practice", {
      belt: belt ?? false,
      checks: checks ?? false,
      codes: codes ?? false,
      shiny: shiny ?? false,
      bin: bin ?? false,
      text: text ?? false,
      wide: wide ?? false,
      kinds: kinds ?? false,
    }),
  visionDepthPoint: (job, pixel) => invoke("vision_depth_point", { job, pixel }),
  visionFindBoard: (camera, spec) => invoke("vision_find_board", { camera, spec }),
  visionPracticeBoard: (on) => invoke("vision_practice_board", { on }),
  visionMeasureBelt: (job, seconds) => invoke("vision_measure_belt", { job, seconds: seconds ?? null }),
  visionBeltPosition: (job) => invoke("vision_belt_position", { job }),
  trackedObjects: (robot) => invoke("tracked_objects", { robot: robot ?? null }),
  cellLayout: (robot) => invoke("cell_layout", { robot: robot ?? null }),
  practiceWorld: () => invoke("practice_world"),
  practiceWorldReset: () => invoke("practice_world_reset"),
  visionFindCameras: () => invoke("vision_find_cameras"),
  visionSetCameraSettings: (settings) => invoke("vision_set_camera_settings", { settings }),
  visionAddPracticePart: (name, glbBase64) => invoke("vision_add_practice_part", { name, glbBase64 }),
  visionRemovePracticePart: (id) => invoke("vision_remove_practice_part", { id }),
  visionPracticePartFile: (id) => invoke("vision_practice_part_file", { id }),
  visionPracticePartTop: (id) => invoke("vision_practice_part_top", { id }),
  visionCameraTakeAddress: (camera) => invoke("vision_camera_take_address", { camera }),
  visionStepFolder: (camera, by) => invoke("vision_step_folder", { camera, by }),

  pluginList: () => invoke("plugin_list"),
  pluginInspect: (path) => invoke("plugin_inspect", { path }),
  pluginInstall: (path) => invoke("plugin_install", { path }),
  pluginSetEnabled: (id, enabled) => invoke("plugin_set_enabled", { id, enabled }),
  pluginUninstall: (id) => invoke("plugin_uninstall", { id }),
  pluginStore: (refresh) => invoke("plugin_store", { refresh }),
  pluginStoreInspect: (id) => invoke("plugin_store_inspect", { id }),
  pluginStoreInstall: (id) => invoke("plugin_store_install", { id }),
  pluginCall: (id, method, params) => invoke("plugin_call", { id, method, params: params ?? null }),
  pluginSetControl: (id, on) => invoke("plugin_set_control", { id, on }),
  pluginSetDeveloperMode: (on) => invoke("plugin_set_developer_mode", { on }),

  ...native,
  };
}

/** The app's own window: the Tauri bridge. */
export const api: Api = makeApi({
  invoke,
  async subscribeEvents(onBatch) {
    const channel = new Channel<CoreEvent[]>();
    channel.onmessage = onBatch;
    const id = await invoke<number>("subscribe_events", { channel });
    return () => void invoke("unsubscribe_events", { id });
  },
  native: {
    pickFiles,
    pickFolder,
    pickSaveFile,
    revealPath: async (path) => {
      const { revealItemInDir } = await import("@tauri-apps/plugin-opener");
      await revealItemInDir(path);
    },
    openExternal: async (url) => {
      const { openUrl } = await import("@tauri-apps/plugin-opener");
      await openUrl(url);
    },
    // The shell serves the page of a plugin that is on at `dxplugin://localhost/<id>`
    // (`http://dxplugin.localhost/<id>` on Windows), with its own strict security policy.
    pluginFrame: async (id) => ({ src: convertFileSrc(id, "dxplugin") }),
  },
});
