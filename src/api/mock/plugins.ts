// Mock plugins: installed in memory, with the same checks and calls as the core
// (`crates/deltax-core/src/plugins.rs`). "Install from file" offers the built Delta X Art
// (`npm run plugins` writes it to plugins/art/dist), or a small sample page when it was not
// built. OWNER: lead (contract).

import type { ProgramMeta, Workspace } from "../types";
import { PLUGIN_FILE_FORMAT, PLUGIN_PERMISSIONS, PLUGIN_SDK, type PluginInfo, type PluginManifest, type PluginPermission, type PluginPreview } from "../pluginTypes";
import { devicesMock } from "./devices";
import { programsMock } from "./programs";
import { db, fail, type PluginsApi } from "./state";

/** Built plugin files of this repository, by file name. Empty until `npm run plugins`. */
const BUILT = import.meta.glob("../../../plugins/*/dist/*.dxplugin", { query: "?raw", import: "default", eager: true }) as Record<string, string>;

const SAMPLE_PAGE = `<!doctype html><html><head><meta charset="utf-8"><style>
body{font:14px system-ui;margin:24px;color:#333}</style></head><body>
<h2>Sample plugin</h2><p>Build the real plugins with <code>npm run plugins</code>.</p>
<pre id="out">…</pre><script>
let n=0;const out=document.getElementById("out");
addEventListener("message",(e)=>{if(e.data&&e.data.dx&&e.data.id===1)out.textContent=JSON.stringify(e.data.result??e.data.error,null,2)});
parent.postMessage({dx:"plugin/1",id:1,method:"project.info",params:null},"*");
</script></body></html>`;

function sampleFile(): string {
  return JSON.stringify({
    format: PLUGIN_FILE_FORMAT,
    manifest: {
      id: "com.example.sample",
      version: "0.1.0",
      sdk: 1,
      name: { en: "Sample plugin", vi: "Plugin mẫu" },
      description: { en: "Shows what the project gives a plugin.", vi: "Cho thấy dự án đưa gì cho một plugin." },
      author: "Delta X",
      namespace: "Sample",
      permissions: ["project.read"],
    },
    page: SAMPLE_PAGE,
  });
}

/** The fake paths "Install from file" offers in the browser, with their contents. */
export function mockPluginFiles(): Record<string, string> {
  const files: Record<string, string> = {};
  for (const [path, text] of Object.entries(BUILT)) files[`/mock/Downloads/${path.split("/").pop()}`] = text;
  files["/mock/Downloads/sample.dxplugin"] = sampleFile();
  return files;
}

interface Installed {
  info: PluginInfo;
  page: string;
}

const installed = new Map<string, Installed>();
const storage = new Map<string, unknown>();

const ID = /^[a-z0-9][a-z0-9-]*(\.[a-z0-9][a-z0-9-]*)+$/;
const VERSION = /^\d{1,9}\.\d{1,9}\.\d{1,9}(-[0-9A-Za-z]+(\.[0-9A-Za-z]+)*)?$/;
const NAMESPACE = /^[A-Z][A-Za-z0-9]{1,15}$/;
const MARK = "; Made by the plugin ";

export function programMark(id: string): string {
  return `${MARK}${id}. Saving it again from the plugin replaces this program.`;
}

function madeBy(source: string, id: string): boolean {
  const first = (source.split("\n")[0] ?? "").trim();
  if (!first.startsWith(MARK + id)) return false;
  const rest = first.slice(MARK.length + id.length);
  return rest === "" || rest === "." || rest.startsWith(". ");
}

