// A bundled plugin page that only reads the project and writes programs, points and variables
// works on the open project from a paired browser too. Every step is an ordinary call of the
// API, so the core's policy decides what this person may do, as it does for the panels. The
// `plugin_*` commands, helpers, files and control of the cell stay at the computer.
import { api } from "../../api";
import { useApp } from "../../store/app";
import type { DryRunRequest, PluginManifest, PluginPermission, VarValue } from "../../api/types";
import { pluginCoreCall, pluginProjectView, type ProjectAccess } from "./calls";

/** What an engineer in a browser may do with the project anyway. */
const OF_THE_PROJECT: readonly PluginPermission[] = [
  "project.read", "points.write", "programs.write", "programs.try", "view.draw", "variables.read", "variables.write",
];

export function worksOnProject(manifest: PluginManifest): boolean {
  return manifest.permissions.every((p) => OF_THE_PROJECT.includes(p));
}

const KEEP = "deltax.plugin.";

/** What a page keeps (a pallet's design) stays in this browser, per project. */
const kept: ProjectAccess["storage"] = {
  get: (key) => {
    try {
      return JSON.parse(globalThis.localStorage.getItem(KEEP + key) ?? "null");
    } catch {
      return null;
    }
  },
  set: (key, value) => globalThis.localStorage.setItem(KEEP + key, JSON.stringify(value)),
};

const ENDED = ["idle", "completed", "failed", "faulted"];

export function projectCore(manifest: PluginManifest, others: readonly PluginManifest[]) {
  const access: ProjectAccess = {
    key: () => useApp.getState().project?.path ?? "",
    view: async () => {
      const s = useApp.getState();
      return pluginProjectView(s.project?.name ?? "", s.deviceOrder.flatMap((id) => s.devices[id] ?? []), s.profiles, Object.values(s.vars));
    },
    hasDevice: (id) => Object.prototype.hasOwnProperty.call(useApp.getState().devices, id),
    setPoint: (name, x, y, z) => api.setVar(name, { type: "point3", value: { x, y, z } }, true),
    findProgram: async (name) => {
      const found = (await api.listPrograms()).find((p) => p.name.trim().toLowerCase() === name.toLowerCase());
      return found ? { id: found.id, source: (await api.getProgram(found.id)).source } : null;
    },
    isRunning: (id) => {
      const worker = useApp.getState().workers[id];
      return worker !== undefined && !ENDED.includes(worker.state);
    },
    createProgram: (name, source) => api.createProgram(name, source),
    saveProgram: (id, source) => api.saveProgram(id, source),
    setProgramDevice: (id, device) => api.setProgramDevice(id, device),
    storage: kept,
    rights: {
      controlAllowed: () => false,
      variablesList: async (prefix) => (await api.listVars()).filter((v) => !prefix || v.name.startsWith(prefix)),
      variableGet: async (name) => {
        const found = (await api.listVars()).find((v) => v.name === name);
        if (!found) throw { code: "notFound", message: `variable ${name} not found` };
        return found;
      },
      variableSet: (name, value, persistent) => api.setVar(name, value as VarValue, persistent),
      namespaces: () => others.map((m) => ({ id: m.id, namespace: m.namespace })),
      programSource: async (id) => (await api.getProgram(id)).source,
      dryRun: (request) => api.dryRun(request as unknown as DryRunRequest),
    },
  };
  return (method: string, params: unknown) => pluginCoreCall(manifest, method, params, access);
}
