// The page of the example plugin "Square path". It shows every kind of call a plugin makes:
// read the project (`app.project()`), follow it as it changes (`onProjectChange`), save a
// taught point (`savePoint`), keep its settings (`load` / `save`), write a program
// (`saveProgram`) and show it (`openProgram`), in the app's language and colours.
//
// Change it into your own plugin: the rules are in AGENTS.md.

import { AppError, connect, type Project, type Robot } from "../sdk";
import { DEFAULTS, corners, reachProblems, squareProgram, type SquareSettings } from "./square";
import { text, type Key, type Lang } from "./text";

const app = connect();

interface Settings extends SquareSettings {
  robot: string | null;
  name: string;
}

let settings: Settings = { ...DEFAULTS, robot: null, name: "" };
let project: Project = { name: "", robots: [], points: [] };
let lang: Lang = "en";
let note: { kind: "ok" | "error"; text: string } | null = null;

const t = (key: Key, vars?: Record<string, string | number>) => text(lang, key, vars);
const $ = <T extends HTMLElement = HTMLElement>(id: string) => document.getElementById(id) as T;
const escape = (s: string) => s.replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]!);

function robot(): Robot | null {
  return project.robots.find((r) => r.id === settings.robot) ?? project.robots[0] ?? null;
}

/** The app keeps these for the open project; saved a moment after the last change. */
let saveTimer = 0;
function keep() {
  window.clearTimeout(saveTimer);
  saveTimer = window.setTimeout(() => void app.save(settings).catch(() => {}), 500);
}

/** A refusal for the user: the app's messages are in English, so the codes the user can meet
 * get the page's own words, with the app's message after them. */
function message(e: unknown): string {
  if (!(e instanceof AppError)) return String(e);
  const own = { conflict: "error.conflict", busy: "error.busy" } as const;
  const key = own[e.code as keyof typeof own];
  return key ? `${t(key)} (${e.message})` : e.message;
}

function field(label: string, id: keyof SquareSettings, step = 1, hint = "") {
  return `<label class="field"><span>${escape(label)}</span>
    <input id="${id}" type="number" step="${step}" value="${settings[id]}">
    ${hint ? `<small>${escape(hint)}</small>` : ""}</label>`;
}

/** The square on the robot's reach, seen from above (Y up). */
function preview(): string {
  const r = robot();
  const reach = r?.workspace?.radius ?? 200;
  const view = reach * 1.1;
  const pts = corners(settings).map(([x, y]) => `${x},${-y}`).join(" ");
  const tool = r?.position ? `<circle cx="${r.position.x}" cy="${-r.position.y}" r="${view / 60}" class="tool"/>` : "";
  return `<svg viewBox="${-view} ${-view} ${view * 2} ${view * 2}" role="img">
    <circle r="${reach}" class="reach"/>
    <polygon points="${pts}" class="square"/>
    ${tool}
  </svg>`;
}

