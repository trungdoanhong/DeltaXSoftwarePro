// Delta X Software Pro plugin SDK: the calls a plugin page makes to the app, typed.
//
// A plugin page runs in a sealed frame. It cannot reach the app's window or the network by
// itself; it talks to the app only through `postMessage`, which this file wraps:
//
//   import { connect } from "../sdk";
//   const app = connect();
//   const project = await app.project();          // needs "project.read"
//   await app.saveProgram({ name, source });      // needs "programs.write"
//   const shot = await app.picture(job);          // needs "camera.read"
//   await app.files.write("a.txt", { text });     // needs "files"
//   await app.fetch("https://my.server/api");     // needs "network" and the address in plugin.json
//
// Each call needs the permission its comment names, asked for in plugin.json and shown to the
// user before they install. A call without it fails with `permissionDenied`.
//
// `connect()` also keeps the page in the app's language and colours (CSS variables
// `--dx-<token>` on <html>, and `data-theme="light|dark"`) and passes Esc on to the app as
// STOP, as everywhere in the app.

export { numberField, usePluginStyles, tabList, tabPanel, bindTabs } from "./ui";

export { own, assignedNames, namesIn, robotPrefix } from "./gscript";

export const SDK = 4;
const DX = "plugin/1";

export type Pt = [number, number];

export interface Workspace {
  radius: number;
  zMin: number;
  zMax: number;
}

/** What `dryRun` tries: a text or a program of this plugin's. */
export interface DryRunRequest {
  source?: string;
  program?: string;
  /** The device for lines without a prefix. */
  device?: string;
  /** Stop after this much simulated time, s (default 300, at most 3600). */
  maxSeconds?: number;
  /** Robots start homed (true), not homed (false), or as the real ones are now (left out). */
  homed?: boolean;
  /** Also give each robot's path (`pathPoints` of them, default 300). */
  path?: boolean;
  pathPoints?: number;
  /** Play it in the 3D view ("view.draw"), under this name. */
  show?: boolean;
  /** With show and a supported host, play the report inside the plugin. Listen to onStop. */
  inline?: boolean;
  name?: string;
  /** With `show`: what the 3D view draws around the robot and the parts its tool carries. */
  scene?: TryScene;
}

/** A box of a scene: the middle of its bottom face (robot mm), its size along its own X, Y and up (mm), turned about the vertical (degrees, counter-clockwise from above). */
export interface SceneBox {
  x: number;
  y: number;
  z: number;
  size: [number, number, number];
  turn?: number;
  /** How it is drawn: wood ("board"), cardboard ("part") or grey ("machine"). */
  look?: "board" | "part" | "machine";
}

/**
 * What a try shown in the 3D view has around it. Drawn only: the dry run does not check
 * against it (keep-out boxes of the project do that). At most 500 boxes and parts.
 */
export interface TryScene {
  /** Simulated Elbot starting homed only. Ordered contact strokes with a temporary axial torch on the twin (mm). No output. */
  weld?: { start: [number, number, number]; end: [number, number, number]; torchLength: number; sourceId?: string;
    runs?: [number, number, number][][];
    process?: { pre:number; current:number; crater:number; post:number; seam:number }[] };
  /** What stands still: a pallet's boards, a machine (drawn "machine" unless said). */
  boxes?: SceneBox[];
  /** Parts standing at the start: the tool takes one when it comes on at its top (drawn "part"). */
  parts?: SceneBox[];
  /** A part that lies at the tool's tip, its top there, each time the tool comes on where no part stands: it rides with the tool and stays where the tool lets it go. */
  carried?: { size: [number, number, number]; turn?: number; look?: "board" | "part" | "machine" };
}

/** A dry run's report; see the app's GScript reference for all of it. */
export interface DryRunReport {
  verdict: "completed" | "failed" | "faulted" | "invalid" | "timeLimit" | "tooSlow";
  error?: { code: string; message: string; line?: number };
  simulatedMs: number;
  collisions?: { device: string; with: string; name?: string; line?: number; at: { x: number; y: number; z: number }; depthMm: number }[];
  devices: { id: string; name: string; robot?: { travelMm: number; movingMs: number; path?: { tMs?: number; x: number; y: number; z: number; tool?: boolean; joints?: number[] | null; line?: number }[] } }[];
  [more: string]: unknown;
}

