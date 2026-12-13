// The stand-in app of the plugin starter kit (`plugins/starter/dev`): the page a plugin
// author opens with `npm run dev`. It runs the plugin's page in the app's sealed frame and
// answers its calls with the app's own code: `bridge.ts` (the window's side, the drawing
// helpers, in the app's words), `calls.ts` (what the core checks) on a sample project, and
// the mock's GScript check for every program the page saves. The data calls answer with a
// drawn camera picture, in-memory files and variables, and the robots of the sample project;
// the control calls move those robots only while "Allow this plugin to control" is ticked,
// as the app's switch. Built into
// `plugins/starter/dev/host.js` by `npm run plugins`. OWNER: ui-plugins.

import tokens from "../../src/styles/tokens.css?raw";
import type { Diagnostic } from "../../src/api/types";
import { PLUGIN_SDK, type PluginInfo, type PluginManifest } from "../../src/api/pluginTypes";
import { paths } from "../../src/i18n/paths";
import { program } from "../../src/i18n/program";
import { validateGScript } from "../../src/api/mock/programs/checker";
import { DX, PAGE_COLORS, answer, parseRequest, type Host, type PluginContext } from "../../src/features/plugins/bridge";
import { pluginCoreCall, type PluginProjectView, type PluginRobot, type ProjectAccess } from "../../src/features/plugins/calls";
import { standInPhone, type PhoneChange } from "./phone";

type Lang = "en" | "vi";
type Theme = "light" | "dark";

interface SampleProject extends PluginProjectView {
  programs?: { name: string; source: string; device?: string | null }[];
}

interface Program {
  id: string;
  name: string;
  source: string;
  device: string | null;
  problems: Diagnostic[];
}

interface Call {
  at: number;
  method: string;
  params: unknown;
  result?: unknown;
  error?: { code: string; message: string };
}

interface PluginState {
  manifest: PluginManifest | null;
  icon: string | null;
  errors: string[];
  warnings: string[];
  buildError: string | null;
}

// ───────────────────────────── the app's look ─────────────────────────────

function block(selector: string): string {
  const start = tokens.indexOf(`${selector} {`);
  if (start < 0) return "";
  return tokens.slice(start, tokens.indexOf("}", start));
}

/** The app's colours for a theme, as `tokens.css` sets them. */
function colors(theme: Theme): Record<string, string> {
  const base = block(":root");
  const dark = theme === "dark" ? block(':root[data-theme="dark"]') : "";
  const out: Record<string, string> = {};
  for (const name of PAGE_COLORS) {
    const pattern = new RegExp(`--${name}:\\s*([^;]+);`);
    const value = dark.match(pattern)?.[1] ?? base.match(pattern)?.[1];
    if (value) out[name] = value.trim();
  }
  return out;
}

const translator = (lang: Lang) => (key: string, vars?: Record<string, string | number>) => {
  let text = paths[lang][key] ?? program[lang][key] ?? paths.en[key] ?? program.en[key] ?? key;
  for (const [name, value] of Object.entries(vars ?? {})) text = text.split(`{${name}}`).join(String(value));
  return text;
};

// ───────────────────────────── state ─────────────────────────────

const saved = (key: string, fallback: string) => localStorage.getItem(`dxdev.${key}`) ?? fallback;
let lang = saved("lang", "en") as Lang;
let theme = saved("theme", "light") as Theme;
let tab = saved("tab", "project");

let sample: SampleProject = { name: "", robots: [], points: [] };
let project: PluginProjectView = { name: "", robots: [], points: [] };
let programs: Program[] = [];
const storage = new Map<string, unknown>();
const calls: Call[] = [];
let stops = 0;
let opened: string | null = null;
let plugin: PluginState = { manifest: null, icon: null, errors: [], warnings: [], buildError: null };
let version = "";
let nextProgram = 1;
/** The plugin's own folder (`files.*`), its variables and the control switch, as the app keeps them. */
const files = new Map<string, Uint8Array>();
const variables = new Map<string, { name: string; value: unknown; persistent: boolean }>();
let controlOn = false;
let running: string[] = [];
let shots = 0;
/** Where a helper program answers, when one is run by hand for the stand-in (`?helper=` or `dxDev.setHelper`). */
let helperUrl: string | null = new URLSearchParams(location.search).get("helper");
/** The finder chosen for the sample vision job (`vision.useFinder`). */
let finderJob: unknown = null;