function render() {
  const r = robot();
  const problems = reachProblems(settings, r?.workspace ?? null);
  const robots = project.robots
    .map((x) => `<option value="${escape(x.id)}" ${x.id === r?.id ? "selected" : ""}>${escape(x.name)}${x.simulated ? ` (${t("simulated")})` : ""}</option>`)
    .join("");
  // Drawing the page again must not scroll it back to the top.
  const scrolled = { page: window.scrollY, side: document.querySelector("aside")?.scrollTop ?? 0 };
  document.body.innerHTML = `
  <main>
    <aside>
      <section>
        <h2>${t("robot")}</h2>
        ${r ? `<select id="robot">${robots}</select>
          <small>${t("robot.state", { connected: t(r.connected ? "connected" : "offline"), homed: t(r.homed ? "homed" : "notHomed") })}</small>` : `<p class="hint">${t("robot.none")}</p>`}
      </section>
      <section>
        <h2>${t("square")}</h2>
        <div class="row">${field(t("size"), "size")}${field(t("laps"), "laps")}</div>
        <div class="row">${field(t("x"), "x")}${field(t("y"), "y")}</div>
        <button id="here" class="btn" ${r?.position ? "" : "disabled"}>${t("here")}</button>
        ${r?.position ? "" : `<small>${t("here.none")}</small>`}
        ${field(t("z"), "z", 1, t("z.hint"))}
        <div class="row">${field(t("lift"), "lift")}${field(t("speed"), "speed")}</div>
      </section>
      <section>
        <label class="field"><span>${t("name")}</span>
          <input id="name" type="text" maxlength="80" placeholder="${escape(t("name.default"))}" value="${escape(settings.name)}"></label>
        ${problems.map((p) => `<p class="warn">${t(p)}</p>`).join("")}
        <button id="create" class="btn primary" ${r && problems.length === 0 ? "" : "disabled"}>${t("create")}</button>
        ${note ? `<p class="${note.kind}">${escape(note.text)}</p>` : ""}
        <small>${t("after")}</small>
      </section>
    </aside>
    <div class="preview">${preview()}</div>
  </main>`;
  document.querySelector("aside")?.scrollTo(0, scrolled.side);
  window.scrollTo(0, scrolled.page);
  bind();
}

function bind() {
  $<HTMLSelectElement>("robot")?.addEventListener("change", (e) => {
    settings.robot = (e.target as HTMLSelectElement).value;
    keep();
    render();
  });
  for (const id of ["size", "x", "y", "z", "lift", "speed", "laps"] as const) {
    $<HTMLInputElement>(id).addEventListener("change", (e) => {
      const value = Number((e.target as HTMLInputElement).value);
      if (Number.isFinite(value)) settings[id] = value;
      keep();
      render();
    });
  }
  $<HTMLInputElement>("name").addEventListener("input", (e) => {
    settings.name = (e.target as HTMLInputElement).value;
    keep();
  });
  $("here").addEventListener("click", () => void centreHere());
  $("create").addEventListener("click", () => void create());
}

/** Take the centre from where the tool is, and keep it as a taught point. */
async function centreHere() {
  const p = robot()?.position;
  if (!p) return;
  settings.x = Math.round(p.x * 10) / 10;
  settings.y = Math.round(p.y * 10) / 10;
  settings.z = Math.round(p.z * 10) / 10;
  try {
    // A plugin's points begin with its namespace (plugin.json): "Square".
    await app.savePoint({ name: "SquareCentre", x: settings.x, y: settings.y, z: settings.z });
    note = { kind: "ok", text: t("here.saved", { name: "SquareCentre" }) };
  } catch (e) {
    note = { kind: "error", text: message(e) };
  }
  keep();
  render();
}

async function create() {
  const r = robot();
  if (!r) return;
  const name = settings.name.trim() || t("name.default");
  const source = squareProgram(
    settings,
    {
      title: t("program.title", { size: settings.size, z: settings.z, laps: settings.laps }),
      check: t("program.check"),
      workZ: t("program.workZ"),
      safeZ: t("program.safeZ"),
      speed: t("program.speed"),
      assert: t("program.assert"),
      home: t("program.home"),
    },
    // On a simulated robot the program runs without the check.
    r.simulated ? r.id : null,
  );
  try {
    const made = await app.saveProgram({ name, source, device: r.id });
    await app.openProgram(made.id);
    note = { kind: "ok", text: t("made", { name: made.name }) };
  } catch (e) {
    note = { kind: "error", text: message(e) };
  }
  render();
}

async function reread() {
  try {
    project = await app.project();
  } catch (e) {
    note = { kind: "error", text: message(e) };
  }
  render();
}

async function start() {
  lang = app.context().language;
  app.onContext((c) => {
    lang = c.language;
    render();
  });
  app.onProjectChange(() => void reread());
  const kept = await app.load<Partial<Settings>>().catch(() => null);
  if (kept) settings = { ...settings, ...kept };
  await reread();
}

void start();