export interface Point {
  name: string;
  x: number;
  y: number;
  z: number;
}

export interface Robot {
  id: string;
  name: string;
  /** Profile id: `delta-x-2`. */
  model: string;
  modelName: string | null;
  connected: boolean;
  simulated: boolean;
  homed: boolean;
  /** The reach programs are checked against; null when the model has no limits. */
  workspace: Workspace | null;
  /** Where the tool is now; null when not connected or not known. */
  position: { x: number; y: number; z: number } | null;
  /** A six-joint arm (the Elbot): it has named tools and work frames. Left out by older apps. */
  arm?: boolean;
  /** An arm's tools by name (Control → Tools): `useTool("name")` in a program. */
  tools?: NamedTool[];
  /** The tool in use, by name; null when it has none. */
  toolName?: string | null;
  /** An arm's work frames (Control → Work frames): `useFrame("name")` in a program. */
  frames?: WorkFrame[];
  /** The frame moves are written in now; null: the robot's own coordinates. */
  frameName?: string | null;
}

/** A tool of an arm: its tip from the flange, along the tool's axis and across it, mm; its mass, kg. */
export interface NamedTool {
  name: string;
  length: number;
  offset?: [number, number] | null;
  mass?: number | null;
}

/**
 * A work frame, taught by three points of the tool's tip in robot mm: its origin, a point
 * along its X axis and a point in its XY plane on the side of its +Y. Its Z is X × Y.
 */
export interface WorkFrame {
  name: string;
  origin: [number, number, number];
  xPoint: [number, number, number];
  planePoint: [number, number, number];
}

export interface Project {
  name: string;
  robots: Robot[];
  points: Point[];
}

export interface Context {
  inlineReplay?: boolean;
  sdk: number;
  language: "en" | "vi";
  theme: "light" | "dark";
  colors: Record<string, string>;
}

export interface Program {
  id: string;
  name: string;
}

/** One pen of a drawing: its strokes in robot mm, drawn in the order given (or a better one). */
export interface PenLayer {
  name: string;
  strokes: Pt[][];
}

export interface DrawingRequest {
  /** Shown in the first line of the program. */
  title: string;
  layers: PenLayer[];
  /** Height of the pen tip on the paper and between strokes, robot mm. */
  drawZ: number;
  travelZ: number;
  /** mm/s. */
  drawSpeed: number;
  travelSpeed: number;
  /** Paper that is not level: `#DrawZ + sx·(x − x0) + sy·(y − y0)`. */
  surface?: { x0: number; y0: number; sx: number; sy: number } | null;
  /** Where the tool waits while the pen is changed. */
  penChange?: { x: number; y: number } | null;
  /** Let the program run as it is on this robot when it is a simulator. */
  simulator?: string | null;
  /** The robot it is written for: names its variables, so that two robots do not share them. */
  robot?: string | null;
  /** Reorder the strokes of each pen for short moves (default true), starting at `from`. */
  order?: boolean;
  from?: Pt;
  /** Checked: points outside the reach, heights out of range. */
  workspace?: Workspace | null;
}

export interface Drawing {
  /** The GScript program, written by the app in its language. */
  source: string;
  /** The strokes in the order the program draws them. */
  strokes: Pt[][];
  layers: { name: string; strokes: number }[];
  stats: { strokes: number; points: number; drawn: number; travel: number };
  /** Without speeding up and slowing down. */
  seconds: number;
  reach: { outside: number; height: boolean };
}

/** A vision job, for `camera.read`. */
export interface VisionJobInfo {
  id: string;
  name: string;
  camera: string | null;
  /** How it finds parts: the app's own colour finder, an external detector, a plugin's finder. */
  finder: "app" | "detector" | "plugin";
}