function reset() {
  project = structuredClone({ name: sample.name, robots: sample.robots, points: sample.points });
  programs = (sample.programs ?? []).map((p) => ({
    id: `p${nextProgram++}`,
    name: p.name,
    source: p.source,
    device: p.device ?? null,
    problems: validateGScript(p.source).diagnostics,
  }));
  storage.clear();
  files.clear();
  variables.clear();
  controlOn = false;
  running = [];
  finderJob = null;
  calls.length = 0;
  stops = 0;
  opened = null;
}

const access: ProjectAccess = {
  key: () => project.name,
  view: async () => structuredClone(project),
  hasDevice: (id) => project.robots.some((r) => r.id === id),
  setPoint: async (name, x, y, z) => {
    const point = { name, x, y, z };
    const at = project.points.findIndex((p) => p.name.toLowerCase() === name.toLowerCase());
    if (at >= 0) project.points[at] = point;
    else project.points.push(point);
    projectChanged();
  },
  findProgram: async (name) => programs.find((p) => p.name.trim().toLowerCase() === name.toLowerCase()) ?? null,
  isRunning: () => false,
  createProgram: async (name, source) => {
    const p: Program = { id: `p${nextProgram++}`, name, source, device: null, problems: validateGScript(source).diagnostics };
    programs.push(p);
    return { id: p.id, name: p.name, defaultDevice: null };
  },
  saveProgram: async (id, source) => {
    const p = programs.find((x) => x.id === id)!;
    p.source = source;
    p.problems = validateGScript(source).diagnostics;
    return { id: p.id, name: p.name, defaultDevice: p.device };
  },
  setProgramDevice: async (id, device) => {
    const p = programs.find((x) => x.id === id)!;
    p.device = device;
    return { id: p.id, name: p.name };
  },
  storage,
  files,
  rights: {
    programSource: async (id) => programs.find((x) => x.id === id)?.source ?? null,
    visionJobs: async () => [{ id: "job1", name: "Camera 1", camera: "camera1", finder: "app" }],
    visionPicture: async (job) => {
      if (job !== "job1") throw Object.assign(new Error(`no vision job ${job}`), { code: "notFound" });
      return { job, name: "Camera 1", width: 640, height: 480, jpeg: drawPicture().split(",")[1], at: Date.now() };
    },
    visionFound: async (job) => {
      if (job !== "job1") throw Object.assign(new Error(`no vision job ${job}`), { code: "notFound" });
      const scene = drawScene();
      return { job, name: "Camera 1", width: 640, height: 480, jpeg: scene.url.split(",")[1], at: Date.now(), parts: scene.parts };
    },
    useFinder: async (id, job, classes) => {
      if (job !== "job1") throw Object.assign(new Error(`no vision job ${job}`), { code: "notFound" });
      if (running.length) throw refused("cellAuto", "a vision job changes only while no program runs");
      finderJob = { job, name: "Camera 1", parts: classes.map((name, i) => ({ id: i + 1, name, class: i, enabled: true })), plugin: id };
      render();
      return structuredClone(finderJob);
    },
    helperState: async () => (helperUrl ? { state: "running", problem: null, output: [`answers at ${helperUrl}`] } : null),
    helperUrl: () => helperUrl,
    journalPicture: async () => drawPicture(),
    journalReport: async (from, to) => ({ from, to, total: { runs: 0, runMs: 0, count: null, faults: 0, faultMs: 0 }, products: [], runs: [], faults: [], parts: [] }),
    devicesList: async () =>
      project.robots.map((r) => ({
        id: r.id,
        name: r.name,
        kind: "robot",
        model: r.model,
        connection: r.connected ? "connected" : "disconnected",
        simulated: r.simulated,
        state: { homed: r.homed, position: r.position },
      })),
    devicesLog: async () => ({ entries: [], nextAfterSeq: 0 }),
    variablesList: async (prefix) => [...variables.values()].filter((v) => !prefix || v.name.startsWith(prefix)),
    variableGet: async (name) => {
      const v = variables.get(name);
      if (!v) throw Object.assign(new Error(`variable ${name} not found`), { code: "notFound" });
      return v;
    },
    variableSet: async (name, value, persistent) => {
      variables.set(name, { name, value, persistent });
      render();
    },
    fetch: async (url, init) => {
      const answer = await fetch(url, { method: init.method, headers: init.headers, body: init.body as BodyInit | undefined, redirect: "manual", signal: AbortSignal.timeout(init.timeoutMs) });
      const headers: Record<string, string> = {};
      answer.headers.forEach((value, name) => (headers[name] = value));
      return { status: answer.status, headers, body: new Uint8Array(await answer.arrayBuffer()) };
    },
    controlAllowed: () => controlOn,
    cell: async () => ({ mode: running.length ? "autoRunning" : "manual", running }),
    act: async (_id, device, action) => act(device, action as { type: string; [k: string]: unknown }),
    run: async (_id, name) => {
      const p = programs.find((x) => x.name === name || x.id === name);
      if (!p) throw Object.assign(new Error(`program ${name} not found`), { code: "notFound" });
      if (p.problems.some((d) => d.severity === "error")) throw Object.assign(new Error(`${p.name} has errors: fix them first`), { code: "scriptInvalid" });
      running = [p.id];
      // The stand-in runs nothing: the program "ends" after a moment.
      window.setTimeout(() => {
        running = running.filter((x) => x !== p.id);
        render();
      }, 1500);
      render();
      return { program: p.id, state: "running" };
    },
    stopProgram: async (_id, name) => {
      const p = programs.find((x) => x.name === name || x.id === name);
      running = running.filter((x) => x !== p?.id);
      render();
      return { program: p?.id ?? name, state: "stopped" };
    },
    namespaces: () => [],
  },
};

