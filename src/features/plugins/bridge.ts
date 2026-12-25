// The calls of a plugin page, as messages between its sealed frame and the app's window.
//
// The page posts `{ dx: "plugin/1", id, method, params }` to its parent; the window answers
// `{ dx, id, result }` or `{ dx, id, error: { code, message } }`, and tells it the language,
// the theme and the colours with `{ dx, event: "context", data }`. Calls that read or change
// the project go to the core (`pluginCall`), which checks the plugin's permissions; the
// helpers of the path tools (read an SVG, write the drawing program) run here, change
// nothing and need none. `files.open`, `files.save` and `files.export` show the system's
// dialog here first: the core then gets the path the user picked (`picked.*`), which a page
// cannot send itself. The `phone.*` calls (permission `phone`; `phone.drive` also
// `devices.control`) are the window's: the phone's link and drive live here, not in the core.
// Pure: the frame gives it a `Host`. OWNER: ui-plugins.

import type { ApiError, DryRunReport, PluginInfo, Workspace } from "../../api/types";
import { MAX_POINTS, drawingProgram, drawingReach, drawingSeconds, drawingStats, drawingKind, parseDrawing, type DrawLayer, type Surface } from "../paths/drawing";
import { orderStrokes, placeDrawing, type Pt } from "../paths/geometry";
import { readScene, type DryScene } from "../dryview/load";
import { CORE_CALLS } from "./calls";

export const DX = "plugin/1";

/** The largest message a page may send (a photo turned into lines is big). */
export const MAX_MESSAGE = 16 * 1024 * 1024;
/** Points a plugin's drawing program may have: more than the app's own dialog allows. */
export const MAX_PLUGIN_POINTS = 8 * MAX_POINTS;

/** Tokens of `styles/tokens.css` a page gets (as `--dx-<token>`), to look like the app. */
export const PAGE_COLORS = [
  "bg", "bg-sunken", "bg-elev", "bg-hover", "bg-selected", "border", "border-strong",
  "text", "text-2", "text-3", "accent", "accent-fg", "accent-bg",
  "success", "warning", "danger", "font-ui", "font-mono", "radius",
  "font-size", "font-size-sm", "font-size-xs", "font-size-lg", "h-control", "gap-sm",
] as const;

export interface PluginRequest {
  dx: typeof DX;
  id: number;
  method: string;
  params?: unknown;
}

export type PluginReply = { dx: typeof DX; id: number; result: unknown } | { dx: typeof DX; id: number; error: ApiError };

export interface PluginContext {
  inlineReplay?: boolean;
  sdk: number;
  language: "en" | "vi";
  theme: "light" | "dark";
  /** The app's colours, as CSS values by token name (`bg`, `fg`, `accent`…). */
  colors: Record<string, string>;
}

type Translate = (key: string, vars?: Record<string, string | number>) => string;

export interface Host {
  plugin: PluginInfo;
  context(): PluginContext;
  /** `api.pluginCall`: the core checks the permission. */
  core(method: string, params: unknown): Promise<unknown>;
  /** Programs are written in the language of the app. */
  t: Translate;
  /** Show a program in the editor. */
  openProgram(id: string): void;
  /** STOP, as the top-bar button: the page sends it for Esc, which the window cannot see while the page has the keyboard. */
  stop(): void;
  /** The system's dialogs, for `files.pick`; absent where there are none. */
  pickOpen?(extensions: string[]): Promise<string | null>;
  pickSave?(name: string, extension: string): Promise<string | null>;
  pickFolder?(): Promise<string | null>;
  /** Play a dry run, or a planned path, on the robot in the 3D view (`view.draw`, which the core checked). */
  inlineReplay?(scene: DryScene | null): void;
  showDryRun?(report: DryRunReport, name: string, device: string | null, scene: DryScene | null): void;
  showPath?(path: ShownPath): void;
  /** The `phone.*` calls (`features/phone/forPlugins.ts`); absent where there is no phone link. */
  phone?(method: string, params: Record<string, unknown>): Promise<unknown>;
}