function read(path: string): { manifest: PluginManifest; icon?: string; page: string; sha256: string } {
  const text = mockPluginFiles()[path];
  if (text === undefined) fail("notFound", `${path} not found`);
  let file: { format?: unknown; manifest?: Record<string, unknown>; icon?: unknown; page?: unknown };
  try {
    file = JSON.parse(text);
  } catch (e) {
    fail("invalidArgument", `this is not a Delta X plugin file: ${String(e)}`);
  }
  if (file.format !== PLUGIN_FILE_FORMAT) fail("unsupported", `unknown plugin file format ${JSON.stringify(file.format)}`);
  const m = file.manifest ?? {};
  if (typeof m.id !== "string" || !ID.test(m.id)) fail("invalidArgument", "not a plugin id");
  if (typeof m.version !== "string" || !VERSION.test(m.version)) fail("invalidArgument", "not a version");
  if (typeof m.sdk !== "number" || m.sdk < 1) fail("invalidArgument", "sdk must be 1 or more");
  if (m.sdk > PLUGIN_SDK) fail("unsupported", "this plugin needs a newer Delta X Software Pro");
  if (typeof m.namespace !== "string" || !NAMESPACE.test(m.namespace)) fail("invalidArgument", "not a namespace");
  const name = m.name as Record<string, string> | undefined;
  const description = m.description as Record<string, string> | undefined;
  if (!name?.en || !description?.en) fail("invalidArgument", "name and description need English");
  const permissions: PluginPermission[] = [];
  for (const p of (m.permissions as unknown[] | undefined) ?? []) {
    if (!PLUGIN_PERMISSIONS.includes(p as PluginPermission)) fail("unsupported", `the plugin asks for ${JSON.stringify(p)}, which this app does not know`);
    if (!permissions.includes(p as PluginPermission)) permissions.push(p as PluginPermission);
  }
  permissions.sort((a, b) => PLUGIN_PERMISSIONS.indexOf(a) - PLUGIN_PERMISSIONS.indexOf(b));
  if (typeof file.page !== "string" || !file.page.trim()) fail("invalidArgument", "the plugin has no page");
  const manifest: PluginManifest = {
    id: m.id,
    version: m.version,
    sdk: m.sdk,
    name,
    description,
    author: String(m.author ?? ""),
    homepage: typeof m.homepage === "string" ? m.homepage : undefined,
    license: typeof m.license === "string" ? m.license : undefined,
    namespace: m.namespace,
    permissions,
  };
  const icon = typeof file.icon === "string" ? file.icon : undefined;
  return { manifest, icon, page: file.page, sha256: `mock-${text.length.toString(16)}` };
}

function get(id: string): Installed {
  const plugin = installed.get(id);
  if (!plugin) fail("notFound", `plugin ${id} not found`);
  return plugin;
}

function sorted(): PluginInfo[] {
  return [...installed.values()].map((p) => p.info).sort((a, b) => a.manifest.name.en.localeCompare(b.manifest.name.en));
}

async function projectView() {
  const profiles = await devicesMock.listProfiles();
  const robots = (await devicesMock.listDevices())
    .filter((d) => d.config.kind === "robot")
    .map((d) => {
      const profile = profiles.find((p) => p.id === d.config.profile);
      const p = profile?.workspace ?? null;
      const o = d.config.options.workspace ?? null;
      const w: Workspace | null = p && o ? { ...p, radius: Math.min(p.radius, o.radius), zMin: Math.max(p.zMin, o.zMin), zMax: Math.min(p.zMax, o.zMax) } : (p ?? o);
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
      };
    });
  const points = [...db.vars.values()]
    .filter((v) => v.value.type === "point3")
    .map((v) => {
      const p = (v.value as { type: "point3"; value: { x: number; y: number; z: number } }).value;
      return { name: v.name, x: p.x, y: p.y, z: p.z };
    });
  return { name: db.project.name, robots, points };
}

async function saveProgram(id: string, params: { name?: unknown; source?: unknown; device?: unknown }): Promise<ProgramMeta> {
  const name = typeof params.name === "string" ? params.name.trim() : "";
  if (!name || name.length > 80) fail("invalidArgument", "a program name is 1 to 80 characters");
  if (typeof params.source !== "string") fail("invalidArgument", "programs.save: source is a text");
  const device = typeof params.device === "string" ? params.device : null;
  if (device && !db.devices.has(device)) fail("notFound", `device ${device} not found`);
  const source = `${programMark(id)}\n${params.source}`;
  const existing = (await programsMock.listPrograms()).find((p) => p.name.trim().toLowerCase() === name.toLowerCase());
  let meta: ProgramMeta;
  if (existing) {
    const doc = await programsMock.getProgram(existing.id);
    if (!madeBy(doc.source, id)) fail("conflict", `the program "${name}" was not made by this plugin; choose another name`);
    if ([...db.workers.values()].some((w) => w.program === existing.id && !["idle", "completed", "failed", "faulted"].includes(w.state))) {
      fail("busy", `program ${existing.id} is running; stop it first`);
    }
    meta = await programsMock.saveProgram(existing.id, source);
  } else {
    meta = await programsMock.createProgram(name, source);
  }
  if (device && meta.defaultDevice !== device) meta = await programsMock.setProgramDevice(meta.id, device);
  return meta;
}

