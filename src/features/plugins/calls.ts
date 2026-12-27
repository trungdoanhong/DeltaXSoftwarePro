// What the core checks and does when a plugin page calls into the project
// (`crates/deltax-core/src/plugins.rs`), in TypeScript: for the browser mock of the app and
// for the stand-in app of the plugin starter kit (`plugins/devhost`), which must answer a
// page the way the app does. The project itself is reached through a `ProjectAccess`.
// OWNER: ui-plugins.

import { effectiveWorkspace } from "../../api/geometry";
import type { ApiError, DeviceInfo, ErrorCode, ProfileInfo, VarEntry } from "../../api/types";
import type { PluginManifest, PluginPermission } from "../../api/pluginTypes";

/** `com.example.draw`: lowercase words with dots. */
export const PLUGIN_ID = /^[a-z0-9][a-z0-9-]*(\.[a-z0-9][a-z0-9-]*)+$/;
export const PLUGIN_VERSION = /^\d{1,9}\.\d{1,9}\.\d{1,9}(-[0-9A-Za-z]+(\.[0-9A-Za-z]+)*)?$/;
/** How the names of a plugin's taught points begin: `Art`. */
export const PLUGIN_NAMESPACE = /^[A-Z][A-Za-z0-9]{1,15}$/;
/** What a plugin keeps for one project. */
export const MAX_PLUGIN_STORAGE = 1024 * 1024;

/** The calls a page makes that the core answers, and the permission each needs. */
export const CORE_CALLS: Record<string, PluginPermission | null> = {
  "project.info": "project.read",
  "points.save": "points.write",
  "programs.save": "programs.write",
  "storage.get": null,
  "storage.set": null,
  // Try and show (stage 35): nothing moves.
  "programs.dryRun": "programs.try",
  "view.show": "view.draw",
  // Data (stage 24): reads and keeps data, moves nothing.
  "vision.jobs": "camera.read",
  "vision.picture": "camera.read",
  "vision.found": "camera.read",
  "journal.picture": "camera.read",
  "journal.report": "journal.read",
  "devices.list": "devices.read",
  "devices.log": "devices.read",
  "variables.list": "variables.read",
  "variables.get": "variables.read",
  "variables.set": "variables.write",
  "files.list": "files",
  "files.read": "files",
  "files.write": "files",
  "files.delete": "files",
  "net.fetch": "network",
  // Control (stage 25): only while its switch is on.
  "control.state": "devices.control",
  "control.act": "devices.control",
  "control.run": "devices.control",
  "control.stopProgram": "devices.control",
  // Helper (stage 26).
  "helper.state": "helper",
  "helper.fetch": "helper",
  "vision.useFinder": "helper",
};

/**
 * Calls only the window's side of the bridge makes, never a page: a file or folder the user
 * picked in the system's dialog (a page cannot name a path on the computer itself), and the
 * robot following the phone (the window's drive keeps its rules).
 */
export const WINDOW_CALLS: Record<string, PluginPermission[]> = {
  "picked.read": ["files.pick"],
  "picked.write": ["files.pick"],
  "picked.export": ["files.pick", "files"],
  "phone.follow": ["phone", "devices.control"],
};

/** The most one call reads or writes (a page's message is at most 16 MB). */
export const MAX_PLUGIN_CHUNK = 12 * 1024 * 1024;

/** `https://host`, `http://host:port` as a plugin's manifest may name it, or null. */
export function networkOrigin(address: string): string | null {
  const text = address.trim().replace(/\/+$/, "").toLowerCase();
  const m = /^(https?):\/\/([a-z0-9.-]+|\[[0-9a-f:]+\])(?::(\d{1,5}))?$/.exec(text);
  if (!m) return null;
  if (m[3] !== undefined && (Number(m[3]) < 1 || Number(m[3]) > 65535)) return null;
  return m[3] !== undefined ? `${m[1]}://${m[2]}:${m[3]}` : `${m[1]}://${m[2]}`;
}

