// The stand-in app of the plugin starter kit (`plugins/starter/dev`): the page a plugin
// author opens with `npm run dev`. It runs the plugin's page in the app's sealed frame and
// answers its calls with the app's own code: `bridge.ts` (the window's side, the drawing
// helpers, in the app's words), `calls.ts` (what the core checks) on a sample project, and
// the mock's GScript check for every program the page saves. Built into
// `plugins/starter/dev/host.js` by `npm run plugins`. OWNER: ui-plugins.

import tokens from "../../src/styles/tokens.css?raw";
import type { Diagnostic } from "../../src/api/types";
import type { PluginInfo, PluginManifest } from "../../src/api/pluginTypes";
import { paths } from "../../src/i18n/paths";
import { program } from "../../src/i18n/program";
import { validateGScript } from "../../src/api/mock/programs/checker";
import { DX, PAGE_COLORS, answer, parseRequest, type Host, type PluginContext } from "../../src/features/plugins/bridge";
import { pluginCoreCall, type PluginProjectView, type PluginRobot, type ProjectAccess } from "../../src/features/plugins/calls";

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
};

function info(): PluginInfo {
  return {
    manifest: plugin.manifest!,
    enabled: true,
    installedAt: 0,
    source: "file",
    sha256: "0".repeat(64),
    size: 0,
  };
}

const host: Host = {
  get plugin() {
    return info();
  },
  context: (): PluginContext => ({ sdk: 1, language: lang, theme, colors: colors(theme) }),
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
  if (ticket === loading) f.srcdoc = page;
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
    case "storage": {
      const value = plugin.manifest ? storage.get(`${project.name}|${plugin.manifest.id}`) : undefined;
      return value === undefined ? `<p class="muted">Nothing saved with app.save() yet.</p>` : `<pre>${escape(JSON.stringify(value, null, 2))}</pre>`;
    }
    default:
      return `${project.robots.map(robotRow).join("") || `<p class="muted">No robot.</p>`}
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
  const tabs = ["project", "programs", "calls", "storage"]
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