/** The search area of a vision job as the camera sees it now (a fresh picture, rectified). */
export interface Picture {
  job: string;
  name: string;
  width: number;
  height: number;
  /** JPEG, base64. As an <img>: `data:image/jpeg;base64,${jpeg}`. */
  jpeg: string;
  at: number;
}

/** A part the job's own finder saw on a picture, in pixels of that picture. */
export interface FoundPart {
  /** The job's part (its number) and its name. */
  part: number;
  name: string;
  /** The middle of its box. */
  cx: number;
  cy: number;
  /** Long and short side, pixels. */
  length: number;
  width: number;
  /** Direction of the long side, degrees counter-clockwise on screen; null for a round part. */
  angle: number | null;
  /** Left out by the job (cut by the picture's edge, touching another…). */
  unclear: boolean;
}

/** `picture(job)` and what the job's finder saw on it. */
export interface FoundPicture extends Picture {
  parts: FoundPart[];
}

/** A vision job set to use this plugin's finder: its parts, one per class. */
export interface FinderJob {
  job: string;
  name: string;
  parts: { id: number; name: string; class: number | null; enabled: boolean }[];
}

export interface DeviceInfo {
  id: string;
  name: string;
  kind: "robot" | "conveyor" | "encoder" | "slider" | "plc" | string;
  model: string;
  connection: string;
  simulated: boolean;
  /** Position, inputs, homed… as the app knows them. */
  state: Record<string, unknown>;
}

export interface Variable {
  name: string;
  value: unknown;
  persistent?: boolean;
}

export interface FileEntry {
  name: string;
  dir: boolean;
  size: number;
  modified: number | null;
}

/** Text or bytes. */
export type Body = { text: string } | { base64: string };

export interface FetchOptions {
  method?: "GET" | "POST" | "PUT" | "PATCH" | "DELETE";
  headers?: Record<string, string>;
  text?: string;
  base64?: string;
  /** Send this file of the plugin's folder as the body (needs "files"). */
  file?: string;
  /** Write the answer into this file of the plugin's folder instead of returning it (needs "files"); up to 2 GB. */
  saveTo?: string;
  /** "text" (default) or "base64". */
  encoding?: "text" | "base64";
  timeoutMs?: number;
}

export interface FetchAnswer {
  status: number;
  headers: Record<string, string>;
  text?: string;
  base64?: string;
  /** With `saveTo`: how many bytes were written. */
  size?: number;
}

/** One action of a device, as the app's own buttons send it (lengths mm, speeds mm/s). */
export type DeviceAction =
  | { type: "home" }
  | { type: "jog"; axis: "x" | "y" | "z" | "w" | "u" | "v"; distance: number; feed: number | null }
  | {
      type: "moveTo";
      target: { x?: number | null; y?: number | null; z?: number | null; w?: number | null; u?: number | null; v?: number | null };
      relative: boolean;
      motion: { feed?: number | null; accel?: number | null } | null;
    }
  | { type: "setEndEffector"; on: boolean; value: number | null }
  | { type: "setOutput"; index: number; analog: boolean; value: number }
  | { type: "readInputs" }
  | { type: "queryPosition" }
  | { type: "conveyorRun"; speed: number }
  | { type: "conveyorMoveTo"; position: number; speed: number | null }
  | { type: "sliderMoveTo"; position: number; speed: number | null; accel: number | null };

export interface ControlState {
  /** Whether the person at the computer turned on this plugin's switch. */
  allowed: boolean;
  /** `mode`: "manual" | "autoRunning" | "stopping" | "faulted" | …; `running`: program ids. */
  cell: { mode: string; running: string[] };
}

