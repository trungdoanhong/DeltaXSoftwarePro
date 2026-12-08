// Mock plugins: installed in memory, with the same checks and calls as the core
// (`crates/deltax-core/src/plugins.rs`). "Install from file" offers the built Delta X Art
// (`npm run plugins` writes it to plugins/art/dist), or a small sample page when it was not
// built.
//
// The mock plugin store (`plugin_market.rs`) offers Art (official, when built) and a newer
// sample (reviewed), and withdraws "Old tracer": install old-tracer.dxplugin from a file, then
// open the store, and it is turned off. OWNER: lead (contract).

import type { ProgramMeta, Workspace } from "../types";
import {
  PLUGIN_FILE_FORMAT,
  PLUGIN_PERMISSIONS,
  PLUGIN_SDK,
  type PluginInfo,
  type PluginManifest,
  type PluginPermission,
  type PluginPreview,
  type PluginStoreView,
  type PluginTier,
  type PluginWithdrawal,
  type StorePlugin,
} from "../pluginTypes";
import { devicesMock } from "./devices";
import { programsMock } from "./programs";
import { db, emit, fail, type PluginsApi } from "./state";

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

function sampleFile(version = "0.1.0", permissions: PluginPermission[] = ["project.read"]): string {
  return JSON.stringify({
    format: PLUGIN_FILE_FORMAT,
    manifest: {
      id: "com.example.sample",
      version,
      sdk: 1,
      name: { en: "Sample plugin", vi: "Plugin mẫu" },
      description: { en: "Shows what the project gives a plugin.", vi: "Cho thấy dự án đưa gì cho một plugin." },
      author: "Delta X",
      namespace: "Sample",
      permissions,
    },
    page: SAMPLE_PAGE,
  });
}

function tracerFile(): string {
  return JSON.stringify({
    format: PLUGIN_FILE_FORMAT,
    manifest: {
      id: "com.example.tracer",
      version: "1.0.0",
      sdk: 1,
      name: { en: "Old tracer", vi: "Old tracer" },
      description: { en: "Traces outlines into programs.", vi: "Vẽ lại đường viền thành chương trình." },
      author: "Someone",
      namespace: "Tracer",
      permissions: ["programs.write"],
    },
    page: SAMPLE_PAGE,
  });
}

/** The fake paths "Install from file" offers in the browser, with their contents. */
export function mockPluginFiles(): Record<string, string> {
  const files: Record<string, string> = {};
  for (const [path, text] of Object.entries(BUILT)) files[`/mock/Downloads/${path.split("/").pop()}`] = text;
  files["/mock/Downloads/sample.dxplugin"] = sampleFile();
  files["/mock/Downloads/old-tracer.dxplugin"] = tracerFile();
  return files;
}

/** The mock store's plugins: their files and tiers. */
function storeFiles(): { text: string; tier: PluginTier; published: string }[] {
  const art = Object.entries(BUILT).find(([path]) => path.includes("/art/"))?.[1];
  return [
    ...(art ? [{ text: art, tier: "official" as const, published: "2026-12-08" }] : []),
    { text: sampleFile("0.2.0", ["project.read", "points.write"]), tier: "reviewed", published: "2026-12-08" },
  ];
}

const STORE_WITHDRAWN: PluginWithdrawal[] = [
  {
    id: "com.example.tracer",
    reason: {
      en: "It overwrites programs it did not make.",
      vi: "Nó ghi đè các chương trình không phải do nó tạo.",
    },
  },
];

/** What the mock store's list said when it was last "read". */
let storeCheckedAt: number | undefined;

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
  return parse(text);
}