const refused = (code: string, message: string) => Object.assign(new Error(message), { code });

/** One action of a sample robot, with the app's main checks: connected, Manual, homed, reach. */
function act(device: string, action: { type: string; [k: string]: unknown }): unknown {
  const r = project.robots.find((x) => x.id === device);
  if (!r) throw refused("notFound", `no device ${device}`);
  if (!r.connected) throw refused("notConnected", `${r.name} is not connected`);
  if (running.length) throw refused("cellAuto", "a program is running: manual and remote control is limited to queries");
  if (action.type === "home") {
    r.homed = true;
    r.position = { x: 0, y: 0, z: r.workspace ? r.workspace.zMax - 20 : -300 };
  } else if (action.type === "moveTo" || action.type === "jog") {
    if (!r.homed) throw refused("notHomed", `${r.name} must be homed first`);
    const at = { ...(r.position ?? { x: 0, y: 0, z: -300 }) };
    if (action.type === "jog") at[action.axis as "x" | "y" | "z"] += Number(action.distance);
    else {
      const target = (action.target ?? {}) as Record<string, number | null>;
      for (const k of ["x", "y", "z"] as const) if (typeof target[k] === "number") at[k] = action.relative ? at[k] + target[k]! : target[k]!;
    }
    const w = r.workspace;
    if (w && (Math.hypot(at.x, at.y) > w.radius || at.z < w.zMin || at.z > w.zMax)) {
      throw refused("outOfWorkspace", `(${at.x}, ${at.y}, ${at.z}) is out of ${r.name}'s reach`);
    }
    r.position = at;
  } else if (!["setOutput", "setEndEffector", "readInputs", "queryPosition"].includes(action.type)) {
    throw refused("unsupported", `the stand-in does not play ${action.type}`);
  }
  projectChanged();
  return { device, replies: ["Ok"] };
}

/** A camera picture of a few parts on a belt, different each time, and where its parts are. */
function drawPicture(): string {
  return drawScene().url;
}

