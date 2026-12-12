// Delta X Paint: glue and paint on a six-joint arm of the project. The Glue page lays beads
// along the strokes of a DXF or SVG drawing placed on a work frame (glue.ts); the Paint page
// covers a face of a work frame with zig-zag passes, the gun square to it (spray.ts). Each
// writes a GScript program the user reads and runs, tries it on the robot's simulated twin and
// plays the try in the app's 3D view.

import { AppError, connect, type DryRunReport, type Project, type Robot } from "../../sdk";
import { GUN, gunProblem, isArm, tilt, type Gun } from "./common";
import { BEAD, beadProblem, beadStats, glueProgram, ordered, placed, type Bead } from "./glue";
import { FACE, faceProblem, passCount, passes, runUp, sprayProgram, type Face } from "./spray";
import { glueWords, sprayWords, text, type Key, type Lang } from "./text";
import { drawBeads, drawFace, type Colors } from "./view";

const app = connect();

type Page = "glue" | "paint";

interface Kept {
  page: Page;
  robot: string | null;
  tool: string | null;
  gun: Gun;
  bead: Bead;
  face: Face;
  glueName: string;
  paintName: string;
  /** Names of the programs this page has saved: saving one again replaces it. */
  made?: string[];
}

let kept: Kept = {
  page: "glue",
  robot: null,
  tool: null,
  gun: { ...GUN },
  bead: structuredClone(BEAD),
  face: { ...FACE },
  glueName: "Glue",
  paintName: "Paint",
};

let project: Project = { name: "", robots: [], points: [] };
let lang: Lang = "en";
let note: { kind: "ok" | "error" | "warn"; text: string } | null = null;
let tried: { kind: "ok" | "error" | "warn"; text: string } | null = null;
let saved: { id: string; name: string } | null = null;
let busy = false;

const t = (key: Key, vars?: Record<string, string | number>) => text(lang, key, vars);
const escape = (s: string) => s.replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]!);
const fix = (v: number, digits = 1) => String(Math.round(v * 10 ** digits) / 10 ** digits);

function robot(): Robot | null {
  return project.robots.find((x) => x.id === kept.robot) ?? project.robots.find((x) => isArm(x)) ?? project.robots[0] ?? null;
}
const frameNames = () => (robot()?.frames ?? []).map((f) => f.name);
const frameOf = (name: string | null) => (robot()?.frames ?? []).find((f) => f.name === name) ?? null;

let saveTimer = 0;
function keep() {
  window.clearTimeout(saveTimer);
  saveTimer = window.setTimeout(() => void app.save(kept).catch(() => {}), 500);
}

function message(e: unknown): string {
  if (!(e instanceof AppError)) return String(e);
  const own = { conflict: "error.conflict", busy: "error.busy" } as const;
  const key = own[e.code as keyof typeof own];
  return key ? `${t(key)} (${e.message})` : e.message;
}

function setPath(path: string, value: unknown) {
  const keys = path.split(".");
  let o = kept as unknown as Record<string, unknown>;
  for (const k of keys.slice(0, -1)) o = o[k] as Record<string, unknown>;
  o[keys[keys.length - 1]] = value;
}

// ---- Fields ----

function num(label: Key, path: string, value: number, step = "any") {
  return `<label class="field">${t(label)}<input type="number" step="${step}" data-set="${path}" data-num="1" value="${fix(value, 3)}"></label>`;
}

function str(label: Key, path: string, value: string) {
  return `<label class="field">${t(label)}<input data-set="${path}" value="${escape(value)}"></label>`;
}

function select(label: Key, path: string, value: string, options: [string, string][], nullable = false) {
  const opts = options.map(([v, l]) => `<option value="${escape(v)}" ${v === value ? "selected" : ""}>${escape(l)}</option>`).join("");
  return `<label class="field">${t(label)}<select data-set="${path}" ${nullable ? 'data-null="1"' : ""}>${opts}</select></label>`;
}

