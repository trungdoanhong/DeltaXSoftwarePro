// What the core checks and does when a plugin page calls into the project
// (`crates/deltax-core/src/plugins.rs`), in TypeScript: for the browser mock of the app and
// for the stand-in app of the plugin starter kit (`plugins/devhost`), which must answer a
// page the way the app does. The project itself is reached through a `ProjectAccess`.
// OWNER: ui-plugins.

import type { ApiError, ErrorCode } from "../../api/types";
import type { PluginManifest, PluginPermission } from "../../api/pluginTypes";

/** `com.example.draw`: lowercase words with dots. */
export const PLUGIN_ID = /^[a-z0-9][a-z0-9-]*(\.[a-z0-9][a-z0-9-]*)+$/;
export const PLUGIN_VERSION = /^\d{1,9}\.\d{1,9}\.\d{1,9}(-[0-9A-Za-z]+(\.[0-9A-Za-z]+)*)?$/;
/** How the names of a plugin's taught points begin: `Art`. */
export const PLUGIN_NAMESPACE = /^[A-Z][A-Za-z0-9]{1,15}$/;
/** What a plugin keeps for one project. */
export const MAX_PLUGIN_STORAGE = 1024 * 1024;

/** The calls that read or change the project, and the permission each needs. */
export const CORE_CALLS: Record<string, PluginPermission | null> = {
  "project.info": "project.read",
  "points.save": "points.write",
  "programs.save": "programs.write",
  "storage.get": null,
  "storage.set": null,
};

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
}

export interface PluginProjectView {
  name: string;
  robots: PluginRobot[];
  points: { name: string; x: number; y: number; z: number }[];
}

export interface SavedProgram {
  id: string;
  name: string;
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
  storage: Map<string, unknown>;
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

/**
 * One call of a plugin into the project, checked against what the plugin was granted.
 * Throws an `ApiError` when it is refused.
 */
export async function pluginCoreCall(manifest: PluginManifest, method: string, params: unknown, project: ProjectAccess): Promise<unknown> {
  if (!(method in CORE_CALLS)) refuse("unsupported", `${JSON.stringify(method)} is not a plugin call`);
  const needs = CORE_CALLS[method];
  if (needs && !manifest.permissions.includes(needs)) {
    refuse("permissionDenied", `plugin ${manifest.id} was not given "${needs}", which ${method} needs`);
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
    default: {
      const value = p.value ?? null;
      if (JSON.stringify(value).length > MAX_PLUGIN_STORAGE) refuse("invalidArgument", "a plugin keeps at most 1 MB per project");
      project.storage.set(stored, structuredClone(value));
      return null;
    }
  }
}