/** The phone's calls, and what each needs besides `phone`. */
export const PHONE_CALLS: Record<string, "devices.control" | null> = {
  "phone.open": null,
  "phone.close": null,
  "phone.state": null,
  "phone.zero": null,
  "phone.sheet": null,
  "phone.drive": "devices.control",
  "phone.stopDrive": null,
};

/** What the core gives back for `view.show`. */
export interface ShownPath {
  device: string;
  name: string;
  points: { x: number; y: number; z: number; tool?: boolean }[];
}

/** A message from a page, or null for anything else. */
export function parseRequest(data: unknown): PluginRequest | null {
  if (typeof data !== "object" || data === null) return null;
  const m = data as Record<string, unknown>;
  if (m.dx !== DX || typeof m.method !== "string" || typeof m.id !== "number" || !Number.isFinite(m.id)) return null;
  if (m.method.length > 64) return null;
  return { dx: DX, id: m.id, method: m.method, params: m.params };
}

/** What a page may ask the core for; `picked.*` are only the window's. */
const CORE = new Set(Object.keys(CORE_CALLS));

function problem(code: ApiError["code"], message: string): ApiError {
  return { code, message };
}

function asError(e: unknown): ApiError {
  if (typeof e === "object" && e !== null && "code" in e && "message" in e) return e as ApiError;
  return problem("internal", e instanceof Error ? e.message : String(e));
}

const isNumber = (v: unknown): v is number => typeof v === "number" && Number.isFinite(v);

/** A list of strokes from a page: at least two finite points each. */
export function readStrokes(value: unknown, max = MAX_PLUGIN_POINTS): Pt[][] {
  if (!Array.isArray(value)) throw problem("invalidArgument", "strokes must be a list of lists of [x, y]");
  let count = 0;
  const strokes: Pt[][] = [];
  for (const stroke of value) {
    if (!Array.isArray(stroke)) throw problem("invalidArgument", "a stroke must be a list of [x, y]");
    const points: Pt[] = [];
    for (const p of stroke) {
      if (!Array.isArray(p) || !isNumber(p[0]) || !isNumber(p[1])) throw problem("invalidArgument", "a point is [x, y] in mm");
      points.push([p[0], p[1]]);
    }
    count += points.length;
    if (count > max) throw problem("invalidArgument", `a drawing has at most ${max} points`);
    if (points.length >= 2) strokes.push(points);
  }
  return strokes;
}

function num(params: Record<string, unknown>, key: string, fallback?: number): number {
  const value = params[key] ?? fallback;
  if (!isNumber(value)) throw problem("invalidArgument", `${key} must be a number`);
  return value;
}

/** `paths.parse`: an SVG or DXF text as strokes in mm, centred on 0, Y up. */
function parse(params: Record<string, unknown>) {
  const fileName = String(params.fileName ?? "");
  const text = params.text;
  if (typeof text !== "string") throw problem("invalidArgument", "text must be the file's text");
  const kind = drawingKind(fileName, text);
  if (!kind) throw problem("unsupported", "only SVG and DXF drawings can be read");
  const drawing = parseDrawing(kind, text);
  const width = num(params, "width", 100);
  const detail = num(params, "detail", 0.2);
  if (width <= 0 || detail <= 0) throw problem("invalidArgument", "width and detail must be above 0");
  const strokes = placeDrawing(drawing, { width, centerX: 0, centerY: 0, rotation: 0, detail });
  return { strokes, skipped: drawing.skipped };
}

function readSurface(value: unknown): Surface | null {
  if (value == null) return null;
  const s = value as Record<string, unknown>;
  return { x0: num(s, "x0"), y0: num(s, "y0"), sx: num(s, "sx"), sy: num(s, "sy") };
}

function readWorkspace(value: unknown): Workspace | null {
  if (value == null) return null;
  const w = value as Record<string, unknown>;
  return { radius: num(w, "radius"), zMin: num(w, "zMin"), zMax: num(w, "zMax"), w: null, u: null, v: null };
}