function check(label: Key, path: string, value: boolean) {
  return `<label class="tick"><input type="checkbox" data-check="${path}" ${value ? "checked" : ""}>${t(label)}</label>`;
}

const row = (...cells: string[]) => `<div class="row">${cells.join("")}</div>`;
const section = (title: Key, ...body: string[]) => `<section><h2>${t(title)}</h2>${body.join("")}</section>`;

function duration(s: number): string {
  if (s < 90) return `${Math.round(s)} s`;
  const m = Math.round(s / 60);
  return m < 90 ? `${m} min` : `${Math.floor(m / 60)} h ${m % 60} min`;
}

// ---- The page ----

function partSection(frame: string | null, required: boolean): string {
  const bot = robot();
  const names = frameNames();
  const frames: [string, string][] = [...(required ? [] : [["", t("part.robotFrame")] as [string, string]]), ...names.map((n) => [n, n] as [string, string])];
  if (required && !frame && names.length) frames.unshift(["", "—"]);
  const path = kept.page === "glue" ? "bead.frame" : "face.frame";
  const lean = frame ? tilt(frameOf(frame)!) : null;
  const tools: [string, string][] = [["", t("part.noTool")], ...(bot?.tools ?? []).map((x) => [x.name, `${x.name} (${fix(x.length, 0)} mm)`] as [string, string])];
  return section(
    "part.title",
    names.length || !required ? select("part.frame", path, frame ?? "", frames, true) : "",
    !names.length ? `<p class="hint">${t("part.noFrames")}</p>` : "",
    kept.page === "paint" ? `<p class="hint">${t("face.frameHint")}</p>` : "",
    lean !== null && lean > 0.5 ? `<small>${t("part.tilt", { deg: fix(lean, 0) })}</small>` : "",
    select("part.tool", "tool", kept.tool ?? "", tools, true),
  );
}

function gunSection(): string {
  const g = kept.gun;
  return section(
    "gun.title",
    row(num("gun.output", "gun.output", g.output, "1"), num("gun.before", "gun.before", g.before, "10"), num("gun.after", "gun.after", g.after, "10")),
    check("gun.onTool", "gun.onTool", g.onTool),
    `<small>${t("gun.hint")}</small>`,
  );
}

function programSection(problem: string | null, name: "glueName" | "paintName", source: string | null): string {
  const replace = saved !== null || (kept.made ?? []).includes(kept[name].trim());
  return section(
    "program.title",
    str("program.name", name, kept[name]),
    problem ? `<p class="warn">${escape(problem)}</p>` : "",
    `<div class="tools">
      <button class="btn primary" data-act="create" ${problem || busy ? "disabled" : ""}>${t(replace ? "program.update" : "program.create")}</button>
      <button class="btn" data-act="try" ${problem || busy ? "disabled" : ""}>${t("program.try")}</button>
      ${saved ? `<button class="btn" data-act="open">${t("program.open")}</button>` : ""}
    </div>`,
    `<small>${t("program.tryHint")}</small>`,
    tried ? `<p class="${tried.kind}">${escape(tried.text)}</p>` : "",
    source ? `<label class="field">${t("program.text")}<textarea readonly rows="14">${escape(source)}</textarea></label>` : "",
  );
}

function gluePage(bot: Robot): string {
  const b = kept.bead;
  const s = beadStats(b);
  const why = gunProblem(kept.gun) ?? beadProblem(b, frameNames());
  const problem = why ? t(`${why}.bad` as Key) : null;
  const source = problem ? null : glueProgram(b, kept.gun, kept.tool, bot, glueWords(lang));
  return [
    partSection(b.frame, false),
    section(
      "bead.title",
      `<label class="field">${t("bead.file")}<input type="file" id="drawing" accept=".dxf,.svg"></label>`,
      b.file ? `<small>${escape(b.file)} · ${t("bead.read", { strokes: s.strokes, points: s.points, length: fix(s.length, 0) })}</small>` : "",
      row(num("bead.width", "bead.width", b.width), num("bead.turn", "bead.turn", b.turn)),
      row(num("bead.x", "bead.x", b.x), num("bead.y", "bead.y", b.y)),
      row(num("bead.top", "bead.top", b.top), num("bead.gap", "bead.gap", b.gap), num("bead.clear", "bead.clear", b.clear)),
      row(num("bead.speed", "bead.speed", b.speed), num("bead.travel", "bead.travel", b.travel)),
      s.strokes ? `<small>${t("bead.seconds", { time: duration(s.seconds) })}</small>` : "",
      s.cut ? `<p class="warn">${t("bead.cut", { n: s.cut })}</p>` : "",
    ),
    gunSection(),
    programSection(problem, "glueName", source),
  ].join("");
}

