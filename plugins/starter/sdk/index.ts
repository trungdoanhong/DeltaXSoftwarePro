// Delta X Software Pro plugin SDK: the calls a plugin page makes to the app, typed.
//
// A plugin page runs in a sealed frame. It has no network and cannot reach the app's
// window; it talks to the app only through `postMessage`, which this file wraps:
//
//   import { connect } from "../sdk";
//   const app = connect();
//   const project = await app.project();          // needs "project.read"
//   await app.saveProgram({ name, source });      // needs "programs.write"
//
// `connect()` also keeps the page in the app's language and colours (CSS variables
// `--dx-<token>` on <html>, and `data-theme="light|dark"`) and passes Esc on to the app as
// STOP, as everywhere in the app.

export const SDK = 1;
const DX = "plugin/1";

export type Pt = [number, number];

export interface Workspace {
  radius: number;
  zMin: number;
  zMax: number;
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
}

export interface Project {
  name: string;
  robots: Robot[];
  points: Point[];
}

export interface Context {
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
  const projectListeners = new Set<() => void>();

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
    if (m.event === "project") {
      projectListeners.forEach((l) => l());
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
  };
  void call<Context>("app.context").then((c) => {
    context = c;
    apply(c);
    listeners.forEach((l) => l(c));
  });
  return connected;
}