function drawScene(): { url: string; parts: unknown[] } {
  const parts: unknown[] = [];
  const canvas = document.createElement("canvas");
  canvas.width = 640;
  canvas.height = 480;
  const g = canvas.getContext("2d")!;
  g.fillStyle = "#3a3d42";
  g.fillRect(0, 0, 640, 480);
  let seed = ++shots * 9301 + 49297;
  const random = () => ((seed = (seed * 9301 + 49297) % 233280) / 233280);
  const colours = ["#e8505b", "#f9d56e", "#14b1ab", "#f3ecc2"];
  for (let i = 0; i < 3 + Math.floor(random() * 4); i++) {
    g.fillStyle = colours[Math.floor(random() * colours.length)];
    const x = 60 + random() * 520;
    const y = 60 + random() * 360;
    g.beginPath();
    if (random() < 0.5) {
      const r = 22 + random() * 18;
      g.arc(x, y, r, 0, Math.PI * 2);
      parts.push({ part: 1, name: "Round", cx: x, cy: y, length: 2 * r, width: 2 * r, angle: null, unclear: false });
    } else {
      // A block turned on the belt.
      const turn = (random() - 0.5) * 120;
      g.save();
      g.translate(x, y);
      g.rotate((-turn * Math.PI) / 180);
      g.rect(-30, -20, 60, 40);
      g.restore();
      parts.push({ part: 2, name: "Block", cx: x, cy: y, length: 60, width: 40, angle: turn, unclear: false });
    }
    g.fill();
  }
  g.fillStyle = "#fff";
  g.font = "14px sans-serif";
  g.fillText(`stand-in picture ${shots}`, 12, 466);
  return { url: canvas.toDataURL("image/jpeg", 0.9), parts };
}

function info(): PluginInfo {
  return {
    manifest: plugin.manifest!,
    enabled: true,
    installedAt: 0,
    source: "file",
    sha256: "0".repeat(64),
    size: 0,
    control: controlOn,
  };
}

const phone = standInPhone({
  controlOn: () => controlOn,
  robot: (id) => project.robots.find((x) => x.id === id),
  moved: () => projectChanged(),
  post: (view) => post({ dx: DX, event: "phone", data: view }),
});

const host: Host = {
  get plugin() {
    return info();
  },
  context: (): PluginContext => ({ sdk: PLUGIN_SDK, language: lang, theme, colors: colors(theme) }),
  core: (method, params) => pluginCoreCall(plugin.manifest!, method, params, access),
  get t() {
    return translator(lang);
  },
  openProgram: (id) => {
    opened = id;
    tab = "programs";
    render();
  },
  stop: () => stopped(),
  phone: (method, params) => phone.call(method, params),
};

// ───────────────────────────── the frame ─────────────────────────────

const $ = <T extends HTMLElement = HTMLElement>(id: string) => document.getElementById(id) as T | null;
const escape = (s: string) => s.replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]!);
const frame = () => $<HTMLIFrameElement>("frame");

function post(message: unknown) {
  frame()?.contentWindow?.postMessage(message, "*");
}

function sendContext() {
  post({ dx: DX, event: "context", data: host.context() });
}

let projectTimer = 0;
function projectChanged() {
  window.clearTimeout(projectTimer);
  projectTimer = window.setTimeout(() => post({ dx: DX, event: "project" }), 300);
  render();
}

let stopTimer = 0;
function stopped() {
  stops++;
  document.body.classList.add("stopped");
  window.clearTimeout(stopTimer);
  stopTimer = window.setTimeout(() => document.body.classList.remove("stopped"), 2500);
  render();
}

window.addEventListener("message", (event) => {
  const win = frame()?.contentWindow;
  if (!win || event.source !== win || !plugin.manifest) return;
  const request = parseRequest(event.data);
  if (!request) return;
  const call: Call = { at: Date.now(), method: request.method, params: request.params ?? null };
  calls.push(call);
  if (calls.length > 200) calls.shift();
  void answer(request, host).then((reply) => {
    if ("error" in reply) call.error = reply.error;
    else call.result = reply.result;
    if (frame()?.contentWindow === win) win.postMessage(reply, "*");
    render();
  });
});

// Esc is STOP everywhere in the app.
window.addEventListener("keydown", (event) => {
  if (event.key === "Escape") stopped();
});

/** Put the page in the frame, as the app's browser preview does (`srcdoc`), its policy inside it. */
let loading = 0;
async function loadPage() {
  const f = frame();
  if (!f) return;
  const ticket = ++loading;
  const page = await (await fetch(`/page?v=${encodeURIComponent(version)}`)).text();
  if (ticket !== loading) return;
  // As in the app, the drive a page set up ends with the page.
  phone.pageClosed();
  f.srcdoc = page;
}