/** A phone linked to the app (SDK 3, "phone"): `phone.state()` and `phone.onChange()`. */
export interface PhoneState {
  status: "closed" | "opening" | "waiting" | "connecting" | "connected";
  error: string | null;
  /** The code, and for each address of the app the phone page's URL and its QR code (an SVG text). */
  link: { code: string; links: { url: string; door: string; qrSvg: string }[] } | null;
  phone: { name: string } | null;
  /** How the phone is tracked: by itself in AR, or against the printed Delta X sheet. */
  tracking: "ar" | "sheet" | null;
  /** AR is registered to the printed sheet. */
  aligned: boolean;
  squareMm: number;
  camera: "taught" | "guessed" | null;
  teach: { count: number; need: number; solving: boolean } | null;
  /** Tracked now (a pose within the last 300 ms). */
  seen: boolean;
  /** "Hold to move" (or Spray) is held. */
  hold: boolean;
  /** Spray is held (shown on the phone while the drive's `spray` is on). */
  spray: boolean;
  /** mm; `rotation` rows: the camera's axes (x right, y down, z where it looks), in the tracking frame. */
  pose: { position: [number, number, number]; rotation: [number, number, number][] } | null;
  /** Where "Set zero" was pressed. */
  zero: { position: [number, number, number]; rotation: [number, number, number][] } | null;
  /** Poses a second. */
  rate: number;
  drive: {
    /** This plugin set the drive up. */
    mine: boolean;
    device: string | null;
    on: boolean;
    /** Why the robot cannot move now, in the app's language. */
    blocked: string | null;
    moving: boolean;
    /** The follow ended while the button was held: it waits for a new press. */
    ended: boolean;
    atEdge: boolean;
    atTurnEdge: boolean;
    /** The selected sheet frame, or null for robot coordinates. */
    frame: string | null;
    /** Target expressed in that frame, including the fixed tool turn. */
    sample: { x: number; y: number; z: number; turn?: [number, number, number] } | null;
    /** Where the tip is sent now (robot mm; `turn`: the tool's W U V in degrees, on an arm). */
    target: { x: number; y: number; z: number; turn?: [number, number, number] } | null;
  };
}

/** The phone moves a robot's tool: the app's drive, with the app's rules. */
export interface PhoneDriveRequest {
  device: string;
  /** The robot follows only while this is on and the phone's button is held. */
  on: boolean;
  /** Robot mm per phone mm, 0.05 to 1 (default 0.5). */
  scale?: number;
  /** How the tracking frame's X lies against the robot's X, about Z: 0, 90, 180 or 270. */
  turn?: 0 | 90 | 180 | 270;
  /** A taught frame of this robot. Requires sheet tracking or aligned AR. Replaces turn. */
  frame?: string | null;
  /** Top speed, mm/s (default 50). */
  feed?: number;
  /** On an arm, the tool turns as the phone turns. */
  turnTool?: boolean;
  /** The phone shows a Spray button next to Hold to move. */
  spray?: boolean;
}

export class AppError extends Error {
  constructor(
    readonly code: string,
    message: string,
  ) {
    super(message);
  }
}

export interface App {
  /** The app's language and colours now. */
  context(): Context;
  /** Clear inline playback on STOP or loss of its simulated source. */
  onStop(listener: () => void): () => void;
  onContext(listener: (context: Context) => void): () => void;
  /** The project changed: a robot added, connected or homed, a point taught. Read it again with `project()`. */
  onProjectChange(listener: () => void): () => void;
  /** Any call by name; the typed helpers below are shorthands. */
  call<T = unknown>(method: string, params?: unknown): Promise<T>;
  /** "project.read". */
  project(): Promise<Project>;
  /** "points.write": the name must begin with the plugin's namespace. */
  savePoint(point: Point): Promise<void>;
  /** "programs.write": creates the program, or replaces the one this plugin made under that name. */
  saveProgram(program: { name: string; source: string; device?: string | null }): Promise<Program>;
  openProgram(id: string): Promise<void>;
  /** What the plugin keeps for the open project (at most 1 MB of JSON). */
  load<T>(): Promise<T | null>;
  save(value: unknown): Promise<void>;
  /** An SVG or DXF text as strokes in mm, `width` wide, centred on 0, Y up. */
  readDrawing(fileName: string, text: string, width: number, detail?: number): Promise<{ strokes: Pt[][] }>;
  /** The app's drawing program for these pens. */
  drawingProgram(request: DrawingRequest): Promise<Drawing>;
  /** STOP everything, as the app's STOP button. */
  stop(): void;

