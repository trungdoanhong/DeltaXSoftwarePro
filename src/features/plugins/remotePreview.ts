// The plugin pages a paired browser shows: only those shipped with this build, never the
// computer's installed plugins or helpers. A page that needs nothing but the project works on
// the open one (remoteProject.ts). The others, and the starter's sample, get a disposable
// sample project per tab.
import type { PluginInfo, PluginFrameSource, PluginManifest, DryRunRequest } from "../../api/types";
import { mockDryRun } from "../../api/mock/programs/dryRun";
import { pluginCoreCall, type PluginProjectView, type ProjectAccess } from "./calls";
import { worksOnProject } from "./remoteProject";

const manifests = import.meta.glob<PluginManifest>("../../../plugins/*/plugin.json", { eager: true, import: "default" });
const icons = import.meta.glob<string>("../../../plugins/*/icon.svg", { eager: true, query: "?raw", import: "default" });
const pages = import.meta.glob<PluginFrameSource>("../../../plugins/{art,learn,paint,pallet,print,starter,touch,weld}/index.html", {
  query: "?dx-preview", import: "default",
});
const samples = import.meta.glob<PluginProjectView>("../../../plugins/*/dev/project.json", { eager: true, import: "default" });

export const previews = Object.entries(pages).map(([path, load]) => {
  const dir = path.slice(0, -"index.html".length);
  const manifest = manifests[dir + "plugin.json"];
  const plugin: PluginInfo = {
    manifest, icon: icons[dir + "icon.svg"], enabled: true, control: false,
    source: "file", installedAt: 0, sha256: "", size: 0,
  };
  const sample = samples[dir + "dev/project.json"] ?? samples["../../../plugins/starter/dev/project.json"];
  return { plugin, sample, load, live: !dir.endsWith("/starter/") && worksOnProject(manifest) };
});

export type Preview = typeof previews[number];

export function previewCore({ plugin, sample }: Preview) {
  const { robots, points, name } = structuredClone(sample);
  const project = { name, points, robots: robots.filter(r => r.simulated) };
  const programs = new Map<string, { id: string; name: string; source: string; defaultDevice?: string }>();
  const variables = new Map<string, { name: string; value: unknown; persistent: boolean }>();
  const access: ProjectAccess = {
    key: () => name,
    view: async () => structuredClone(project),
    hasDevice: id => project.robots.some(r => r.id === id),
    storage: new Map(),
    files: new Map(),
    setPoint: async (name, x, y, z) => {
      const i = points.findIndex(p => p.name.toLowerCase() === name.toLowerCase());
      points[i < 0 ? points.length : i] = { name, x, y, z };
    },
    isRunning: () => false,
    findProgram: async name => [...programs.values()].find(p => p.name.toLowerCase() === name.toLowerCase()) ?? null,
    createProgram: async (name, source) => {
      const p = { id: String(programs.size + 1), name, source };
      programs.set(p.id, p);
      return p;
    },
    saveProgram: async (id, source) => Object.assign(programs.get(id)!, { source }),
    setProgramDevice: async (id, defaultDevice) => Object.assign(programs.get(id)!, { defaultDevice }),
    rights: {
      controlAllowed: () => false,
      cell: async () => ({ mode: "ready" }),
      visionJobs: async () => [],
      devicesList: async () => project.robots.map(r => ({
        id: r.id, name: r.name, model: r.model, kind: "robot", simulated: true,
        connection: r.connected ? "connected" : "disconnected", state: { homed: r.homed, position: r.position },
      })),
      variablesList: async prefix => [...variables.values()].filter(v => !prefix || v.name.startsWith(prefix)),
      variableGet: async name => variables.get(name) ?? null,
      variableSet: async (name, value, persistent) => { variables.set(name, { name, value, persistent }); },
      programSource: async id => programs.get(id)?.source ?? null,
      dryRun: async (request: DryRunRequest) => {
        const saved = request.program ? programs.get(request.program) : undefined;
        const id = request.device ?? saved?.defaultDevice;
        const robot = id ? project.robots.find(r => r.id === id) : project.robots[0];
        const source = saved?.source ?? request.source;
        if (!robot || typeof source !== "string") throw { code: "invalidArgument", message: "Missing sample robot or program" };
        return mockDryRun(request, source, {
          config: { id: robot.id, name: robot.name, profile: robot.model },
          state: { robot: { homed: robot.homed ? "homed" : "notHomed", position: robot.position } },
        });
      },
    },
  };
  return (method: string, params: unknown) => pluginCoreCall(plugin.manifest, method, params, access);
}