function paintPage(bot: Robot): string {
  const f = kept.face;
  const why = gunProblem(kept.gun) ?? faceProblem(f, frameNames());
  const problem = why ? t(`${why}.bad` as Key) : null;
  const source = problem ? null : sprayProgram(f, kept.gun, kept.tool, bot, sprayWords(lang));
  const across = f.along === "x" ? f.width : f.length;
  const n = passCount(across, f.spray, f.overlap);
  const up = runUp(f.speed, f.accel);
  return [
    partSection(f.frame, true),
    section("face.title", row(num("face.length", "face.length", f.length), num("face.width", "face.width", f.width))),
    section(
      "spray.title",
      row(num("spray.width", "face.spray", f.spray), num("spray.overlap", "face.overlap", f.overlap, "5")),
      row(num("spray.standoff", "face.standoff", f.standoff), num("spray.past", "face.past", f.past)),
      row(select("spray.along", "face.along", f.along, [["x", t("spray.alongX")], ["y", t("spray.alongY")]]), num("spray.coats", "face.coats", f.coats, "1")),
      check("spray.cross", "face.cross", f.cross),
      row(num("spray.speed", "face.speed", f.speed), num("spray.accel", "face.accel", f.accel, "100")),
      row(num("spray.travel", "face.travel", f.travel), num("spray.clear", "face.clear", f.clear)),
      `<small>${t("spray.passes", { passes: n, spacing: fix(n > 1 ? across / (n - 1) : 0), coats: f.coats })} ${t("spray.runUp", { runUp: fix(up) })}</small>`,
      up > f.past ? `<p class="warn">${t("spray.runUpShort", { past: fix(f.past), runUp: fix(up) })}</p>` : "",
    ),
    gunSection(),
    programSection(problem, "paintName", source),
  ].join("");
}

function render() {
  const bot = robot();
  const side = document.querySelector("aside")?.scrollTop ?? 0;
  const robots = project.robots
    .map((x) => `<option value="${escape(x.id)}" ${x.id === bot?.id ? "selected" : ""}>${escape(x.name)}${x.modelName ? ` · ${escape(x.modelName)}` : ""}${x.simulated ? ` (${t("simulated")})` : ""}</option>`)
    .join("");
  const pages = (["glue", "paint"] as Page[]).map((p) => `<button class="tab ${kept.page === p ? "on" : ""}" data-act="page" data-i="${p}">${t(`page.${p}` as Key)}</button>`).join("");
  const body = !bot ? "" : !isArm(bot) ? `<section><p class="warn">${t("robot.notArm")}</p></section>` : kept.page === "glue" ? gluePage(bot) : paintPage(bot);
  document.body.innerHTML = `
  <main>
    <aside>
      <nav class="tabs pages">${pages}</nav>
      <section>
        ${bot ? `<label class="field">${t("robot.label")}<select data-set="robot">${robots}</select></label>
          <small>${t(bot.connected ? "connected" : "offline")} · ${t(bot.homed ? "homed" : "notHomed")}${bot.modelName ? ` · ${escape(bot.modelName)}` : ""}</small>` : `<p class="hint">${t("robot.none")}</p>`}
      </section>
      ${body}
      ${note ? `<p class="${note.kind}">${escape(note.text)}</p>` : ""}
    </aside>
    <div class="preview"><canvas id="view"></canvas></div>
  </main>`;
  const aside = document.querySelector("aside");
  if (aside) aside.scrollTop = side;
  draw();
}