/**
 * `paths.program`: the GScript that draws groups of strokes (one pen each), with the app's
 * drawing program: the same heights, speeds and checks as "Draw from SVG / DXF".
 */
function program(params: Record<string, unknown>, t: Translate) {
  const groups = params.layers;
  if (!Array.isArray(groups) || groups.length === 0) throw problem("invalidArgument", "layers must be a list of { name, strokes }");
  if (groups.length > 12) throw problem("invalidArgument", "at most 12 pens");
  const start = params.from && Array.isArray(params.from) && isNumber(params.from[0]) && isNumber(params.from[1]) ? (params.from as Pt) : ([0, 0] as Pt);
  const order = params.order !== false;
  let at: Pt = start;
  let budget = MAX_PLUGIN_POINTS;
  const strokes: Pt[][] = [];
  const layers: DrawLayer[] = [];
  for (const group of groups as Record<string, unknown>[]) {
    const own = readStrokes(group?.strokes, budget);
    budget -= own.reduce((n, s) => n + s.length, 0);
    const ordered = order ? orderStrokes(own, at) : own;
    if (ordered.length > 0) at = ordered[ordered.length - 1][ordered[ordered.length - 1].length - 1];
    strokes.push(...ordered);
    layers.push({ name: String(group?.name ?? ""), strokes: ordered.length });
  }
  const drawZ = num(params, "drawZ");
  const travelZ = num(params, "travelZ");
  const drawSpeed = num(params, "drawSpeed", 40);
  const travelSpeed = num(params, "travelSpeed", 120);
  if (travelZ <= drawZ) throw problem("invalidArgument", "travelZ must be above drawZ");
  if (drawSpeed <= 0 || travelSpeed <= 0) throw problem("invalidArgument", "speeds must be above 0");
  const surface = readSurface(params.surface);
  const penChange = params.penChange == null ? null : { x: num(params.penChange as Record<string, unknown>, "x"), y: num(params.penChange as Record<string, unknown>, "y") };
  const simulator = typeof params.simulator === "string" && /^[A-Za-z_][A-Za-z0-9_]*$/.test(params.simulator) ? params.simulator : null;
  const source = String(params.title ?? "drawing").replace(/[\r\n]+/g, " ").slice(0, 80);
  const text = drawingProgram(t, strokes, {
    source,
    drawZ,
    travelZ,
    drawSpeed,
    travelSpeed,
    tool: null,
    belt: null,
    surface,
    layers,
    penChange,
    simulator,
    robot: typeof params.robot === "string" ? params.robot : null,
  });
  const stats = drawingStats(strokes);
  const lift = Math.abs(travelZ - drawZ);
  const workspace = readWorkspace(params.workspace);
  const reach = drawingReach(strokes, workspace, drawZ, travelZ);
  return { source: text, strokes, layers, stats, seconds: drawingSeconds(stats, drawSpeed, travelSpeed, lift), reach };
}

function mayPick(host: Host) {
  if (!host.plugin.manifest.permissions.includes("files.pick")) {
    throw problem("permissionDenied", `plugin ${host.plugin.manifest.id} was not given "files.pick", which shows a file dialog`);
  }
}

const cancelled = () => ({ cancelled: true });

/** `phone.*`: the plugin was given `phone` (and `devices.control` to drive). */
async function phone(method: string, params: Record<string, unknown>, host: Host): Promise<unknown> {
  const has = host.plugin.manifest.permissions;
  if (!has.includes("phone")) throw problem("permissionDenied", `plugin ${host.plugin.manifest.id} was not given "phone", which links a phone`);
  const also = PHONE_CALLS[method];
  if (also && !has.includes(also)) throw problem("permissionDenied", `plugin ${host.plugin.manifest.id} was not given "${also}", which lets the phone move a robot`);
  if (!host.phone) throw problem("unsupported", "there is no phone link here");
  return host.phone(method, params);
}

