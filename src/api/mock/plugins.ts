// Mock plugins: installed in memory, with the same checks and calls as the core
// (`crates/deltax-core/src/plugins.rs`). "Install from file" offers the built Delta X Art
// (`npm run plugins` writes it to plugins/art/dist), or a small sample page when it was not
// built.
//
// The mock plugin store (`plugin_market.rs`) offers Art (official, when built) and a newer
// sample (reviewed), and withdraws "Old tracer": install old-tracer.dxplugin from a file, then
// open the store, and it is turned off. OWNER: lead (contract).

import type { Workspace } from "../types";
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
import type { DeviceAction, DryRunRequest, VarValue } from "../types";
import { devicesMock } from "./devices";
import { notePluginCommand, productionMock } from "./production";
import { programsMock } from "./programs";
import { visionMock } from "./vision";
import { NEW_DETECTOR, partForType } from "../../panels/vision/model";
import { db, emit, fail, type PluginsApi } from "./state";
import {
  PLUGIN_ID as ID,
  PLUGIN_NAMESPACE as NAMESPACE,
  PLUGIN_VERSION as VERSION,
  networkOrigin,
  plainPath,
  pluginCoreCall,
  type ProjectAccess,
} from "../../features/plugins/calls";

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

/** A plugin that asks to control the cell, to show its switch, the top bar's chip and the journal. */
const PENDANT_PAGE = `<!doctype html><html><head><meta charset="utf-8"><style>
body{font:14px system-ui;margin:24px;color:#333}button{margin:0 8px 8px 0}</style></head><body>
<h2>Teach pendant</h2><p>Turn on its switch in the Plugins panel first.</p>
<button id="home">Home robot0</button><button id="jog">Jog X+ 10 mm</button><pre id="out">…</pre><script>
let n=0;const out=document.getElementById("out");
const call=(method,params)=>parent.postMessage({dx:"plugin/1",id:++n,method,params},"*");
addEventListener("message",(e)=>{if(e.data&&e.data.dx&&e.data.id)out.textContent=JSON.stringify(e.data.result??e.data.error,null,2)});
addEventListener("keydown",(e)=>{if(e.key==="Escape")call("app.stop")},true);
document.getElementById("home").onclick=()=>call("control.act",{device:"robot0",action:{type:"home"}});
document.getElementById("jog").onclick=()=>call("control.act",{device:"robot0",action:{type:"jog",axis:"x",distance:10,feed:null}});
</script></body></html>`;