// ---- The picture ----

function color(name: string, fallback: string): string {
  return getComputedStyle(document.documentElement).getPropertyValue(name).trim() || fallback;
}

function colors(): Colors {
  const dark = document.documentElement.dataset.theme === "dark";
  return {
    bg: color("--dx-bg", "#fff"),
    line: color("--dx-border-strong", "rgba(0,0,0,.25)"),
    text: color("--dx-text", "#1c1c1a"),
    text3: color("--dx-text-3", "#8b8a84"),
    accent: color("--dx-accent", "#2563eb"),
    part: dark ? "rgba(255,255,255,.08)" : "rgba(0,0,0,.05)",
    spray: dark ? "rgba(96,165,250,.16)" : "rgba(37,99,235,.12)",
    x: "#dc2626",
    y: "#16a34a",
  };
}

function draw() {
  const c = document.querySelector<HTMLCanvasElement>("#view");
  if (!c) return;
  const box = c.getBoundingClientRect();
  const dpr = window.devicePixelRatio || 1;
  c.width = Math.max(1, Math.round(box.width * dpr));
  c.height = Math.max(1, Math.round(box.height * dpr));
  const g = c.getContext("2d");
  if (!g) return;
  g.scale(dpr, dpr);
  if (!isArm(robot())) return g.clearRect(0, 0, box.width, box.height);
  if (kept.page === "glue") drawBeads(g, box.width, box.height, ordered(placed(kept.bead)), colors(), t("view.empty"));
  else drawFace(g, box.width, box.height, kept.face, faceProblem(kept.face, frameNames()) === "face.frame" || !faceProblem(kept.face, frameNames()) ? passes(kept.face) : [], colors());
}

// ---- Actions ----

function report(r: DryRunReport) {
  if (r.verdict === "timeLimit") return { kind: "error" as const, text: t("try.limit") };
  if (r.verdict !== "completed") return { kind: "error" as const, text: t("try.failed", { why: r.error ? `${r.error.message}${r.error.line ? ` (${r.error.line})` : ""}` : r.verdict }) };
  if (r.collisions?.length) {
    const c = r.collisions[0];
    return { kind: "error" as const, text: t("try.collisions", { n: r.collisions.length, what: c.name ?? c.with, line: c.line ?? "?" }) };
  }
  return { kind: "ok" as const, text: t("try.ok", { time: duration(r.simulatedMs / 1000) }) };
}

function source(bot: Robot, trial: boolean): string {
  return kept.page === "glue" ? glueProgram(kept.bead, kept.gun, kept.tool, bot, glueWords(lang), trial) : sprayProgram(kept.face, kept.gun, kept.tool, bot, sprayWords(lang), trial);
}

async function create() {
  const bot = robot();
  if (!bot) return;
  busy = true;
  render();
  try {
    const name = (kept.page === "glue" ? kept.glueName : kept.paintName).trim() || (kept.page === "glue" ? "Glue" : "Paint");
    saved = await app.saveProgram({ name, source: source(bot, false), device: bot.id });
    kept.made = [...new Set([...(kept.made ?? []), saved.name])];
    keep();
    note = { kind: "ok", text: t("program.saved", { name: saved.name }) };
  } catch (e) {
    note = { kind: "error", text: message(e) };
  }
  busy = false;
  render();
}

async function tryIt() {
  const bot = robot();
  if (!bot) return;
  busy = true;
  tried = { kind: "warn", text: t("try.running") };
  render();
  try {
    const r = await app.dryRun({
      source: source(bot, true),
      device: bot.id,
      homed: true,
      maxSeconds: 3600,
      show: true,
      pathPoints: 3000,
      name: kept.page === "glue" ? kept.glueName : kept.paintName,
    });
    tried = report(r);
  } catch (e) {
    tried = { kind: "error", text: message(e) };
  }
  busy = false;
  render();
}