/** `files.open`, `files.save`, `files.export`: the user picks in the system's dialog, then the core reads or writes there. */
async function picked(method: string, params: Record<string, unknown>, host: Host): Promise<unknown> {
  mayPick(host);
  if (method === "files.open") {
    const extensions = Array.isArray(params.extensions) ? params.extensions.filter((e): e is string => typeof e === "string").slice(0, 20) : [];
    const path = host.pickOpen ? await host.pickOpen(extensions) : null;
    if (!path) return cancelled();
    const read = (await host.core("picked.read", { path, encoding: params.encoding === "base64" ? "base64" : "text" })) as Record<string, unknown>;
    return { ...read, name: path.split(/[\\/]/).pop() };
  }
  if (method === "files.save") {
    const name = typeof params.name === "string" && params.name.trim() ? params.name.trim() : "file.txt";
    const extension = name.includes(".") ? name.split(".").pop()! : "txt";
    const path = host.pickSave ? await host.pickSave(name, extension) : null;
    if (!path) return cancelled();
    await host.core("picked.write", { path, text: params.text, base64: params.base64 });
    return { name: path.split(/[\\/]/).pop() };
  }
  const to = host.pickFolder ? await host.pickFolder() : null;
  if (!to) return cancelled();
  return host.core("picked.export", { from: typeof params.from === "string" ? params.from : "", to });
}

/** Answer one call of a page. Never throws: a failure is an `error` reply. */
export async function answer(request: PluginRequest, host: Host): Promise<PluginReply> {
  const { id, method } = request;
  const params = (request.params ?? {}) as Record<string, unknown>;
  try {
    let result: unknown;
    if (method === "app.stop") {
      host.stop();
      result = null;
    } else if (method === "app.context") {
      result = host.context();
    } else if (method === "paths.parse") {
      result = parse(params);
    } else if (method === "paths.program") {
      result = program(params, host.t);
    } else if (method === "programs.open") {
      if (typeof params.id !== "string") throw problem("invalidArgument", "id must be a program id");
      host.openProgram(params.id);
      result = null;
    } else if (method === "files.open" || method === "files.save" || method === "files.export") {
      result = await picked(method, params, host);
    } else if (Object.hasOwn(PHONE_CALLS, method)) {
      result = await phone(method, params, host);
    } else if (CORE.has(method)) {
      // Only the axial tool length affects the twin. Scene geometry stays in the window.
      let scene: DryScene | null = null;
      let sent = request.params ?? null;
      if (method === "programs.dryRun" && params.scene != null) {
        if (!params.show) throw problem("invalidArgument", "scene goes with show: true");
        try {
          scene = readScene(params.scene);
        } catch (e) {
          throw problem("invalidArgument", e instanceof Error ? e.message : String(e));
        }
        const { scene: _drawn, inline: _inline, ...rest } = params;
        sent = scene?.weld ? { ...rest, previewToolLength: scene.weld.torchLength } : rest;
      }
      result = await host.core(method, sent);
      // Shown only after the core allowed it.
      if (method === "view.show") host.showPath?.(result as ShownPath);
      if (method === "programs.dryRun" && params.show) {
        const name = typeof params.name === "string" ? params.name : host.plugin.manifest.name.en;
        if (params.inline === true && host.inlineReplay) host.inlineReplay(scene);
        else host.showDryRun?.(result as DryRunReport, name, typeof params.device === "string" ? params.device : null, scene);
      }
    } else {
      throw problem("unsupported", `${JSON.stringify(method)} is not a plugin call`);
    }
    return { dx: DX, id, result: result ?? null };
  } catch (e) {
    return { dx: DX, id, error: asError(e) };
  }
}

/** The plugin's own text in the app's language, falling back to English. */
export function localText(texts: Record<string, string>, lang: string): string {
  return texts[lang] ?? texts.en ?? Object.values(texts)[0] ?? "";
}