function pendantFile(): string {
  return JSON.stringify({
    format: PLUGIN_FILE_FORMAT,
    manifest: {
      id: "com.example.pendant",
      version: "0.1.0",
      sdk: 2,
      name: { en: "Teach pendant", vi: "Bảng dạy" },
      description: { en: "Homes and jogs a robot: a plugin that controls the cell.", vi: "Về gốc và jog robot: một plugin điều khiển cell." },
      author: "Delta X",
      namespace: "Pendant",
      permissions: ["project.read", "devices.control"],
    },
    page: PENDANT_PAGE,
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
  files["/mock/Downloads/teach-pendant.dxplugin"] = pendantFile();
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

type Package = { manifest: PluginManifest; icon?: string; page: string; sha256: string; helperSize: number };

function read(path: string): Package {
  const text = mockPluginFiles()[path];
  if (text === undefined) fail("notFound", `${path} not found`);
  return parse(text);
}

function parse(text: string): Package {
  let file: { format?: unknown; manifest?: Record<string, unknown>; icon?: unknown; page?: unknown; files?: Record<string, string> };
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
  const keywords = m.keywords;
  if (keywords !== undefined && (!Array.isArray(keywords) || keywords.length > 24 ||
      keywords.some((k) => typeof k !== "string" || !k.trim() || [...k].length > 64 || /\p{Cc}/u.test(k)))) {
    fail("invalidArgument", "keywords: at most 24 nonempty search terms of up to 64 printable characters");
  }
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
  const network: string[] = [];
  for (const address of (m.network as unknown[] | undefined) ?? []) {
    const origin = networkOrigin(String(address));
    if (!origin) fail("invalidArgument", `${JSON.stringify(address)} is not a network address a plugin may name`);
    if (!network.includes(origin)) network.push(origin);
  }
  if ((network.length > 0) !== permissions.includes("network")) fail("invalidArgument", "a plugin names network addresses exactly when it asks for \"network\"");
  const helper = (m.helper ?? null) as PluginManifest["helper"];
  if (!!helper !== permissions.includes("helper")) fail("invalidArgument", "a plugin with a helper program asks for \"helper\", and only such a plugin does");
  const files = file.files ?? {};
  if (!helper && Object.keys(files).length > 0) fail("invalidArgument", "the plugin carries files but has no helper program");
  let helperSize = 0;
  for (const [path, data] of Object.entries(files)) {
    if (!plainPath(path)) fail("invalidArgument", `${JSON.stringify(path)} is not a file path a plugin may carry`);
    helperSize += Math.floor((String(data).length * 3) / 4);
  }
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
    ...(keywords?.length ? { keywords } : {}),
    permissions,
    ...(network.length ? { network } : {}),
    ...(m.panel ? { panel: m.panel as PluginManifest["panel"] } : {}),
    ...(helper ? { helper } : {}),
  };
  const icon = typeof file.icon === "string" ? file.icon : undefined;
  return { manifest, icon, page: file.page, sha256: `mock-${text.length.toString(16)}`, helperSize };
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

function preview(pkg: Package, tier?: PluginTier): PluginPreview {
  refuseWithdrawn(pkg.manifest.id, pkg.manifest.version);
  const old = installed.get(pkg.manifest.id);
  return {
    newNetwork: (pkg.manifest.network ?? []).filter((a) => !old?.info.manifest.network?.includes(a)),
    helperSize: pkg.helperSize,
    needsDeveloperMode: !!pkg.manifest.helper && !tier && !db.settings.plugins.developerMode,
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

function install(pkg: Package, tier?: PluginTier): PluginInfo {
  refuseWithdrawn(pkg.manifest.id, pkg.manifest.version);
  if (pkg.manifest.helper && !tier && !db.settings.plugins.developerMode) {
    fail("permissionDenied", `${pkg.manifest.id} brings a helper program, which has this computer's full rights: turn on developer mode (Plugins panel) to install it from a file`);
  }
  const info: PluginInfo = {
    helperSize: pkg.helperSize,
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

/** The plugins the person at the computer let control the cell. Never kept. */
const control = new Set<string>();
/** The plugins' own folders, in memory. */
const pluginFiles = new Map<string, Uint8Array>();

function now(info: PluginInfo): PluginInfo {
  const helperRun =
    info.manifest.helper && info.enabled && (info.source === "store" || db.settings.plugins.developerMode)
      ? {
          job: info.manifest.id,
          jobName: info.manifest.name.en,
          state: "failed" as const,
          commandLine: [info.manifest.helper.command, ...(info.manifest.helper.args ?? [])].join(" "),
          folder: `/mock/plugins/${info.manifest.id}/helper`,
          restarts: 0,
          pid: null,
          startedMs: null,
          problem: "The browser preview runs no helper program.",
          output: [],
        }
      : null;
  return { ...info, control: control.has(info.manifest.id) && info.enabled, helperRun };
}

function sorted(): PluginInfo[] {
  return [...installed.values()].map((p) => now(p.info)).sort((a, b) => a.manifest.name.en.localeCompare(b.manifest.name.en));
}

function mayControl(id: string): boolean {
  const plugin = installed.get(id);
  return !!plugin && control.has(id) && plugin.info.enabled && !plugin.info.withdrawn && plugin.info.manifest.permissions.includes("devices.control");
}

function notePlugin(id: string, what: string, error?: string) {
  const name = installed.get(id)?.info.manifest.name.en ?? id;
  notePluginCommand({ at: Date.now(), plugin: id, name, what, ...(error ? { error } : {}) });
}

async function controlled<T>(id: string, what: string, act: () => Promise<T>): Promise<T> {
  if (db.cell.mode === "autoRunning" && !what.startsWith("stop")) fail("cellAuto", "a program is running: manual and remote control is limited to queries");
  try {
    const out = await act();
    notePlugin(id, what);
    return out;
  } catch (e) {
    notePlugin(id, what, (e as { message?: string })?.message ?? String(e));
    throw e;
  }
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
        arm: profile?.joints?.length === 6,
        tools: d.config.options.tools ?? [],
        toolName: d.config.options.toolName ?? null,
        frames: d.config.options.frames ?? [],
        frameName: d.config.options.frameName ?? null,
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

/** The mock project as a plugin's calls reach it. */
const project: ProjectAccess = {
  key: () => db.project.path ?? "",
  view: projectView,
  hasDevice: (id) => db.devices.has(id),
  setPoint: (name, x, y, z) => programsMock.setVar(name, { type: "point3", value: { x, y, z } }, true).then(() => undefined),
  findProgram: async (name) => {
    const found = (await programsMock.listPrograms()).find((p) => p.name.trim().toLowerCase() === name.toLowerCase());
    return found ? { id: found.id, source: (await programsMock.getProgram(found.id)).source } : null;
  },
  isRunning: (programId) =>
    [...db.workers.values()].some((w) => w.program === programId && !["idle", "completed", "failed", "faulted"].includes(w.state)),
  createProgram: (name, source) => programsMock.createProgram(name, source),
  saveProgram: (id, source) => programsMock.saveProgram(id, source),
  setProgramDevice: (id, device) => programsMock.setProgramDevice(id, device),
  storage,
  files: pluginFiles,
  rights: {
    dryRun: (request) => programsMock.dryRun(request as unknown as DryRunRequest),
    programSource: async (id) => {
      try {
        return (await programsMock.getProgram(id)).source;
      } catch {
        return null;
      }
    },
    visionJobs: async () =>
      (await visionMock.visionState()).jobs.map((job) => ({
        id: job.id,
        name: job.name,
        camera: job.camera ?? null,
        finder: job.detector ? (job.detector.plugin ? "plugin" : "detector") : "app",
      })),
    visionPicture: async (job) => {
      const frame = await visionMock.visionFrame(job, { detect: false, image: true });
      return { job: frame.job, name: (await visionMock.visionState()).jobs.find((j) => j.id === frame.job)?.name ?? job, width: frame.width, height: frame.height, jpeg: frame.jpeg, at: Date.now() };
    },
    visionFound: async (job) => {
      const frame = await visionMock.visionFrame(job, { detect: true, image: true });
      const jobs = (await visionMock.visionState()).jobs;
      return {
        job: frame.job,
        name: jobs.find((j) => j.id === frame.job)?.name ?? job,
        width: frame.width,
        height: frame.height,
        jpeg: frame.jpeg,
        at: Date.now(),
        parts: frame.found.map((f) => {
          const [cx, cy] = f.boxCentre ?? [f.u, f.v];
          return { part: f.part, name: f.name, cx, cy, length: f.length, width: f.width, angle: f.angle, unclear: Boolean(f.unclear) };
        }),
      };
    },
    useFinder: async (id, jobId, classes, minConfidence) => {
      const cell = await devicesMock.cellState();
      if (cell.mode !== "ready") throw Object.assign(new Error("a vision job changes only while no program runs and the cell is not faulted"), { code: "cellAuto" });
      const job = (await visionMock.visionState()).jobs.find((j) => j.id === jobId);
      if (!job) throw Object.assign(new Error(`no vision job ${jobId}`), { code: "notFound" });
      const ours = job.detector?.plugin === id;
      const detector = ours && job.detector ? { ...job.detector } : { ...NEW_DETECTOR, plugin: id };
      if (minConfidence !== null) detector.minConfidence = minConfidence;
      let parts = ours ? job.parts.map((p) => (p.finder.kind === "external" && p.finder.type >= classes.length ? { ...p, enabled: false } : p)) : [];
      classes.forEach((name, type) => {
        if (parts.some((p) => p.finder.kind === "external" && p.finder.type === type)) return;
        parts = [...parts, partForType({ ...job, parts }, type, name)];
      });
      const saved = await visionMock.visionSaveJob({ ...job, detector, parts });
      return {
        job: saved.id,
        name: saved.name,
        parts: saved.parts.map((p) => ({ id: p.id, name: p.name, class: p.finder.kind === "external" ? p.finder.type : null, enabled: p.enabled })),
      };
    },
    journalPicture: (path) => productionMock.productionPicture(path),
    journalReport: (from, to) => productionMock.productionReport(from, to),
    devicesList: async () =>
      (await devicesMock.listDevices()).map((d) => ({
        id: d.config.id,
        name: d.config.name,
        kind: d.config.kind,
        model: d.config.profile,
        connection: d.connection,
        simulated: d.config.link.type === "simulated",
        state: d.state,
      })),
    devicesLog: (args) => devicesMock.logQuery({ afterSeq: args.afterSeq ?? null, device: args.device ?? null, beforeSeq: null, limit: args.limit ?? 200, contains: null }),
    variablesList: (prefix) => programsMock.listVars(prefix),
    variableGet: async (name) => {
      const found = (await programsMock.listVars()).find((v) => v.name === name);
      if (!found) fail("notFound", `variable ${name} not found`);
      return found;
    },
    variableSet: (name, value, persistent) => programsMock.setVar(name, value as VarValue, persistent),
    fetch: async (url, init) => {
      const answer = await fetch(url, { method: init.method, headers: init.headers, body: init.body as BodyInit | undefined, redirect: "manual", signal: AbortSignal.timeout(init.timeoutMs) });
      const headers: Record<string, string> = {};
      answer.headers.forEach((value, name) => (headers[name] = value));
      return { status: answer.status, headers, body: new Uint8Array(await answer.arrayBuffer()) };
    },
    controlAllowed: (id) => mayControl(id),
    cell: () => devicesMock.cellState(),
    act: (id, device, action) => controlled(id, `${device} ${JSON.stringify(action)}`, () => devicesMock.deviceAction(device, action as DeviceAction)),
    run: (id, program, device) => controlled(id, `run program ${program}`, () => programsMock.runProgram(program, device ? { defaultDevice: device } : undefined)),
    follow: (id, request) => controlled(id, `${request.device} follows the phone`, () => devicesMock.followStart(request)),
    stopProgram: (id, program) => controlled(id, `stop program ${program}`, () => programsMock.stopProgram(program)),
    namespaces: () => [...installed.values()].map((p) => ({ id: p.info.manifest.id, namespace: p.info.manifest.namespace })),
  },
};

export const pluginsMock: PluginsApi = {
  pluginList: async () => sorted(),
  pluginInspect: async (path) => preview(read(path)),
  pluginInstall: async (path) => now(install(read(path))),
  pluginSetEnabled: async (id, enabled) => {
    const plugin = get(id);
    const w = plugin.info.withdrawn;
    if (enabled && w) fail("permissionDenied", `the plugin store withdrew ${id} ${plugin.info.manifest.version}: ${w.reason.en}`);
    plugin.info = { ...plugin.info, enabled };
    if (!enabled && control.delete(id)) notePlugin(id, "no longer allowed to control the cell (turned off or removed)");
    emit({ kind: "plugins" });
    return now(plugin.info);
  },
  pluginUninstall: async (id) => {
    get(id);
    if (control.delete(id)) notePlugin(id, "no longer allowed to control the cell (turned off or removed)");
    installed.delete(id);
    emit({ kind: "plugins" });
  },
  pluginSetControl: async (id, on) => {
    const plugin = get(id);
    if (on && !plugin.info.manifest.permissions.includes("devices.control")) fail("permissionDenied", `plugin ${id} was not given "devices.control"`);
    if (on && (!plugin.info.enabled || plugin.info.withdrawn)) fail("permissionDenied", `plugin ${id} is turned off`);
    const changed = on ? !control.has(id) : control.has(id);
    if (on) control.add(id);
    else control.delete(id);
    if (changed) {
      notePlugin(id, on ? "allowed to control the cell" : "no longer allowed to control the cell");
      emit({ kind: "plugins" });
    }
    return now(plugin.info);
  },
  pluginSetDeveloperMode: async (on) => {
    db.settings = { ...db.settings, plugins: { developerMode: on } };
    emit({ kind: "settings", settings: db.settings });
    emit({ kind: "plugins" });
    return db.settings;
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
    return now(install(pkg, tier));
  },
  pluginFrame: async (id) => {
    const plugin = get(id);
    if (!plugin.info.enabled) fail("permissionDenied", `plugin ${id} is turned off`);
    return { srcdoc: plugin.page };
  },
  pluginCall: async (id, method, params) => {
    const plugin = get(id);
    if (!plugin.info.enabled) fail("permissionDenied", `plugin ${id} is turned off`);
    // The core answers over IPC as JSON: so does the mock, never its live objects.
    const out = await pluginCoreCall(plugin.info.manifest, method, params, project);
    return out === undefined ? null : JSON.parse(JSON.stringify(out));
  },
};