function parse(text: string): { manifest: PluginManifest; icon?: string; page: string; sha256: string } {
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

/** Whether `version` of plugin `id` is newer than `than`, as the core compares them. */
function newer(version: string, than: string): boolean {
  const parts = (v: string) => v.split("-")[0].split(".").map(Number);
  const [a, b] = [parts(version), parts(than)];
  for (let i = 0; i < 3; i++) if (a[i] !== b[i]) return a[i] > b[i];
  return !version.includes("-") && than.includes("-");
}

function withdrawal(id: string, version: string): PluginWithdrawal | undefined {
  if (storeCheckedAt === undefined) return undefined;
  return STORE_WITHDRAWN.find((w) => w.id === id && (!w.versions?.length || w.versions.includes(version)));
}

function refuseWithdrawn(id: string, version: string) {
  const w = withdrawal(id, version);
  if (w) fail("permissionDenied", `the plugin store withdrew ${id} ${version}: ${w.reason.en}`);
}

function applyWithdrawals() {
  let changed = false;
  for (const plugin of installed.values()) {
    const w = withdrawal(plugin.info.manifest.id, plugin.info.manifest.version);
    if (JSON.stringify(w) === JSON.stringify(plugin.info.withdrawn)) continue;
    plugin.info = { ...plugin.info, enabled: w ? false : plugin.info.enabled, withdrawn: w };
    changed = true;
  }
  if (changed) emit({ kind: "plugins" });
}

function storeView(): PluginStoreView {
  if (storeCheckedAt === undefined) return { configured: true, sequence: 0, plugins: [], withdrawn: [] };
  const plugins: StorePlugin[] = storeFiles().map(({ text, tier, published }) => {
    const pkg = parse(text);
    const mine = installed.get(pkg.manifest.id)?.info.manifest.version;
    return {
      manifest: pkg.manifest,
      tier,
      sha256: pkg.sha256,
      size: text.length,
      icon: pkg.icon,
      published,
      installed: mine,
      update: mine !== undefined && newer(pkg.manifest.version, mine),
    };
  });
  return { configured: true, sequence: 3, updated: "2026-12-08", checkedAt: storeCheckedAt, plugins, withdrawn: STORE_WITHDRAWN };
}

function storeEntry(id: string) {
  for (const file of storeFiles()) {
    const pkg = parse(file.text);
    if (pkg.manifest.id === id) return { pkg, tier: file.tier };
  }
  return fail("notFound", `plugin ${id} in the plugin store not found`);
}

function preview(pkg: ReturnType<typeof parse>, tier?: PluginTier): PluginPreview {
  refuseWithdrawn(pkg.manifest.id, pkg.manifest.version);
  const old = installed.get(pkg.manifest.id);
  return {
    manifest: pkg.manifest,
    source: tier ? "store" : "file",
    sha256: pkg.sha256,
    size: pkg.page.length,
    icon: pkg.icon,
    installed: old?.info.manifest.version,
    newPermissions: pkg.manifest.permissions.filter((p) => !old?.info.manifest.permissions.includes(p)),
    tier,
  };
}

function install(pkg: ReturnType<typeof parse>, tier?: PluginTier): PluginInfo {
  refuseWithdrawn(pkg.manifest.id, pkg.manifest.version);
  const info: PluginInfo = {
    manifest: pkg.manifest,
    enabled: installed.get(pkg.manifest.id)?.info.enabled ?? true,
    installedAt: Date.now(),
    source: tier ? "store" : "file",
    sha256: pkg.sha256,
    size: pkg.page.length,
    icon: pkg.icon,
    tier,
  };
  installed.set(info.manifest.id, { info, page: pkg.page });
  emit({ kind: "plugins" });
  return info;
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
  pluginInspect: async (path) => preview(read(path)),
  pluginInstall: async (path) => install(read(path)),
  pluginSetEnabled: async (id, enabled) => {
    const plugin = get(id);
    const w = plugin.info.withdrawn;
    if (enabled && w) fail("permissionDenied", `the plugin store withdrew ${id} ${plugin.info.manifest.version}: ${w.reason.en}`);
    plugin.info = { ...plugin.info, enabled };
    emit({ kind: "plugins" });
    return plugin.info;
  },
  pluginUninstall: async (id) => {
    get(id);
    installed.delete(id);
    emit({ kind: "plugins" });
  },
  pluginStore: async (refresh) => {
    if (refresh) {
      await new Promise((r) => setTimeout(r, 300));
      storeCheckedAt = Date.now();
      applyWithdrawals();
    }
    return storeView();
  },
  pluginStoreInspect: async (id) => {
    const { pkg, tier } = storeEntry(id);
    return preview(pkg, tier);
  },
  pluginStoreInstall: async (id) => {
    const { pkg, tier } = storeEntry(id);
    return install(pkg, tier);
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