  // ── try and show (stage 35): nothing moves ──
  /**
   * "programs.try": try a program on the robots' simulated twins and get the report (the
   * verdict, collisions with the table and keep-out boxes, the reach, the time). `source` is a
   * text; `program` only one this plugin saved. With `show` (also "view.draw") it is played
   * on the robot in the 3D view.
   */
  dryRun(request: DryRunRequest): Promise<DryRunReport>;
  /** "view.draw": show a path at the tool's tip (robot mm, 2 to 3000 points) on the robot in the 3D view. */
  showPath(path: { device: string; name?: string; points: { x: number; y: number; z: number; tool?: boolean }[] }): Promise<void>;

  // ── data (stage 24) ──
  /** "camera.read": the vision jobs. */
  visionJobs(): Promise<VisionJobInfo[]>;
  /** "camera.read": a fresh picture of a job's search area. */
  picture(job: string): Promise<Picture>;
  /** "camera.read": a fresh picture and the parts the job's own finder sees on it (no calibration needed). */
  visionFound(job: string): Promise<FoundPicture>;
  /** "camera.read": the picture the journal kept of a failed part (`part.picture`), as a data URL. */
  journalPicture(path: string): Promise<string>;
  /** "journal.read": the production report of a period (ms since 1970; default the last 24 h). */
  journal(from?: number, to?: number): Promise<unknown>;
  /** "devices.read". */
  devices(): Promise<DeviceInfo[]>;
  /** "devices.read": what was sent to and received from the devices, after `afterSeq`. */
  deviceLog(options?: { afterSeq?: number; device?: string; limit?: number }): Promise<unknown>;
  /** "variables.read" / "variables.write". */
  variables: {
    list(prefix?: string): Promise<Variable[]>;
    get(name: string): Promise<Variable>;
    set(name: string, value: unknown, persistent?: boolean): Promise<void>;
  };
  /** "files": the plugin's own folder in the project (`<project>/plugins/<id>/`). Paths like `a/b.txt`. */
  files: {
    list(path?: string): Promise<FileEntry[]>;
    read(path: string, encoding?: "text" | "base64"): Promise<Body>;
    /** At most 12 MB a call; `append` adds to the end, for larger files. */
    write(path: string, body: Body, append?: boolean): Promise<{ size: number }>;
    delete(path: string): Promise<void>;
    /** "files.pick": the user picks a file to open; null when they cancel. */
    open(extensions?: string[], encoding?: "text" | "base64"): Promise<(Body & { name: string }) | null>;
    /** "files.pick": the user picks where to save; null when they cancel. */
    save(name: string, body: Body): Promise<{ name: string } | null>;
    /** "files.pick" + "files": copy a folder of the plugin's own (default all of it) to a folder the user picks. */
    export(from?: string): Promise<{ files: number } | null>;
  };
  /** "network": only the addresses of plugin.json. Redirects are not followed. */
  fetch(url: string, options?: FetchOptions): Promise<FetchAnswer>;

  // ── control (stage 25) ──
  /** "devices.control": whether the user lets this plugin control the cell now, and the cell's mode. */
  controlState(): Promise<ControlState>;
  /** "devices.control": one action of a device. Refused unless the switch is on and the cell is in Manual. */
  act(device: string, action: DeviceAction): Promise<unknown>;
  /** "devices.control": run a program of the project. */
  run(program: string, device?: string | null): Promise<unknown>;
  stopProgram(program: string): Promise<unknown>;

  // ── helper (stage 26) ──
  /** "helper": how the app runs the plugin's helper program. */
  helperState(): Promise<unknown>;
  /** "helper": an HTTP call to the plugin's own helper program (`path` like `/train`). */
  helper(path: string, options?: FetchOptions): Promise<FetchAnswer>;
  /**
   * "helper", a plugin whose helper is a finder: vision job `job` finds its parts with it, one
   * part per class (named by `classes`), keeping the parts it has for a class. The person
   * asked for it in the page; refused while a program runs.
   */
  useFinder(job: string, classes: string[], minConfidence?: number): Promise<FinderJob>;