/** Whether `url` is at one of `allowed`, compared as origins (scheme, host, port). */
export function urlAllowed(url: string, allowed: readonly string[]): boolean {
  let parsed: URL;
  try {
    parsed = new URL(url);
  } catch {
    return false;
  }
  if ((parsed.protocol !== "http:" && parsed.protocol !== "https:") || parsed.username || parsed.password) return false;
  return allowed.some((origin) => {
    try {
      return new URL(origin).origin === parsed.origin;
    } catch {
      return false;
    }
  });
}

/** A path inside a plugin's own folder: `a/b.txt`, no `..`, no leading `/` or `.`. */
export function plainPath(path: string): boolean {
  const p = path.trim();
  return (
    p.length > 0 &&
    p.length <= 240 &&
    !p.startsWith("/") &&
    !p.includes("\\") &&
    p.split("/").every((part) => part !== "" && part !== "." && part !== ".." && !part.startsWith(".") && !/[:*?"<>|\u0000-\u001f]/.test(part))
  );
}

export function toBase64(bytes: Uint8Array): string {
  let binary = "";
  for (let i = 0; i < bytes.length; i += 0x8000) binary += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
  return btoa(binary);
}

export function fromBase64(text: string): Uint8Array {
  const binary = atob(text.trim());
  const out = new Uint8Array(binary.length);
  for (let i = 0; i < binary.length; i++) out[i] = binary.charCodeAt(i);
  return out;
}

const MARK = "; Made by the plugin ";

/** The first line of a program a plugin saved: only such a program is replaced by it. */
export function programMark(id: string): string {
  return `${MARK}${id}. Saving it again from the plugin replaces this program.`;
}

/** Whether a program's text begins with plugin `id`'s mark. */
export function madeBy(source: string, id: string): boolean {
  const first = (source.split("\n")[0] ?? "").trim();
  if (!first.startsWith(MARK + id)) return false;
  const rest = first.slice(MARK.length + id.length);
  return rest === "" || rest === "." || rest.startsWith(". ");
}

function refuse(code: ErrorCode, message: string): never {
  const error: ApiError = { code, message };
  throw error;
}

export interface PluginRobot {
  id: string;
  name: string;
  model: string;
  modelName: string | null;
  connected: boolean;
  simulated: boolean;
  homed: boolean;
  workspace: { radius: number; zMin: number; zMax: number } | null;
  position: { x: number; y: number; z: number } | null;
  /** A six-joint arm: it has named tools and work frames (empty on other robots). */
  arm?: boolean;
  tools?: { name: string; length: number; offset?: [number, number] | null; mass?: number | null }[];
  toolName?: string | null;
  frames?: { name: string; origin: [number, number, number]; xPoint: [number, number, number]; planePoint: [number, number, number] }[];
  frameName?: string | null;
}

export interface PluginProjectView {
  name: string;
  robots: PluginRobot[];
  points: { name: string; x: number; y: number; z: number }[];
}

/** The project as `project.info` answers it (`plugin_project_view` in the core). */
export function pluginProjectView(name: string, devices: readonly DeviceInfo[], profiles: readonly ProfileInfo[], vars: readonly VarEntry[]): PluginProjectView {
  const robots = devices
    .filter((d) => d.config.kind === "robot")
    .map((d): PluginRobot => {
      const profile = profiles.find((p) => p.id === d.config.profile);
      const w = effectiveWorkspace(profile?.workspace ?? null, d.config.options.workspace ?? null);
      const connected = d.connection === "connected";
      const robot = d.state.robot;
      return {
        id: d.config.id,
        name: d.config.name,
        model: d.config.profile,
        modelName: profile?.name ?? null,
        connected,
        simulated: d.config.link.type === "simulated",
        homed: robot?.homed === "homed",
        workspace: w ? { radius: w.radius, zMin: w.zMin, zMax: w.zMax } : null,
        position: connected && robot?.position ? { x: robot.position.x, y: robot.position.y, z: robot.position.z } : null,
        arm: profile?.joints?.length === 6,
        tools: d.config.options.tools ?? [],
        toolName: d.config.options.toolName ?? null,
        frames: d.config.options.frames ?? [],
        frameName: d.config.options.frameName ?? null,
      };
    });
  const points = vars.flatMap((v) => (v.value.type === "point3" ? [{ name: v.name, x: v.value.value.x, y: v.value.value.y, z: v.value.value.z }] : []));
  return { name, robots, points };
}

export interface SavedProgram {
  id: string;
  name: string;
}

/** What a stand-in for the core plays of the calls beyond the first ones; a missing one is refused as not played. */
export interface RightsAccess {
  visionJobs(): Promise<unknown[]>;
  /** `{ job, name, width, height, jpeg, at }`. */
  visionPicture(job: string): Promise<unknown>;
  /** `visionPicture` and `parts`: what the job's own finder sees, in pixels of the picture. */
  visionFound(job: string): Promise<unknown>;
  /** Vision job `job` finds its parts with plugin `id`'s finder, one part per class. */
  useFinder(id: string, job: string, classes: string[], minConfidence: number | null): Promise<unknown>;
  /** How the helper program of plugin `id` runs; null when none runs. */
  helperState(id: string): Promise<unknown>;
  /** Where the helper program of plugin `id` answers (`http://127.0.0.1:port`), or null. */
  helperUrl(id: string): string | null;
  journalPicture(path: string): Promise<string>;
  journalReport(from: number, to: number): Promise<unknown>;
  devicesList(): Promise<unknown[]>;
  devicesLog(args: { afterSeq?: number; device?: string; limit?: number }): Promise<unknown>;
  variablesList(prefix?: string): Promise<unknown[]>;
  variableGet(name: string): Promise<unknown>;
  variableSet(name: string, value: unknown, persistent: boolean): Promise<void>;
  fetch(url: string, init: { method: string; headers: Record<string, string>; body?: Uint8Array; timeoutMs: number }): Promise<{ status: number; headers: Record<string, string>; body: Uint8Array }>;
  /** Whether the person at the computer let plugin `id` control the cell now. */
  controlAllowed(id: string): boolean;
  cell(): Promise<unknown>;
  act(id: string, device: string, action: unknown): Promise<unknown>;
  run(id: string, program: string, device: string | null): Promise<unknown>;
  stopProgram(id: string, program: string): Promise<unknown>;
  /** The robot follows the phone for plugin `id`; the lease of the follow. */
  follow(id: string, request: { device: string; feed: number | null }): Promise<unknown>;
  /** Other plugins' namespaces: their taught points are theirs. */
  namespaces(): { id: string; namespace: string }[];
  /** A dry run, as `api.dryRun` takes it. */
  dryRun(request: Record<string, unknown>): Promise<unknown>;
  /** The text of program `id`, or null when there is none. */
  programSource(id: string): Promise<string | null>;
}

/** The most points of a path a plugin shows in the 3D view (`MAX_SHOWN_POINTS` in the core). */
export const MAX_SHOWN_POINTS = 3000;

/** `view.show`: the path checked, given back for the window to draw. */
async function shownPath(p: Record<string, unknown>, project: ProjectAccess): Promise<unknown> {
  const device = typeof p.device === "string" ? p.device : "";
  if (!(await project.view()).robots.some((r) => r.id === device)) refuse("notFound", `robot ${device}`);
  const points = Array.isArray(p.points) ? p.points : [];
  if (points.length < 2 || points.length > MAX_SHOWN_POINTS) refuse("invalidArgument", `a path has 2 to ${MAX_SHOWN_POINTS} points`);
  const out = points.map((q) => {
    const r = (q ?? {}) as Record<string, unknown>;
    const [x, y, z] = [r.x, r.y, r.z];
    if (![x, y, z].every((v) => typeof v === "number" && Number.isFinite(v) && Math.abs(v) < 1e6)) {
      refuse("invalidArgument", "a path's points need finite x, y and z");
    }
    return typeof r.tool === "boolean" ? { x, y, z, tool: r.tool } : { x, y, z };
  });
  const name = typeof p.name === "string" ? p.name : "";
  if ([...name].length > 60) refuse("invalidArgument", "a path's name has at most 60 characters");
  return { device, name, points: out };
}

/** The project as a plugin's calls reach it. */
export interface ProjectAccess {
  /** The open project's identity: a plugin keeps its own data per project. */
  key(): string;
  view(): Promise<PluginProjectView>;
  hasDevice(id: string): boolean;
  setPoint(name: string, x: number, y: number, z: number): Promise<void>;
  /** The program of that name, compared without case and surrounding spaces. */
  findProgram(name: string): Promise<{ id: string; source: string } | null>;
  isRunning(programId: string): boolean;
  createProgram(name: string, source: string): Promise<SavedProgram & { defaultDevice?: string | null }>;
  saveProgram(id: string, source: string): Promise<SavedProgram & { defaultDevice?: string | null }>;
  setProgramDevice(id: string, device: string): Promise<SavedProgram>;
  storage: Pick<Map<string, unknown>, "get"> & { set(key: string, value: unknown): unknown };
  /** The plugins' own folders, in memory: `<project key>|<plugin id>|<path>` → bytes. */
  files?: Map<string, Uint8Array>;
  rights?: Partial<RightsAccess>;
}

async function saveProgram(id: string, params: Record<string, unknown>, project: ProjectAccess): Promise<SavedProgram> {
  const name = typeof params.name === "string" ? params.name.trim() : "";
  if (!name || name.length > 80) refuse("invalidArgument", "a program name is 1 to 80 characters");
  if (typeof params.source !== "string") refuse("invalidArgument", "programs.save: source is a text");
  const device = typeof params.device === "string" ? params.device : null;
  if (device && !project.hasDevice(device)) refuse("notFound", `device ${device} not found`);
  const source = `${programMark(id)}\n${params.source}`;
  const existing = await project.findProgram(name);
  let meta: SavedProgram & { defaultDevice?: string | null };
  if (existing) {
    if (!madeBy(existing.source, id)) refuse("conflict", `the program "${name}" was not made by this plugin; choose another name`);
    if (project.isRunning(existing.id)) refuse("busy", `program ${existing.id} is running; stop it first`);
    meta = await project.saveProgram(existing.id, source);
  } else {
    meta = await project.createProgram(name, source);
  }
  if (device && meta.defaultDevice !== device) meta = await project.setProgramDevice(meta.id, device);
  return meta;
}

function played<K extends keyof RightsAccess>(project: ProjectAccess, name: K): RightsAccess[K] {
  const f = project.rights?.[name];
  if (!f) refuse("unsupported", `this stand-in for the app does not play ${name} yet`);
  return f as RightsAccess[K];
}

function decodeBody(p: Record<string, unknown>): Uint8Array {
  if (typeof p.text === "string" && typeof p.base64 === "string") refuse("invalidArgument", "give text or base64, not both");
  if (typeof p.text === "string") return new TextEncoder().encode(p.text);
  if (typeof p.base64 === "string") return fromBase64(p.base64);
  return new Uint8Array();
}

function encodeBody(bytes: Uint8Array, encoding: unknown): Record<string, unknown> {
  return encoding === "base64" ? { base64: toBase64(bytes) } : { text: new TextDecoder().decode(bytes) };
}

function ownPath(path: unknown): string {
  const p = typeof path === "string" ? path.trim() : "";
  if (!plainPath(p)) refuse("invalidArgument", `${JSON.stringify(path)} is not a path in the plugin's folder (a/b.txt: no .., no leading / or .)`);
  return p;
}

async function filesCall(id: string, method: string, p: Record<string, unknown>, project: ProjectAccess): Promise<unknown> {
  const files = project.files;
  if (!files) refuse("unsupported", "this stand-in for the app keeps no plugin files");
  const prefix = `${project.key()}|${id}|`;
  if (method === "files.list") {
    const dir = p.path == null || p.path === "" || p.path === "." ? "" : `${ownPath(p.path)}/`;
    const seen = new Map<string, { name: string; dir: boolean; size: number; modified: null }>();
    for (const [key, bytes] of files) {
      if (!key.startsWith(prefix + dir)) continue;
      const rest = key.slice(prefix.length + dir.length);
      const [name, ...more] = rest.split("/");
      const entry = seen.get(name) ?? { name, dir: more.length > 0, size: 0, modified: null };
      if (more.length === 0) entry.size = bytes.length;
      seen.set(name, entry);
    }
    return [...seen.values()].sort((a, b) => a.name.localeCompare(b.name));
  }
  const path = ownPath(p.path);
  if (method === "files.read") {
    const bytes = files.get(prefix + path);
    if (!bytes) refuse("notFound", `no file ${path}`);
    if (bytes.length > MAX_PLUGIN_CHUNK) refuse("invalidArgument", "the file is larger than 12 MB");
    return encodeBody(bytes, p.encoding);
  }
  if (method === "files.write") {
    const bytes = decodeBody(p);
    if (bytes.length > MAX_PLUGIN_CHUNK) refuse("invalidArgument", "one write is at most 12 MB (append the rest)");
    const old = p.append === true ? (files.get(prefix + path) ?? new Uint8Array()) : new Uint8Array();
    const next = new Uint8Array(old.length + bytes.length);
    next.set(old);
    next.set(bytes, old.length);
    files.set(prefix + path, next);
    return { size: next.length };
  }
  let removed = false;
  for (const key of [...files.keys()]) {
    if (key === prefix + path || key.startsWith(`${prefix}${path}/`)) {
      files.delete(key);
      removed = true;
    }
  }
  if (!removed) refuse("notFound", `no file ${path}`);
  return null;
}

async function fetchCall(manifest: PluginManifest, url: string, p: Record<string, unknown>, project: ProjectAccess): Promise<unknown> {
  let body = decodeBody(p);
  if (typeof p.file === "string") {
    if (!manifest.permissions.includes("files")) refuse("permissionDenied", `plugin ${manifest.id} was not given "files", which sending a file needs`);
    const bytes = project.files?.get(`${project.key()}|${manifest.id}|${ownPath(p.file)}`);
    if (!bytes) refuse("notFound", `no file ${String(p.file)}`);
    body = bytes;
  }
  const headers: Record<string, string> = {};
  for (const [name, value] of Object.entries((p.headers as Record<string, unknown>) ?? {})) {
    if (!["host", "cookie", "connection", "content-length"].includes(name.toLowerCase())) headers[name] = String(value);
  }
  const answer = await played(project, "fetch")(url, {
    method: typeof p.method === "string" ? p.method.toUpperCase() : "GET",
    headers,
    body: body.length > 0 ? body : undefined,
    timeoutMs: Math.min(typeof p.timeoutMs === "number" ? p.timeoutMs : 30_000, 600_000),
  });
  if (typeof p.saveTo === "string") {
    if (!manifest.permissions.includes("files")) refuse("permissionDenied", `plugin ${manifest.id} was not given "files", which saving an answer needs`);
    project.files?.set(`${project.key()}|${manifest.id}|${ownPath(p.saveTo)}`, answer.body);
    return { status: answer.status, headers: answer.headers, size: answer.body.length };
  }
  if (answer.body.length > MAX_PLUGIN_CHUNK) refuse("invalidArgument", "the answer is larger than 12 MB: save it to a file (saveTo)");
  return { status: answer.status, headers: answer.headers, ...encodeBody(answer.body, p.encoding) };
}

/** The calls beyond the first ones, as `plugin_rights.rs` answers them. */
async function rightsCall(manifest: PluginManifest, method: string, p: Record<string, unknown>, project: ProjectAccess): Promise<unknown> {
  const id = manifest.id;
  switch (method) {
    case "programs.dryRun": {
      if (p.show && !manifest.permissions.includes("view.draw")) {
        refuse("permissionDenied", `plugin ${manifest.id} was not given "view.draw", which ${method} needs`);
      }
      if (typeof p.program === "string") {
        const source = await played(project, "programSource")(p.program);
        if (source == null) refuse("notFound", `program ${p.program}`);
        if (!madeBy(source, manifest.id)) refuse("permissionDenied", `plugin ${manifest.id} tries only the programs it made, or a text`);
      }
      const request: Record<string, unknown> = {};
      for (const key of ["program", "source", "device", "maxSeconds", "homed", "pathPoints"]) if (p[key] != null) request[key] = p[key];
      request.path = Boolean(p.path || p.show);
      return played(project, "dryRun")(request);
    }
    case "view.show":
      return shownPath(p, project);
    case "vision.jobs":
      return played(project, "visionJobs")();
    case "vision.picture":
      if (typeof p.job !== "string") refuse("invalidArgument", "vision.picture: job is missing");
      return played(project, "visionPicture")(p.job);
    case "vision.found":
      if (typeof p.job !== "string") refuse("invalidArgument", "vision.found: job is missing");
      return played(project, "visionFound")(p.job);
    case "vision.useFinder": {
      if (!manifest.helper?.finder) refuse("permissionDenied", `plugin ${id} brings no finder for Vision ("helper": { "finder": true })`);
      const classes = Array.isArray(p.classes) ? p.classes.map(String) : [];
      if (typeof p.job !== "string" || classes.length < 1 || classes.length > 64) refuse("invalidArgument", "vision.useFinder: a job and 1 to 64 classes");
      const confidence = typeof p.minConfidence === "number" ? p.minConfidence : null;
      if (confidence !== null && (confidence < 0 || confidence > 1)) refuse("invalidArgument", "vision.useFinder: minConfidence is 0 to 1");
      return played(project, "useFinder")(id, p.job, classes, confidence);
    }
    case "journal.picture":
      return { dataUrl: await played(project, "journalPicture")(String(p.path ?? "")) };
    case "journal.report": {
      const to = typeof p.to === "number" ? p.to : Date.now() + 1;
      const from = typeof p.from === "number" ? p.from : to - 24 * 3600 * 1000;
      return played(project, "journalReport")(from, to);
    }
    case "devices.list":
      return played(project, "devicesList")();
    case "devices.log":
      return played(project, "devicesLog")({
        afterSeq: typeof p.afterSeq === "number" ? p.afterSeq : undefined,
        device: typeof p.device === "string" ? p.device : undefined,
        limit: Math.min(typeof p.limit === "number" ? p.limit : 200, 1000),
      });
    case "variables.list":
      return played(project, "variablesList")(typeof p.prefix === "string" ? p.prefix : undefined);
    case "variables.get":
      return played(project, "variableGet")(String(p.name ?? ""));
    case "variables.set": {
      const name = typeof p.name === "string" ? p.name.trim() : "";
      if (!name || name.length > 64) refuse("invalidArgument", "a variable's name is 1 to 64 characters");
      const theirs = (project.rights?.namespaces?.() ?? []).find(
        (o) => o.id !== id && name.length > o.namespace.length && name.slice(0, o.namespace.length).toLowerCase() === o.namespace.toLowerCase(),
      );
      if (theirs) refuse("permissionDenied", `${name} belongs to plugin ${theirs.id} (its names begin with ${theirs.namespace})`);
      await played(project, "variableSet")(name, p.value, p.persistent === true);
      return null;
    }
    case "files.list":
    case "files.read":
    case "files.write":
    case "files.delete":
      return filesCall(id, method, p, project);
    case "net.fetch": {
      const url = typeof p.url === "string" ? p.url : "";
      if (!urlAllowed(url, manifest.network ?? [])) refuse("permissionDenied", `plugin ${id} may reach only ${(manifest.network ?? []).join(", ")}: not ${url}`);
      return fetchCall(manifest, url, p, project);
    }
    case "control.state":
      return { allowed: played(project, "controlAllowed")(id), cell: await played(project, "cell")() };
    case "control.act":
    case "control.run":
    case "phone.follow":
    case "control.stopProgram": {
      if (method !== "control.stopProgram" && !played(project, "controlAllowed")(id)) {
        refuse("controlDisabled", `plugin ${id} may not control the cell now: the person at the computer turns on its switch in the Plugins panel`);
      }
      if (method === "control.act") return played(project, "act")(id, String(p.device ?? "").trim(), p.action);
      if (method === "phone.follow") {
        return played(project, "follow")(id, { device: String(p.device ?? "").trim(), feed: typeof p.feed === "number" ? p.feed : null });
      }
      if (method === "control.run") return played(project, "run")(id, String(p.program ?? "").trim(), typeof p.device === "string" ? p.device : null);
      return played(project, "stopProgram")(id, String(p.program ?? "").trim());
    }
    case "helper.state":
      return project.rights?.helperState ? project.rights.helperState(id) : null;
    case "helper.fetch": {
      const base = project.rights?.helperUrl?.(id) ?? null;
      if (!base) return refuse("notConnected", `the helper program of plugin ${id} does not run`);
      const path = String(p.path ?? "").replace(/^\/+/, "");
      return fetchCall(manifest, `${base}/${path}`, p, project);
    }
    default:
      return refuse("unsupported", `${JSON.stringify(method)} is not a plugin call`);
  }
}

/**
 * One call of a plugin into the project, checked against what the plugin was granted.
 * Throws an `ApiError` when it is refused.
 */
export async function pluginCoreCall(manifest: PluginManifest, method: string, params: unknown, project: ProjectAccess): Promise<unknown> {
  const ofWindow = WINDOW_CALLS[method];
  if (!(method in CORE_CALLS) && !ofWindow) refuse("unsupported", `${JSON.stringify(method)} is not a plugin call`);
  const needed = ofWindow ?? [CORE_CALLS[method]];
  for (const needs of needed) {
    if (needs && !manifest.permissions.includes(needs)) {
      refuse("permissionDenied", `plugin ${manifest.id} was not given "${needs}", which ${method} needs`);
    }
  }
  const p = (params ?? {}) as Record<string, unknown>;
  const stored = `${project.key()}|${manifest.id}`;
  switch (method) {
    case "project.info":
      return project.view();
    case "points.save": {
      const name = String(p.name ?? "");
      const ns = manifest.namespace;
      const ours = name.length > ns.length && name.slice(0, ns.length).toLowerCase() === ns.toLowerCase();
      if (!/^[A-Za-z_][A-Za-z0-9_]*$/.test(name) || name.length > 40 || !ours) {
        refuse("invalidArgument", `${JSON.stringify(name)}: a plugin's point is named ${ns}… with letters, digits and _`);
      }
      const [x, y, z] = [p.x, p.y, p.z].map(Number);
      if (![x, y, z].every(Number.isFinite)) refuse("invalidArgument", "a point needs finite x, y and z");
      await project.setPoint(name, x, y, z);
      return null;
    }
    case "programs.save":
      return saveProgram(manifest.id, p, project);
    case "storage.get":
      return project.storage.get(stored) ?? null;
    case "storage.set": {
      const value = p.value ?? null;
      if (JSON.stringify(value).length > MAX_PLUGIN_STORAGE) refuse("invalidArgument", "a plugin keeps at most 1 MB per project");
      project.storage.set(stored, structuredClone(value));
      return null;
    }
    case "picked.read":
    case "picked.write":
    case "picked.export":
      return refuse("unsupported", "this stand-in for the app has no file dialogs");
    default:
      return rightsCall(manifest, method, p, project);
  }
}