async function readDrawing(file: File) {
  note = { kind: "warn", text: t("bead.reading") };
  render();
  try {
    const textOf = await file.text();
    const { strokes } = await app.readDrawing(file.name, textOf, kept.bead.width, 0.2);
    kept.bead.file = file.name;
    kept.bead.strokes = strokes.map((s) => s.map(([x, y]) => [Math.round(x * 1000) / 1000, Math.round(y * 1000) / 1000] as [number, number]));
    note = null;
  } catch (e) {
    note = { kind: "error", text: message(e) };
  }
  saved = null;
  tried = null;
  keep();
  render();
}

function act(what: string, arg: string) {
  switch (what) {
    case "page":
      kept.page = arg as Page;
      saved = null;
      tried = null;
      note = null;
      keep();
      return render();
    case "create":
      return void create();
    case "try":
      return void tryIt();
    case "open":
      if (saved) void app.openProgram(saved.id).catch((e) => ((note = { kind: "error", text: message(e) }), render()));
      return;
  }
}

/** A drawing read at one width, shown at another: its strokes scale with it. */
function rescale(from: number, to: number) {
  if (!(from > 0 && to > 0) || from === to) return;
  const k = to / from;
  kept.bead.strokes = kept.bead.strokes.map((s) => s.map(([x, y]) => [x * k, y * k] as [number, number]));
}

function bind() {
  document.body.addEventListener("click", (event) => {
    const button = (event.target as HTMLElement).closest<HTMLElement>("[data-act]");
    if (button && !(button as HTMLButtonElement).disabled) act(button.dataset.act!, button.dataset.i ?? "");
  });
  document.body.addEventListener("change", (event) => {
    const input = event.target as HTMLInputElement;
    if (input.id === "drawing") {
      const file = input.files?.[0];
      if (file) void readDrawing(file);
      return;
    }
    if (input.dataset.check) setPath(input.dataset.check, input.checked);
    else if (input.dataset.set) {
      const path = input.dataset.set;
      if (input.dataset.num) {
        const value = Number(input.value);
        if (input.value.trim() === "" || !Number.isFinite(value)) return render();
        if (path === "bead.width") rescale(kept.bead.width, value);
        setPath(path, value);
      } else if (input.dataset.null) setPath(path, input.value || null);
      else setPath(path, input.value);
      if (path === "robot") kept.tool = null;
    } else return;
    saved = null;
    tried = null;
    keep();
    render();
  });
  window.addEventListener("resize", () => draw());
}

async function reread() {
  try {
    project = await app.project();
  } catch (e) {
    note = { kind: "error", text: message(e) };
  }
  render();
}

/** What was kept, laid over the defaults (a page of a newer or older version keeps working). */
function restore(stored: Partial<Kept> | null) {
  if (!stored) return;
  kept = {
    ...kept,
    ...stored,
    gun: { ...GUN, ...stored.gun },
    bead: { ...BEAD, ...stored.bead },
    face: { ...FACE, ...stored.face },
  };
}

async function start() {
  lang = app.context().language;
  app.onContext((c) => {
    lang = c.language;
    render();
  });
  app.onProjectChange(() => void reread());
  bind();
  const stored = await app.load<Partial<Kept>>().catch(() => null);
  restore(stored);
  await reread();
  if (!stored) {
    // The first time: the arm's tool named like a gun, and frames named like a jig or a face.
    const bot = robot();
    const tools = bot?.tools ?? [];
    kept.tool = (tools.find((x) => /gun|nozzle|glue|paint|spray|súng|keo|sơn/i.test(x.name)) ?? null)?.name ?? null;
    const names = frameNames();
    kept.bead.frame = names.find((n) => /jig|glue|part|gá|keo/i.test(n)) ?? null;
    kept.face.frame = names.find((n) => /face|panel|paint|mặt|sơn/i.test(n)) ?? names[0] ?? null;
    render();
  }
}

void start();