  // ── phone (SDK 3) ──
  phone: {
    /** "phone": a code and a QR code for the phone page; `openDoor` asks the person at the computer to turn on the remote door if it is off (`cancelled`: they said no). */
    open(options?: { openDoor?: boolean; newCode?: boolean }): Promise<PhoneState>;
    /** "phone": drop the phone and the code. */
    close(): Promise<PhoneState>;
    state(): Promise<PhoneState>;
    /** "phone": the phone's zero is where it is now. */
    zero(): Promise<PhoneState>;
    /**
     * "phone" + "devices.control": the phone moves a robot's tool while `on`, this plugin's
     * control switch is on and the phone's button is held. Stops on release, a lost phone,
     * Esc, the window losing focus, the switch, and when the page closes.
     */
    drive(request: PhoneDriveRequest): Promise<PhoneState>;
    stopDrive(): Promise<PhoneState>;
    /** Set the printed square size (2–200 mm) or start/cancel camera teaching while stopped. */
    sheet(options: { squareMm?: number; teach?: boolean }): Promise<PhoneState>;
    /** The phone moved or a button changed: up to about 30 times a second, after the first phone call. */
    onChange(listener: (state: PhoneState) => void): () => void;
  };
}

const FALLBACK: Context = { sdk: SDK, language: "en", theme: "light", colors: {} };

function apply(context: Context) {
  const root = document.documentElement;
  root.dataset.theme = context.theme;
  root.lang = context.language;
  root.style.colorScheme = context.theme;
  for (const [name, value] of Object.entries(context.colors)) {
    if (value) root.style.setProperty(`--dx-${name}`, value);
  }
}

let connected: App | null = null;