export const pluginsMock: PluginsApi = {
  pluginList: async () => sorted(),
  pluginInspect: async (path) => {
    const pkg = read(path);
    const old = installed.get(pkg.manifest.id);
    const preview: PluginPreview = {
      manifest: pkg.manifest,
      source: "file",
      sha256: pkg.sha256,
      size: pkg.page.length,
      icon: pkg.icon,
      installed: old?.info.manifest.version,
      newPermissions: pkg.manifest.permissions.filter((p) => !old?.info.manifest.permissions.includes(p)),
    };
    return preview;
  },
  pluginInstall: async (path) => {
    const pkg = read(path);
    const info: PluginInfo = {
      manifest: pkg.manifest,
      enabled: installed.get(pkg.manifest.id)?.info.enabled ?? true,
      installedAt: Date.now(),
      source: "file",
      sha256: pkg.sha256,
      size: pkg.page.length,
      icon: pkg.icon,
    };
    installed.set(info.manifest.id, { info, page: pkg.page });
    return info;
  },
  pluginSetEnabled: async (id, enabled) => {
    const plugin = get(id);
    plugin.info = { ...plugin.info, enabled };
    return plugin.info;
  },
  pluginUninstall: async (id) => {
    get(id);
    installed.delete(id);
  },
  pluginFrame: async (id) => {
    const plugin = get(id);
    if (!plugin.info.enabled) fail("permissionDenied", `plugin ${id} is turned off`);
    return { srcdoc: plugin.page };
  },
  pluginCall: async (id, method, params) => {
    const plugin = get(id);
    if (!plugin.info.enabled) fail("permissionDenied", `plugin ${id} is turned off`);
    const needs = (permission: PluginPermission) => {
      if (!plugin.info.manifest.permissions.includes(permission)) {
        fail("permissionDenied", `plugin ${id} was not given "${permission}", which ${method} needs`);
      }
    };
    const p = (params ?? {}) as Record<string, unknown>;
    switch (method) {
      case "project.info":
        needs("project.read");
        return projectView();
      case "points.save": {
        needs("points.write");
        const name = String(p.name ?? "");
        const ns = plugin.info.manifest.namespace;
        const ours = name.length > ns.length && name.slice(0, ns.length).toLowerCase() === ns.toLowerCase();
        if (!/^[A-Za-z_][A-Za-z0-9_]*$/.test(name) || name.length > 40 || !ours) {
          fail("invalidArgument", `${JSON.stringify(name)}: a plugin's point is named ${ns}… with letters, digits and _`);
        }
        const [x, y, z] = [p.x, p.y, p.z].map(Number);
        if (![x, y, z].every(Number.isFinite)) fail("invalidArgument", "a point needs finite x, y and z");
        await programsMock.setVar(name, { type: "point3", value: { x, y, z } }, true);
        return null;
      }
      case "programs.save":
        needs("programs.write");
        return saveProgram(id, p);
      case "storage.get":
        return storage.get(`${db.project.path}|${id}`) ?? null;
      case "storage.set": {
        const value = p.value ?? null;
        if (JSON.stringify(value).length > 1024 * 1024) fail("invalidArgument", "a plugin keeps at most 1 MB per project");
        storage.set(`${db.project.path}|${id}`, structuredClone(value));
        return null;
      }
      default:
        return fail("unsupported", `${JSON.stringify(method)} is not a plugin call`);
    }
  },
};