async function readPlugin() {
  plugin = await (await fetch("/api/plugin")).json();
}

async function watch() {
  try {
    const now = await (await fetch("/api/version")).text();
    if (now !== version) {
      const first = version === "";
      version = now;
      const before = JSON.stringify(sample);
      sample = await (await fetch("/api/project")).json();
      await readPlugin();
      if (first || JSON.stringify(sample) !== before) reset();
      render();
      await loadPage();
    }
  } catch {
    // The dev server stopped; try again.
  }
  window.setTimeout(watch, 700);
}

// ───────────────────────────── the side panel ─────────────────────────────

function short(value: unknown): string {
  const text = JSON.stringify(value);
  if (text === undefined) return "";
  return text.length > 160 ? `${text.slice(0, 157)}…` : text;
}

function robotRow(r: PluginRobot) {
  const flag = (key: "connected" | "homed" | "simulated") =>
    `<label><input type="checkbox" data-robot="${escape(r.id)}" data-flag="${key}" ${r[key] ? "checked" : ""}> ${key}</label>`;
  const at = r.position;
  return `<div class="card">
    <b>${escape(r.name)}</b> <span class="muted">${escape(r.id)} · ${escape(r.modelName ?? r.model)}</span>
    <div class="flags">${flag("connected")}${flag("homed")}${flag("simulated")}</div>
    <div class="pos">Tool at
      ${(["x", "y", "z"] as const).map((k) => `<input type="number" step="1" data-robot="${escape(r.id)}" data-axis="${k}" value="${at ? at[k] : ""}" placeholder="${k}" ${at ? "" : "disabled"}>`).join("")}
    </div>
    <div class="muted">${r.workspace ? `reach: radius ${r.workspace.radius} mm, Z ${r.workspace.zMin} to ${r.workspace.zMax}` : "no reach limits"}</div>
  </div>`;
}

function problemsOf(p: Program) {
  if (!p.problems.length) return `<span class="good">GScript check: no problems</span>`;
  return p.problems
    .map((d) => `<div class="${d.severity === "error" ? "bad" : "warn"}">line ${d.line}: ${escape(d.message)}</div>`)
    .join("");
}