/** Start talking to the app. Call once; later calls give the same connection. */
export function connect(): App {
  if (connected) return connected;
  let next = 1;
  let context = FALLBACK;
  const waiting = new Map<number, { resolve(value: unknown): void; reject(error: AppError): void }>();
  const listeners = new Set<(context: Context) => void>();
  const stopListeners = new Set<() => void>();
  const projectListeners = new Set<() => void>();
  const phoneListeners = new Set<(state: PhoneState) => void>();

  window.addEventListener("message", (event) => {
    if (event.source !== window.parent) return;
    const m = event.data as { dx?: string; id?: number; result?: unknown; error?: { code: string; message: string }; event?: string; data?: Context };
    if (!m || m.dx !== DX) return;
    if (m.event === "context" && m.data) {
      context = m.data;
      apply(context);
      listeners.forEach((l) => l(context));
      return;
    }
    if (m.event === "stop") {
      stopListeners.forEach((l) => l());
      return;
    }
    if (m.event === "project") {
      projectListeners.forEach((l) => l());
      return;
    }
    if (m.event === "phone" && m.data) {
      const state = m.data as unknown as PhoneState;
      phoneListeners.forEach((l) => l(state));
      return;
    }
    if (typeof m.id !== "number") return;
    const call = waiting.get(m.id);
    if (!call) return;
    waiting.delete(m.id);
    if (m.error) call.reject(new AppError(m.error.code, m.error.message));
    else call.resolve(m.result);
  });

  const call = <T>(method: string, params?: unknown) =>
    new Promise<T>((resolve, reject) => {
      const id = next++;
      waiting.set(id, { resolve: resolve as (v: unknown) => void, reject });
      window.parent.postMessage({ dx: DX, id, method, params: params ?? null }, "*");
    });

  // Esc is STOP everywhere in the app; the app cannot see keys pressed in this page.
  window.addEventListener(
    "keydown",
    (event) => {
      if (event.key === "Escape") void call("app.stop");
    },
    true,
  );

  connected = {
    context: () => context,
    onStop: (listener) => {
      stopListeners.add(listener);
      return () => stopListeners.delete(listener);
    },
    onContext: (listener) => {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
    onProjectChange: (listener) => {
      projectListeners.add(listener);
      return () => projectListeners.delete(listener);
    },
    call,
    project: () => call<Project>("project.info"),
    savePoint: (point) => call<void>("points.save", point),
    saveProgram: (program) => call<Program>("programs.save", program),
    openProgram: (id) => call<void>("programs.open", { id }),
    load: <T>() => call<T | null>("storage.get"),
    save: (value) => call<void>("storage.set", { value }),
    readDrawing: (fileName, text, width, detail) => call("paths.parse", { fileName, text, width, detail }),
    drawingProgram: (request) => call<Drawing>("paths.program", request),
    stop: () => void call("app.stop"),
    dryRun: (request) => call<DryRunReport>("programs.dryRun", request),
    showPath: async (path) => {
      await call("view.show", path);
    },
    visionJobs: () => call<VisionJobInfo[]>("vision.jobs"),
    picture: (job) => call<Picture>("vision.picture", { job }),
    visionFound: (job) => call<FoundPicture>("vision.found", { job }),
    journalPicture: async (path) => (await call<{ dataUrl: string }>("journal.picture", { path })).dataUrl,
    journal: (from, to) => call("journal.report", { from, to }),
    devices: () => call<DeviceInfo[]>("devices.list"),
    deviceLog: (options) => call("devices.log", options ?? {}),
    variables: {
      list: (prefix) => call<Variable[]>("variables.list", { prefix }),
      get: (name) => call<Variable>("variables.get", { name }),
      set: (name, value, persistent) => call<void>("variables.set", { name, value, persistent: persistent ?? false }),
    },
    files: {
      list: (path) => call<FileEntry[]>("files.list", { path: path ?? "" }),
      read: (path, encoding) => call<Body>("files.read", { path, encoding: encoding ?? "text" }),
      write: (path, body, append) => call<{ size: number }>("files.write", { path, ...body, append: append ?? false }),
      delete: (path) => call<void>("files.delete", { path }),
      open: async (extensions, encoding) => {
        const r = await call<(Body & { name: string }) | { cancelled: true }>("files.open", { extensions: extensions ?? [], encoding: encoding ?? "text" });
        return "cancelled" in r ? null : r;
      },
      save: async (name, body) => {
        const r = await call<{ name: string } | { cancelled: true }>("files.save", { name, ...body });
        return "cancelled" in r ? null : r;
      },
      export: async (from) => {
        const r = await call<{ files: number } | { cancelled: true }>("files.export", { from: from ?? "" });
        return "cancelled" in r ? null : r;
      },
    },
    fetch: (url, options) => call<FetchAnswer>("net.fetch", { url, ...options }),
    controlState: () => call<ControlState>("control.state"),
    act: (device, action) => call("control.act", { device, action }),
    run: (program, device) => call("control.run", { program, device: device ?? null }),
    stopProgram: (program) => call("control.stopProgram", { program }),
    helperState: () => call("helper.state"),
    helper: (path, options) => call<FetchAnswer>("helper.fetch", { path, ...options }),
    useFinder: (job, classes, minConfidence) => call<FinderJob>("vision.useFinder", { job, classes, minConfidence: minConfidence ?? null }),
    phone: {
      open: (options) => call<PhoneState>("phone.open", options ?? {}),
      close: () => call<PhoneState>("phone.close"),
      state: () => call<PhoneState>("phone.state"),
      zero: () => call<PhoneState>("phone.zero"),
      drive: (request) => call<PhoneState>("phone.drive", request),
      sheet: (options) => call<PhoneState>("phone.sheet", options),
      stopDrive: () => call<PhoneState>("phone.stopDrive"),
      onChange: (listener) => {
        phoneListeners.add(listener);
        return () => phoneListeners.delete(listener);
      },
    },
  };
  void call<Context>("app.context").then((c) => {
    context = c;
    apply(c);
    listeners.forEach((l) => l(c));
  });
  return connected;
}