function panel(): string {
  switch (tab) {
    case "programs":
      if (!programs.length) return `<p class="muted">No program yet.</p>`;
      return programs
        .map(
          (p) => `<details class="card" ${p.id === opened ? "open" : ""} data-program="${escape(p.id)}">
          <summary><b>${escape(p.name)}</b> <span class="muted">${escape(p.id)}${p.device ? ` · on ${escape(p.device)}` : ""}${p.id === opened ? " · opened in the editor" : ""}</span></summary>
          ${problemsOf(p)}
          <pre>${escape(p.source)}</pre></details>`,
        )
        .join("");
    case "calls":
      if (!calls.length) return `<p class="muted">No call yet.</p>`;
      return [...calls]
        .reverse()
        .map(
          (c) => `<div class="call ${c.error ? "bad" : ""}"><b>${escape(c.method)}</b> ${escape(short(c.params))}
          <div class="muted">${c.error ? `${escape(c.error.code)}: ${escape(c.error.message)}` : c.result === undefined ? "…" : `→ ${escape(short(c.result))}`}</div></div>`,
        )
        .join("");
    case "files": {
      const prefix = plugin.manifest ? `${project.name}|${plugin.manifest.id}|` : "\u0000";
      const mine = [...files].filter(([k]) => k.startsWith(prefix));
      const vars = [...variables.values()];
      return `${mine.map(([k, v]) => `<div class="mono">${escape(k.slice(prefix.length))} <span class="muted">${v.length} B</span></div>`).join("") || `<p class="muted">No file in the plugin's folder yet.</p>`}
        <h3>Variables</h3>
        ${vars.map((v) => `<div class="mono">${escape(v.name)} = ${escape(short(v.value))}</div>`).join("") || `<p class="muted">None.</p>`}`;
    }
    case "storage": {
      const value = plugin.manifest ? storage.get(`${project.name}|${plugin.manifest.id}`) : undefined;
      return value === undefined ? `<p class="muted">Nothing saved with app.save() yet.</p>` : `<pre>${escape(JSON.stringify(value, null, 2))}</pre>`;
    }
    default:
      return `${
        plugin.manifest?.permissions.includes("devices.control")
          ? `<div class="card"><label><input type="checkbox" id="control" ${controlOn ? "checked" : ""}> <b>Allow this plugin to control</b></label>
             <div class="muted">As the app's switch: off at start. Cell: ${running.length ? "Auto (a program runs)" : "Manual"}.</div></div>`
          : ""
      }${project.robots.map(robotRow).join("") || `<p class="muted">No robot.</p>`}
        <h3>Taught points</h3>
        ${project.points.map((p) => `<div class="mono">${escape(p.name)} = (${p.x}, ${p.y}, ${p.z})</div>`).join("") || `<p class="muted">None.</p>`}`;
  }
}

function header(): string {
  const m = plugin.manifest;
  const name = m ? escape(m.name[lang] ?? m.name.en) : "Plugin";
  const check = plugin.errors.length
    ? `<span class="bad">${plugin.errors.length} check error(s)</span>`
    : plugin.warnings.length
      ? `<span class="warn">${plugin.warnings.length} warning(s)</span>`
      : `<span class="good">check passed</span>`;
  return `<header>
    <span class="icon">${plugin.icon ?? ""}</span>
    <b>${name}</b> <span class="muted">${m ? `${escape(m.id)} ${escape(m.version)} · ${m.permissions.map(escape).join(", ") || "no permissions"}` : ""}</span>
    ${check}
    <span class="grow"></span>
    <select id="lang" title="The app's language">${(["en", "vi"] as const).map((l) => `<option ${l === lang ? "selected" : ""}>${l}</option>`).join("")}</select>
    <select id="theme" title="Light or dark">${(["light", "dark"] as const).map((x) => `<option ${x === theme ? "selected" : ""}>${x}</option>`).join("")}</select>
    <button id="reload">Reload page</button>
    <button id="reset" title="The sample project of dev/project.json, again">Reset project</button>
    <span class="stop">STOP (Esc)${stops ? ` × ${stops}` : ""}</span>
  </header>`;
}

function notes(): string {
  const lines = [
    ...(plugin.buildError ? [`<div class="bad"><b>The page did not build:</b><pre>${escape(plugin.buildError)}</pre></div>`] : []),
    ...plugin.errors.map((e) => `<div class="bad">error: ${escape(e)}</div>`),
    ...plugin.warnings.map((w) => `<div class="warn">warning: ${escape(w)}</div>`),
  ];
  return lines.length ? `<div class="notes">${lines.join("")}</div>` : "";
}

function render() {
  const root = document.documentElement;
  root.dataset.theme = theme;
  for (const [name, value] of Object.entries(colors(theme))) root.style.setProperty(`--${name}`, value);
  const shell = $("shell");
  if (!shell) return;
  $("top")!.innerHTML = header() + notes();
  const tabs = ["project", "programs", "calls", "files", "storage"]
    .map((x) => `<button data-tab="${x}" class="${x === tab ? "on" : ""}">${x}${x === "programs" && programs.length ? ` (${programs.length})` : ""}${x === "calls" && calls.length ? ` (${calls.length})` : ""}</button>`)
    .join("");
  $("side")!.innerHTML = `<nav>${tabs}</nav><div class="body">${panel()}</div>`;
  bind();
}

function bind() {
  $<HTMLSelectElement>("lang")?.addEventListener("change", (e) => {
    lang = (e.target as HTMLSelectElement).value as Lang;
    localStorage.setItem("dxdev.lang", lang);
    sendContext();
    render();
  });
  $<HTMLSelectElement>("theme")?.addEventListener("change", (e) => {
    theme = (e.target as HTMLSelectElement).value as Theme;
    localStorage.setItem("dxdev.theme", theme);
    sendContext();
    render();
  });
  $("reload")?.addEventListener("click", () => void loadPage());
  $<HTMLInputElement>("control")?.addEventListener("change", (e) => {
    controlOn = (e.target as HTMLInputElement).checked;
    phone.controlChanged();
    render();
  });
  $("reset")?.addEventListener("click", () => {
    reset();
    render();
    void loadPage();
  });
  document.querySelectorAll<HTMLButtonElement>("[data-tab]").forEach((b) =>
    b.addEventListener("click", () => {
      tab = b.dataset.tab!;
      localStorage.setItem("dxdev.tab", tab);
      render();
    }),
  );
  document.querySelectorAll<HTMLInputElement>("input[data-flag]").forEach((input) =>
    input.addEventListener("change", () => {
      const r = project.robots.find((x) => x.id === input.dataset.robot);
      if (!r) return;
      const flag = input.dataset.flag as "connected" | "homed" | "simulated";
      r[flag] = input.checked;
      if (flag === "connected" && !r.connected) {
        r.homed = false;
        r.position = null;
      }
      if (flag === "connected" && r.connected && !r.position) r.position = { x: 0, y: 0, z: r.workspace ? r.workspace.zMax - 20 : -300 };
      projectChanged();
    }),
  );
  document.querySelectorAll<HTMLInputElement>("input[data-axis]").forEach((input) =>
    input.addEventListener("change", () => {
      const r = project.robots.find((x) => x.id === input.dataset.robot);
      const value = Number(input.value);
      if (!r?.position || !Number.isFinite(value)) return;
      r.position[input.dataset.axis as "x" | "y" | "z"] = value;
      // Positions change all the time: the app does not tell the page; it asks when it needs them.
      render();
    }),
  );
}

// For a test or an AI assistant driving this page: what the plugin did, and a way to change the project.
Object.assign(window, {
  dxDev: {
    get calls() {
      return structuredClone(calls);
    },
    get programs() {
      return programs.map((p) => ({ id: p.id, name: p.name, device: p.device, source: p.source, problems: p.problems }));
    },
    get project() {
      return structuredClone(project);
    },
    get storage() {
      return plugin.manifest ? structuredClone(storage.get(`${project.name}|${plugin.manifest.id}`) ?? null) : null;
    },
    get plugin() {
      return structuredClone(plugin);
    },
    get stops() {
      return stops;
    },
    /** The plugin's own files, as text. */
    get files() {
      const prefix = plugin.manifest ? `${project.name}|${plugin.manifest.id}|` : "\u0000";
      return Object.fromEntries([...files].filter(([k]) => k.startsWith(prefix)).map(([k, v]) => [k.slice(prefix.length), new TextDecoder().decode(v)]));
    },
    get variables() {
      return Object.fromEntries([...variables.values()].map((v) => [v.name, v.value]));
    },
    /** The finder the page chose for the sample vision job (`vision.useFinder`). */
    get finderJob() {
      return structuredClone(finderJob);
    },
    /** Answer `helper.fetch` with a helper program run by hand at `url` (`http://127.0.0.1:8899`), or none. */
    setHelper(url: string | null) {
      helperUrl = url;
      render();
    },
    /** Turn the control switch on or off, as the person at the computer does in the app. */
    setControl(on: boolean) {
      controlOn = on;
      phone.controlChanged();
      render();
    },
    /** What the page's phone link is now, as `app.phone.state()` tells it. */
    get phoneState() {
      return phone.view;
    },
    /** The pretend phone: `{ connected: true }` joins the link the page opened; then `hold`,
     * `spray`, `at` (mm from where the button went down) and `turn` (W U V degrees) move it. */
    phone(change: PhoneChange) {
      return phone.set(change);
    },
    /** Change a robot (connected, homed, position…) as the app would see it. */
    setRobot(id: string, change: Partial<PluginRobot>) {
      const r = project.robots.find((x) => x.id === id);
      if (!r) throw new Error(`no robot ${id}`);
      Object.assign(r, change);
      projectChanged();
    },
    setLanguage(next: Lang) {
      lang = next;
      sendContext();
      render();
    },
    setTheme(next: Theme) {
      theme = next;
      sendContext();
      render();
    },
    /** Put `value` where the page keeps its own data (as `app.save` does), then load the page
     * again: the way to pick a robot or an option of a `<select>` from a script. */
    setStorage(value: unknown) {
      if (!plugin.manifest) throw new Error("the plugin did not build");
      storage.set(`${project.name}|${plugin.manifest.id}`, structuredClone(value));
      render();
      return loadPage();
    },
    reload: loadPage,
    reset() {
      reset();
      render();
      return loadPage();
    },
  },
});

frame()?.addEventListener("load", sendContext);
render();
void watch();
