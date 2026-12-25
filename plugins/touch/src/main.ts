// Delta X Touch: a robot with a touch pen becomes a finger for testing phones and touch
// screens. The page finds the screen on the robot (three spots the pen is taken to), lays
// taps, swipes and typed text on a screenshot, makes the accuracy, line and endurance
// tests, and writes the GScript that does it; the user reads that program and runs it.
// The phone's touch log comes back as a file and is measured against the plan.

import { AppError, connect, type Project, type Robot } from "../../sdk";
import { FAST_SLIDE, LIMITS, MAX_DEVICES, MOTION, ONE_DEVICE, deviceOffsets, fastestSlide, motionProblems, reach, touchProgram, type Motion, type ProgramTexts, type Tray } from "./program";
import { gridReport, lineReport, parseLog, type GridReport, type LineReport, type Log } from "./report";
import { cornerPixels, mm, screenFrom, screenProblems, shape, toRobot, type Mark, type P3, type Px, type Screen } from "./screen";
import { NO_KEYBOARD, POINT_KINDS, stepPixels, stepProblems, touchCount, untypable, type Keyboard, type PointKind, type Step } from "./steps";
import { enduranceSteps, gridPoints, gridSteps, lineSteps, testLines, type Line } from "./tests";
import { text, type Key, type Lang } from "./text";
// The phone's side: a page of its own, carried here as text for the user to copy out.
import RECORDER from "../recorder.html?raw";

const app = connect();

type Plan = { kind: "grid"; points: Px[] } | { kind: "lines"; lines: Line[] };
type Tab = "screen" | "script" | "tests" | "report";
type KeyName = keyof Keyboard;

interface Settings {
  robot: string | null;
  device: string;
  width: number;
  height: number;
  marks: Mark[];
  motion: Motion;
  tray: Tray;
  steps: Step[];
  keyboard: Keyboard;
  loops: number;
  loopWait: number;
  name: string;
  grid: { cols: number; rows: number; margin: number };
  lines: { count: number; margin: number; ms: number };
  endurance: { x: number; y: number; times: number; gap: number };
  /** A small copy of the screenshot, kept with the project. */
  shot: string | null;
  /** The last test written: what a report is measured against. */
  plan: Plan | null;
  report: { limit: number; reach: number; judgeFit: boolean; scaleX: number; scaleY: number };
}

const marksAt = (width: number, height: number): Mark[] => cornerPixels(width, height).map((px) => ({ px, at: null }));

let settings: Settings = {
  robot: null,
  device: "",
  width: 1080,
  height: 2400,
  marks: marksAt(1080, 2400),
  motion: { ...MOTION },
  tray: structuredClone(ONE_DEVICE),
  steps: [],
  keyboard: { ...NO_KEYBOARD },
  loops: 1,
  loopWait: 0,
  name: "",
  grid: { cols: 5, rows: 9, margin: 60 },
  lines: { count: 5, margin: 60, ms: 1500 },
  endurance: { x: 540, y: 1200, times: 1000, gap: 200 },
  shot: null,
  plan: null,
  report: { limit: 1, reach: 0, judgeFit: true, scaleX: 1, scaleY: 1 },
};

let project: Project = { name: "", robots: [], points: [] };
let lang: Lang = "en";
let tab: Tab = "screen";
/** What a click on the picture does now. */
let tool: { kind: PointKind; first: Px | null } | { key: KeyName } | { mark: number } | { spot: true } | null = null;
let note: { kind: "ok" | "error"; text: string } | null = null;
/** The screenshot as loaded, sharper than the copy that is kept. */
let shotFull: string | null = null;
let log: Log | null = null;
let logName = "";
let recorderShown = false;
let recorderSelected = false;

const MARK_POINTS = ["TouchMark1", "TouchMark2", "TouchMark3"];
const PARK = "TouchPark";
const KEYS: KeyName[] = ["q", "p", "space", "enter"];

const t = (key: Key, vars?: Record<string, string | number>) => text(lang, key, vars);
const escape = (s: string) => s.replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]!);
const fix = (v: number, digits = 2) => String(Math.round(v * 10 ** digits) / 10 ** digits);

function robot(): Robot | null {
  return project.robots.find((r) => r.id === settings.robot) ?? project.robots[0] ?? null;
}

function screen(): Screen | null {
  return screenFrom(settings.marks, settings.width, settings.height);
}

/** The app keeps these for the open project; saved a moment after the last change. */
let saveTimer = 0;
function keep() {
  window.clearTimeout(saveTimer);
  saveTimer = window.setTimeout(() => void app.save(settings).catch(() => {}), 500);
}

/** A refusal for the user: the app's messages are in English, so the codes the user can
 * meet get the page's own words, with the app's message after them. */
function message(e: unknown): string {
  if (!(e instanceof AppError)) return String(e);
  const own = { conflict: "error.conflict", busy: "error.busy" } as const;
  const key = own[e.code as keyof typeof own];
  return key ? `${t(key)} (${e.message})` : e.message;
}

// ---- What is wrong, and whether a program can be written ----

interface Verdict {
  blocks: string[];
  warns: string[];
}

function verdict(steps: Step[]): Verdict {
  const r = robot();
  const blocks: string[] = [];
  const warns: string[] = [];
  if (!r) blocks.push(t("robot.none"));
  const problems = screenProblems(settings.marks, settings.width, settings.height);
  for (const p of problems) (p === "missing" || p === "line" || p === "small" ? blocks : warns).push(t(`screen.${p}`));
  for (const key of motionProblems(settings.motion)) blocks.push(t("motion.range", { name: t(`motion.${key}`), lo: LIMITS[key][0], hi: LIMITS[key][1] }));
  const devices = settings.tray.cols * settings.tray.rows;
  if (!(Number.isInteger(settings.tray.cols) && Number.isInteger(settings.tray.rows) && devices >= 1 && devices <= MAX_DEVICES)) blocks.push(t("tray.range", { max: MAX_DEVICES }));
  else if (devices > 1) {
    const flat = (p: P3) => Math.hypot(p.x, p.y) < 1;
    if ((settings.tray.cols > 1 && flat(settings.tray.col)) || (settings.tray.rows > 1 && flat(settings.tray.row))) blocks.push(t("tray.untaught"));
  }
  if (steps.length === 0) blocks.push(t("script.empty"));
  for (const { index, problem } of stepProblems(steps, settings.keyboard, settings.width, settings.height)) {
    const step = steps[index];
    const extra = problem === "untypable" && step.kind === "type" ? ` ${untypable(settings.keyboard, step.text).join(" ")}` : "";
    blocks.push(`${t("step.n", { n: index + 1 })}: ${t(`problem.${problem}`)}${extra}`);
  }
  if (!(Number.isInteger(settings.loops) && settings.loops >= 1 && settings.loops <= 100000)) blocks.push(t("loops.range"));
  const s = screen();
  if (s && r) {
    if (!r.workspace) warns.push(t("reach.unknown"));
    const found = reach({ screen: s, motion: settings.motion, steps, keyboard: settings.keyboard, tray: settings.tray }, r.workspace);
    if (found.outside > 0) blocks.push(t("reach.outside", { n: found.outside }));
    if (found.height) blocks.push(t("reach.height"));
    const fastest = fastestSlide(s, steps);
    if (fastest > FAST_SLIDE) warns.push(t("slide.fast", { v: Math.round(fastest), max: FAST_SLIDE }));
  }
  if (steps.some((x) => x.kind === "check") && !project.points.some((p) => p.name === PARK)) warns.push(t("park.none"));
  return { blocks, warns };
}

function programTexts(title: string): ProgramTexts {
  const k = (name: keyof ProgramTexts) => t(`program.${name}` as Key);
  const names: (keyof ProgramTexts)[] = [
    "check", "hover", "press", "lift", "speed", "touchSpeed", "tapMs", "gapMs", "settleMs", "loops", "safeZ", "trayCols", "trayRows", "colStep", "rowStep",
    "device", "fails", "assertChecked", "assertPress", "assertHover", "assertSafe", "spot", "over", "home", "nextDevice", "type", "checkStep", "checkFailed",
    "park", "done", "doneFails",
  ];
  const texts = Object.fromEntries(names.map((n) => [n, k(n)])) as unknown as ProgramTexts;
  texts.title = title;
  texts.screen = t("program.screen", { w: settings.width, h: settings.height });
  return texts;
}

/** Write the program of `steps` and show it; `plan` is kept for the report of a test. */
async function create(steps: Step[], title: string, name: string, loops: number, loopWait: number, plan: Plan | null) {
  const r = robot();
  const s = screen();
  if (!r || !s || verdict(steps).blocks.length > 0) return;
  const source = touchProgram(
    {
      texts: programTexts(title),
      screen: s,
      motion: settings.motion,
      steps,
      keyboard: settings.keyboard,
      loops,
      loopWait,
      tray: settings.tray,
      // On a simulated robot the program runs without the check.
      simulator: r.simulated ? r.id : null,
      robot: r.id,
      park: project.points.some((p) => p.name === PARK) ? PARK : null,
    },
    r.workspace?.zMax ?? null,
  );
  try {
    const made = await app.saveProgram({ name, source, device: r.id });
    await app.openProgram(made.id);
    note = { kind: "ok", text: t("made", { name: made.name }) };
    if (plan) {
      settings.plan = plan;
      log = null;
      keep();
    }
  } catch (e) {
    note = { kind: "error", text: message(e) };
  }
  render();
}

function deviceName(): string {
  return settings.device.trim() || t("device.default");
}

function testSteps(kind: "grid" | "lines" | "endurance"): { steps: Step[]; plan: Plan | null } {
  const { width, height } = settings;
  if (kind === "grid") {
    const points = gridPoints(settings.grid.cols, settings.grid.rows, settings.grid.margin, width, height);
    return { steps: gridSteps(points), plan: { kind: "grid", points } };
  }
  if (kind === "lines") {
    const lines = testLines(settings.lines.count, settings.lines.margin, width, height);
    return { steps: lineSteps(lines, settings.lines.ms), plan: { kind: "lines", lines } };
  }
  return { steps: enduranceSteps([settings.endurance.x, settings.endurance.y], settings.endurance.times, settings.endurance.gap), plan: null };
}

function testProblem(kind: "grid" | "lines" | "endurance"): string | null {
  const whole = (v: number, lo: number, hi: number) => Number.isInteger(v) && v >= lo && v <= hi;
  if (kind === "grid" && !(whole(settings.grid.cols, 1, 60) && whole(settings.grid.rows, 1, 60) && settings.grid.cols * settings.grid.rows >= 3)) return t("grid.range");
  if (kind === "lines" && !whole(settings.lines.count, 1, 30)) return t("lines.range");
  if (kind === "endurance" && !(whole(settings.endurance.times, 1, 100000) && settings.endurance.gap >= 0)) return t("endurance.range");
  return null;
}

// ---- Teaching: the app's own points are the truth ----

async function position(): Promise<P3 | null> {
  project = await app.project();
  const p = robot()?.position;
  return p ? { x: mm(p.x), y: mm(p.y), z: mm(p.z) } : null;
}

async function teach(what: { mark: number } | { tray: "col" | "row" } | { park: true }) {
  try {
    const p = await position();
    if (!p) {
      note = { kind: "error", text: t("teach.none") };
    } else if ("mark" in what) {
      settings.marks[what.mark].at = p;
      await app.savePoint({ name: MARK_POINTS[what.mark], ...p });
      note = { kind: "ok", text: t("teach.saved", { name: MARK_POINTS[what.mark] }) };
    } else if ("tray" in what) {
      const first = settings.marks[0].at;
      if (first) {
        settings.tray[what.tray] = { x: mm(p.x - first.x), y: mm(p.y - first.y), z: mm(p.z - first.z) };
        note = { kind: "ok", text: t("tray.saved") };
      }
    } else {
      await app.savePoint({ name: PARK, ...p });
      note = { kind: "ok", text: t("teach.saved", { name: PARK }) };
      project = await app.project();
    }
  } catch (e) {
    note = { kind: "error", text: message(e) };
  }
  keep();
  render();
}

// ---- The picture: the screen in its pixels, and where it lies on the robot ----

function report(): { grid: GridReport | null; lines: LineReport | null } {
  const s = screen();
  if (!log || !settings.plan || !s) return { grid: null, lines: null };
  const k = shape(s);
  const pitch = { x: k.pitchX, y: k.pitchY };
  const plan = settings.plan;
  const auto = Math.min(settings.width, settings.height) / 12;
  const reachPx = settings.report.reach > 0 ? settings.report.reach : auto;
  if (plan.kind === "grid") return { grid: gridReport(plan.points, log.strokes, pitch, settings.report.limit, reachPx, settings.report.judgeFit), lines: null };
  return { grid: null, lines: lineReport(plan.lines, log.strokes, pitch, settings.report.limit, reachPx) };
}

function picture(): string {
  const { width: w, height: h } = settings;
  const m = Math.round(w * 0.05);
  const r = w / 45;
  const font = w / 22;
  const parts: string[] = [];
  const shot = shotFull ?? settings.shot;
  parts.push(`<rect x="0" y="0" width="${w}" height="${h}" rx="${w / 30}" class="glass"/>`);
  if (shot) parts.push(`<image href="${shot}" x="0" y="0" width="${w}" height="${h}" preserveAspectRatio="none" opacity="0.92"/>`);
  const dot = (p: Px, cls: string, label = "") =>
    `<circle cx="${p[0]}" cy="${p[1]}" r="${r}" class="${cls}"/>${label ? `<text x="${p[0]}" y="${p[1]}" dy="0.35em" font-size="${font * 0.8}" class="label">${escape(label)}</text>` : ""}`;
  const arrow = (a: Px, b: Px, cls: string) => `<line x1="${a[0]}" y1="${a[1]}" x2="${b[0]}" y2="${b[1]}" class="${cls}" stroke-width="${r / 2.5}" marker-end="url(#head)"/>`;
  if (tab === "screen") {
    settings.marks.forEach((mark, i) => parts.push(dot(mark.px, mark.at ? "mark done" : "mark", String(i + 1))));
  } else if (tab === "script") {
    for (const key of KEYS) {
      const p = settings.keyboard[key];
      if (p) parts.push(dot(p, "key", key === "space" ? "␣" : key === "enter" ? "⏎" : key));
    }
    settings.steps.forEach((step, i) => {
      const px = stepPixels(step, settings.keyboard);
      if (step.kind === "swipe" || step.kind === "drag") parts.push(arrow(px[0], px[1], "path"));
      if (step.kind === "type") px.forEach((p) => parts.push(`<circle cx="${p[0]}" cy="${p[1]}" r="${r / 2}" class="typed"/>`));
      else if (px[0]) parts.push(dot(px[0], "step", String(i + 1)));
    });
    if (tool && "kind" in tool && tool.first) parts.push(dot(tool.first, "step pending"));
  } else if (tab === "tests") {
    const grid = gridPoints(settings.grid.cols, settings.grid.rows, settings.grid.margin, w, h);
    grid.forEach((p) => parts.push(`<circle cx="${p[0]}" cy="${p[1]}" r="${r / 2}" class="typed"/>`));
    parts.push(dot([settings.endurance.x, settings.endurance.y], "step", "×"));
  } else {
    const found = report();
    if (settings.plan?.kind === "lines") settings.plan.lines.forEach((l) => parts.push(`<line x1="${l.from[0]}" y1="${l.from[1]}" x2="${l.to[0]}" y2="${l.to[1]}" class="planned" stroke-width="${r / 4}"/>`));
    if (log && settings.plan?.kind === "lines") {
      for (const s of log.strokes) parts.push(`<polyline points="${s.points.map((p) => p.join(",")).join(" ")}" class="felt" stroke-width="${r / 3}"/>`);
    }
    if (found.grid) {
      // Errors are small against the screen: drawn longer so they can be seen.
      const worst = Math.max(1, ...found.grid.taps.map((x) => (x.got ? Math.hypot(x.got[0] - x.want[0], x.got[1] - x.want[1]) : 0)));
      const gain = Math.max(1, Math.min(60, w / 14 / worst));
      for (const tap of found.grid.taps) {
        if (!tap.got) parts.push(dot(tap.want, "missed", "✕"));
        else {
          parts.push(`<circle cx="${tap.want[0]}" cy="${tap.want[1]}" r="${r / 2.5}" class="typed"/>`);
          const end: Px = [tap.want[0] + (tap.got[0] - tap.want[0]) * gain, tap.want[1] + (tap.got[1] - tap.want[1]) * gain];
          parts.push(`<line x1="${tap.want[0]}" y1="${tap.want[1]}" x2="${end[0]}" y2="${end[1]}" class="felt" stroke-width="${r / 3}"/><circle cx="${end[0]}" cy="${end[1]}" r="${r / 2.2}" class="feltdot"/>`);
        }
      }
    } else if (settings.plan?.kind === "grid") settings.plan.points.forEach((p) => parts.push(`<circle cx="${p[0]}" cy="${p[1]}" r="${r / 2.5}" class="typed"/>`));
  }
  return `<svg id="picture" viewBox="${-m} ${-m} ${w + 2 * m} ${h + 2 * m}" role="img" aria-label="${escape(t("picture"))}" class="${tool ? "aim" : ""}">
    <defs><marker id="head" viewBox="0 0 10 10" refX="8" refY="5" markerWidth="5" markerHeight="5" orient="auto-start-reverse"><path d="M0 0L10 5L0 10z" class="headfill"/></marker></defs>
    ${parts.join("")}
  </svg>`;
}

/** The screens of every device on the robot's reach, seen from above (Y up). */
function onRobot(): string {
  const r = robot();
  const s = screen();
  const radius = r?.workspace?.radius ?? 200;
  const view = radius * 1.12;
  const quads = s
    ? deviceOffsets(settings.tray).map((o) => {
        const corners: Px[] = [[0, 0], [s.width, 0], [s.width, s.height], [0, s.height]];
        const points = corners.map((c) => toRobot(s, c)).map((p) => `${p.x + o.x},${-(p.y + o.y)}`);
        return `<polygon points="${points.join(" ")}" class="device"/>`;
      })
    : [];
  const first = s ? toRobot(s, [0, 0]) : null;
  const tool = r?.position ? `<circle cx="${r.position.x}" cy="${-r.position.y}" r="${view / 45}" class="tool"/>` : "";
  return `<svg viewBox="${-view} ${-view} ${view * 2} ${view * 2}" role="img" aria-label="${escape(t("onRobot"))}">
    <circle r="${radius}" class="reach"/>
    ${quads.join("")}
    ${first ? `<circle cx="${first.x}" cy="${-first.y}" r="${view / 60}" class="origin"/>` : ""}
    ${tool}
  </svg>`;
}

// ---- The controls ----

/** A number or text field bound to a value of the settings by its path. */
function field(label: string, path: string, opts: { step?: number; text?: boolean; hint?: string; max?: number } = {}): string {
  const value = path.split(".").reduce<unknown>((o, k) => (o as Record<string, unknown>)?.[k], settings);
  const attrs = opts.text ? `type="text" maxlength="${opts.max ?? 80}"` : `type="number" step="${opts.step ?? 1}" data-num="1"`;
  return `<label class="field"><span>${escape(label)}</span>
    <input data-set="${path}" ${attrs} value="${escape(String(value ?? ""))}">
    ${opts.hint ? `<small>${escape(opts.hint)}</small>` : ""}</label>`;
}

function screenTab(): string {
  const r = robot();
  const s = screen();
  const k = s ? shape(s) : null;
  const here = r?.position ? "" : "disabled";
  const marks = settings.marks
    .map((mark, i) => {
      const at = mark.at ? `X${fix(mark.at.x, 1)} Y${fix(mark.at.y, 1)} Z${fix(mark.at.z, 1)}` : t("mark.untaught");
      return `<div class="mark-row">
        <b>${i + 1}</b>
        ${field(t("px.x"), `marks.${i}.px.0`)}${field(t("px.y"), `marks.${i}.px.1`)}
        <button class="icon ${tool && "mark" in tool && tool.mark === i ? "on" : ""}" data-act="pick-mark" data-i="${i}" title="${escape(t("mark.pick"))}">⌖</button>
        <button class="btn" data-act="teach-mark" data-i="${i}" ${here}>${t("teach")}</button>
        <small class="${mark.at ? "ok" : ""}">${escape(at)}</small>
      </div>`;
    })
    .join("");
  const devices = settings.tray.cols * settings.tray.rows;
  const step = (p: P3) => `ΔX${fix(p.x, 1)} ΔY${fix(p.y, 1)} ΔZ${fix(p.z, 1)}`;
  const parked = project.points.find((p) => p.name === PARK);
  return `
  <section>
    <h2>${t("device")}</h2>
    ${field(t("device.name"), "device", { text: true })}
    <div class="row">${field(t("device.width"), "width")}${field(t("device.height"), "height")}</div>
    <small>${t("device.hint")}</small>
  </section>
  <section>
    <h2>${t("marks")}</h2>
    <small>${t("marks.hint")}</small>
    ${marks}
    <button class="btn" data-act="corners">${t("marks.corners")}</button>
    ${!r?.position ? `<small>${t("teach.none")}</small>` : ""}
    ${k ? `<small>${t("screen.size", { w: fix(k.widthMm, 1), h: fix(k.heightMm, 1), pitch: fix(k.pitchX, 4), tilt: fix(k.top - k.bottom, 1) })}</small>` : ""}
  </section>
  <section>
    <h2>${t("motion")}</h2>
    <div class="row">${field(t("motion.hover"), "motion.hover", { step: 0.5 })}${field(t("motion.press"), "motion.press", { step: 0.1 })}</div>
    <small>${t("motion.press.hint")}</small>
    <div class="row">${field(t("motion.speed"), "motion.speed")}${field(t("motion.touchSpeed"), "motion.touchSpeed")}</div>
    <div class="row">${field(t("motion.tapMs"), "motion.tapMs")}${field(t("motion.gapMs"), "motion.gapMs")}</div>
    <div class="row">${field(t("motion.lift"), "motion.lift", { step: 0.5 })}${field(t("motion.clearance"), "motion.clearance")}</div>
  </section>
  <section>
    <h2>${t("tray")}</h2>
    <div class="row">${field(t("tray.cols"), "tray.cols")}${field(t("tray.rows"), "tray.rows")}</div>
    ${
      devices > 1
        ? `<small>${t("tray.hint")}</small>
      ${settings.tray.cols > 1 ? `<button class="btn" data-act="teach-tray" data-i="col" ${here || (settings.marks[0].at ? "" : "disabled")}>${t("tray.teachCol")}</button><small>${step(settings.tray.col)}</small>` : ""}
      ${settings.tray.rows > 1 ? `<button class="btn" data-act="teach-tray" data-i="row" ${here || (settings.marks[0].at ? "" : "disabled")}>${t("tray.teachRow")}</button><small>${step(settings.tray.row)}</small>` : ""}`
        : `<small>${t("tray.one")}</small>`
    }
  </section>
  <section>
    <h2>${t("camera")}</h2>
    <small>${t("camera.hint")}</small>
    <button class="btn" data-act="teach-park" ${here}>${t("camera.teach")}</button>
    <small class="${parked ? "ok" : ""}">${parked ? `${PARK}: X${fix(parked.x, 1)} Y${fix(parked.y, 1)} Z${fix(parked.z, 1)}` : t("camera.none")}</small>
    ${field(t("motion.settleMs"), "motion.settleMs")}
  </section>`;
}

function stepRow(step: Step, i: number): string {
  const p = `steps.${i}`;
  const mini = (label: string, path: string, extra = "") => `<label class="mini"><span>${escape(label)}</span><input data-set="${path}" type="number" data-num="1" ${extra} value="${escape(String(path.split(".").reduce<unknown>((o, k) => (o as Record<string, unknown>)?.[k], settings) ?? ""))}"></label>`;
  let fields = "";
  switch (step.kind) {
    case "tap":
    case "doubleTap":
      fields = mini("X", `${p}.x`) + mini("Y", `${p}.y`);
      break;
    case "longPress":
      fields = mini("X", `${p}.x`) + mini("Y", `${p}.y`) + mini("ms", `${p}.ms`);
      break;
    case "swipe":
      fields = mini("X", `${p}.x`) + mini("Y", `${p}.y`) + mini("→X", `${p}.x2`) + mini("→Y", `${p}.y2`) + mini("ms", `${p}.ms`);
      break;
    case "drag":
      fields = mini("X", `${p}.x`) + mini("Y", `${p}.y`) + mini("→X", `${p}.x2`) + mini("→Y", `${p}.y2`) + mini(t("step.hold"), `${p}.hold`) + mini("ms", `${p}.ms`);
      break;
    case "wait":
      fields = mini("ms", `${p}.ms`);
      break;
    case "type":
      fields = `<input class="wide" data-set="${p}.text" type="text" maxlength="200" placeholder="${escape(t("step.type.hint"))}" value="${escape(step.text)}">`;
      break;
    case "check":
      fields = `<input class="wide" data-set="${p}.job" type="text" maxlength="80" placeholder="${escape(t("step.check.job"))}" value="${escape(step.job)}">
        <select data-set="${p}.expect">${(["found", "pass", "text"] as const).map((x) => `<option value="${x}" ${step.expect === x ? "selected" : ""}>${t(`expect.${x}`)}</option>`).join("")}</select>
        ${step.expect === "text" ? `<input class="wide" data-set="${p}.text" type="text" maxlength="200" placeholder="${escape(t("step.check.text"))}" value="${escape(step.text)}">` : ""}
        <select data-set="${p}.onFail">${(["stop", "count"] as const).map((x) => `<option value="${x}" ${step.onFail === x ? "selected" : ""}>${t(`onFail.${x}`)}</option>`).join("")}</select>
        <label class="tick"><input type="checkbox" data-check="${p}.log" ${step.log ? "checked" : ""}>${t("step.check.log")}</label>`;
      break;
    case "repeat":
      fields = mini("×", `${p}.times`);
      break;
    case "end":
      break;
  }
  return `<div class="step-row ${step.kind === "repeat" || step.kind === "end" ? "block" : ""}">
    <div class="step-head"><b>${i + 1}</b><span>${t(`kind.${step.kind}`)}</span>
      <span class="grow"></span>
      <button class="icon" data-act="step-up" data-i="${i}" title="${escape(t("step.up"))}" ${i === 0 ? "disabled" : ""}>↑</button>
      <button class="icon" data-act="step-down" data-i="${i}" title="${escape(t("step.down"))}" ${i === settings.steps.length - 1 ? "disabled" : ""}>↓</button>
      <button class="icon" data-act="step-del" data-i="${i}" title="${escape(t("step.delete"))}">✕</button></div>
    ${fields ? `<div class="step-fields">${fields}</div>` : ""}
  </div>`;
}

function verdictHtml(v: Verdict): string {
  return v.blocks.map((b) => `<p class="error">${escape(b)}</p>`).join("") + v.warns.map((w) => `<p class="warn">${escape(w)}</p>`).join("");
}

function scriptTab(): string {
  const v = verdict(settings.steps);
  const active = tool && "kind" in tool ? tool.kind : null;
  const activeKey = tool && "key" in tool ? tool.key : null;
  const touches = touchCount(settings.steps, settings.keyboard) * settings.tray.cols * settings.tray.rows * Math.max(1, settings.loops);
  return `
  <section>
    <h2>${t("shot")}</h2>
    <input id="shot" type="file" accept="image/*">
    <small>${t("shot.hint")}</small>
  </section>
  <section>
    <h2>${t("add")}</h2>
    <div class="tools">${POINT_KINDS.map((k) => `<button class="btn ${active === k ? "on" : ""}" data-act="tool" data-i="${k}">${t(`kind.${k}`)}</button>`).join("")}</div>
    <small>${active ? t(active === "swipe" || active === "drag" ? "add.two" : "add.one") : t("add.hint")}</small>
    <div class="tools">${(["wait", "type", "check", "repeat", "end"] as const).map((k) => `<button class="btn" data-act="add" data-i="${k}">${t(`kind.${k}`)}</button>`).join("")}</div>
  </section>
  <section>
    <h2>${t("keyboard")}</h2>
    <small>${t("keyboard.hint")}</small>
    <div class="tools">${KEYS.map((k) => `<button class="btn ${activeKey === k ? "on" : ""} ${settings.keyboard[k] ? "set" : ""}" data-act="key" data-i="${k}">${t(`key.${k}`)}</button>`).join("")}</div>
  </section>
  <section>
    <h2>${t("steps")} (${settings.steps.length})</h2>
    ${settings.steps.length ? settings.steps.map(stepRow).join("") : `<small>${t("steps.none")}</small>`}
    ${settings.steps.length ? `<button class="btn" data-act="clear">${t("steps.clear")}</button>` : ""}
  </section>
  <section>
    <div class="row">${field(t("loops"), "loops")}${field(t("loopWait"), "loopWait")}</div>
    ${field(t("name"), "name", { text: true })}
    ${verdictHtml(v)}
    <button class="btn primary" data-act="create-script" ${v.blocks.length ? "disabled" : ""}>${t("create")}</button>
    ${settings.steps.length && !v.blocks.length ? `<small>${t("touches", { n: touches })}</small>` : ""}
    ${noteHtml()}
    <small>${t("after")}</small>
  </section>`;
}

function noteHtml(): string {
  return note ? `<p class="${note.kind}">${escape(note.text)}</p>` : "";
}

function testsTab(): string {
  const block = (kind: "grid" | "lines" | "endurance", body: string) => {
    const problem = testProblem(kind);
    const v = problem ? { blocks: [problem], warns: [] } : verdict(testSteps(kind).steps);
    return `<section>
      <h2>${t(`test.${kind}`)}</h2>
      <small>${t(`test.${kind}.hint`)}</small>
      ${body}
      ${verdictHtml(v)}
      <button class="btn primary" data-act="create-test" data-i="${kind}" ${v.blocks.length ? "disabled" : ""}>${t("create")}</button>
    </section>`;
  };
  const spot = tool && "spot" in tool;
  return (
    block("grid", `<div class="row">${field(t("grid.cols"), "grid.cols")}${field(t("grid.rows"), "grid.rows")}${field(t("margin"), "grid.margin")}</div>`) +
    block("lines", `<div class="row">${field(t("lines.count"), "lines.count")}${field(t("margin"), "lines.margin")}${field(t("lines.ms"), "lines.ms")}</div>`) +
    block(
      "endurance",
      `<div class="row">${field("X", "endurance.x")}${field("Y", "endurance.y")}</div>
       <button class="btn ${spot ? "on" : ""}" data-act="spot">${t("endurance.pick")}</button>
       <div class="row">${field(t("endurance.times"), "endurance.times")}${field(t("endurance.gap"), "endurance.gap")}</div>`,
    ) +
    `<section>${noteHtml()}<small>${t("after")}</small></section>`
  );
}

function reportTab(): string {
  const plan = settings.plan;
  const found = report();
  let result = "";
  if (!plan) result = `<small>${t("report.noPlan")}</small>`;
  else if (!screen()) result = `<p class="warn">${t("screen.missing")}</p>`;
  else if (!log) result = `<small>${t("report.noLog")}</small>`;
  else if (found.grid) {
    const g = found.grid;
    const line = (label: string, s: { mean: number; max: number; rms: number } | null) => (s ? `<tr><td>${label}</td><td>${fix(s.mean)}</td><td>${fix(s.rms)}</td><td>${fix(s.max)}</td></tr>` : "");
    result = `<p class="badge ${g.pass ? "pass" : "fail"}">${t(g.pass ? "report.pass" : "report.fail")}</p>
      <small>${t("report.counts", { taps: g.taps.length, felt: g.taps.length - g.missed, missed: g.missed, extra: g.extra })}</small>
      <table><tr><th>${t("report.error")}</th><th>${t("report.mean")}</th><th>RMS</th><th>${t("report.max")}</th></tr>
        ${line(t("report.raw"), g.raw)}${line(t("report.residual"), g.residual)}</table>
      <small>${t("report.fit.hint")}</small>`;
  } else if (found.lines) {
    const l = found.lines;
    const rows = l.lines
      .map((x, i) => `<tr class="${x.pieces === 1 && x.covered >= 0.9 && x.deviation !== null && x.deviation <= settings.report.limit ? "" : "bad"}"><td>${i + 1}</td><td>${x.pieces}</td><td>${x.deviation === null ? "–" : fix(x.deviation)}</td><td>${Math.round(x.covered * 100)}%</td></tr>`)
      .join("");
    result = `<p class="badge ${l.pass ? "pass" : "fail"}">${t(l.pass ? "report.pass" : "report.fail")}</p>
      <small>${t("report.lines.counts", { lines: l.lines.length, extra: l.extra, worst: l.worst === null ? "–" : fix(l.worst) })}</small>
      <table><tr><th>#</th><th>${t("report.pieces")}</th><th>${t("report.deviation")}</th><th>${t("report.covered")}</th></tr>${rows}</table>`;
  }
  return `
  <section>
    <h2>${t("report")}</h2>
    <small>${plan ? t(`report.plan.${plan.kind}`, { n: plan.kind === "grid" ? plan.points.length : plan.lines.length }) : ""}</small>
    <small>${t("report.hint")}</small>
    <input id="log" type="file" accept=".csv,.txt,.log,text/*">
    <textarea id="pasted" rows="3" placeholder="${escape(t("report.paste"))}"></textarea>
    ${log ? `<small class="ok">${escape(t("report.read", { name: logName, format: t(`format.${log.format}`), n: log.strokes.length }))}</small>` : ""}
    ${noteHtml()}
  </section>
  <section>
    <button class="btn ${recorderShown ? "on" : ""}" data-act="recorder">${t("recorder.show")}</button>
    ${
      recorderShown
        ? `<small>${escape(t("recorder.hint"))}</small>
    <textarea id="recorder" rows="8" readonly>${escape(RECORDER)}</textarea>
    <div class="tools"><button class="btn" data-act="recorder-select">${t("recorder.select")}</button>${recorderSelected ? `<small class="ok">${t("recorder.selected")}</small>` : ""}</div>`
        : ""
    }
  </section>
  <section>
    <div class="row">${field(t("report.limit"), "report.limit", { step: 0.1 })}${field(t("report.reach"), "report.reach")}</div>
    <small>${t("report.reach.hint")}</small>
    <div class="row">${field(t("report.scaleX"), "report.scaleX", { step: 0.001 })}${field(t("report.scaleY"), "report.scaleY", { step: 0.001 })}</div>
    <small>${t("report.scale.hint")}</small>
    ${plan?.kind === "grid" ? `<label class="tick"><input type="checkbox" data-check="report.judgeFit" ${settings.report.judgeFit ? "checked" : ""}>${t("report.judgeFit")}</label>` : ""}
  </section>
  <section>${result}</section>`;
}

function render() {
  const r = robot();
  // Drawing the page again must not scroll it back to the top.
  const scrolled = { page: window.scrollY, side: document.querySelector("aside")?.scrollTop ?? 0 };
  const robots = project.robots
    .map((x) => `<option value="${escape(x.id)}" ${x.id === r?.id ? "selected" : ""}>${escape(x.name)}${x.simulated ? ` (${t("simulated")})` : ""}</option>`)
    .join("");
  const tabs = (["screen", "script", "tests", "report"] as const).map((x) => `<button class="tab ${tab === x ? "on" : ""}" data-act="tab" data-i="${x}">${t(`tab.${x}`)}</button>`).join("");
  document.body.innerHTML = `
  <main>
    <aside>
      <section>
        ${r ? `<select data-set="robot">${robots}</select>
          <small>${t("robot.state", { connected: t(r.connected ? "connected" : "offline"), homed: t(r.homed ? "homed" : "notHomed") })}</small>` : `<p class="hint">${t("robot.none")}</p>`}
        <nav class="tabs">${tabs}</nav>
      </section>
      ${tab === "screen" ? screenTab() : tab === "script" ? scriptTab() : tab === "tests" ? testsTab() : reportTab()}
    </aside>
    <div class="preview">
      <div class="phone">${picture()}</div>
      <div class="robot"><small>${t("onRobot")}</small>${onRobot()}</div>
    </div>
  </main>`;
  document.querySelector("aside")?.scrollTo(0, scrolled.side);
  window.scrollTo(0, scrolled.page);
}

// ---- What the user does ----

function setPath(path: string, value: unknown) {
  const keys = path.split(".");
  let o = settings as unknown as Record<string, unknown>;
  for (const k of keys.slice(0, -1)) o = o[k] as Record<string, unknown>;
  o[keys[keys.length - 1]] = value;
}

function newStep(kind: "wait" | "type" | "check" | "repeat" | "end"): Step {
  switch (kind) {
    case "wait":
      return { kind, ms: 1000 };
    case "type":
      return { kind, text: "" };
    case "check":
      return { kind, job: "", expect: "found", text: "", onFail: "stop", log: false };
    case "repeat":
      return { kind, times: 10 };
    case "end":
      return { kind };
  }
}

function pointStep(kind: PointKind, a: Px, b: Px | null): Step {
  if (kind === "tap" || kind === "doubleTap") return { kind, x: a[0], y: a[1] };
  if (kind === "longPress") return { kind, x: a[0], y: a[1], ms: 800 };
  const to = b ?? a;
  return kind === "swipe" ? { kind, x: a[0], y: a[1], x2: to[0], y2: to[1], ms: 400 } : { kind, x: a[0], y: a[1], x2: to[0], y2: to[1], hold: 600, ms: 800 };
}

/** A click on the picture, in the screen's pixels. */
function clicked(px: Px) {
  if (!tool) return;
  if ("kind" in tool) {
    const two = tool.kind === "swipe" || tool.kind === "drag";
    if (two && !tool.first) tool.first = px;
    else {
      settings.steps.push(pointStep(tool.kind, tool.first ?? px, two ? px : null));
      tool.first = null;
    }
  } else if ("key" in tool) {
    settings.keyboard[tool.key] = px;
    const next = KEYS[KEYS.indexOf(tool.key) + 1];
    tool = next && next !== "enter" ? { key: next } : null;
  } else if ("mark" in tool) {
    settings.marks[tool.mark].px = px;
    tool = null;
  } else {
    [settings.endurance.x, settings.endurance.y] = px;
    tool = null;
  }
  keep();
  render();
}

function act(name: string, arg: string) {
  const i = Number(arg);
  const steps = settings.steps;
  switch (name) {
    case "recorder":
      [recorderShown, recorderSelected] = [!recorderShown, false];
      return render();
    case "recorder-select":
      recorderSelected = true;
      render();
      return document.querySelector<HTMLTextAreaElement>("#recorder")?.select();
    case "tab":
      tab = arg as Tab;
      tool = null;
      note = null;
      break;
    case "teach-mark":
      return void teach({ mark: i });
    case "teach-tray":
      return void teach({ tray: arg as "col" | "row" });
    case "teach-park":
      return void teach({ park: true });
    case "corners":
      cornerPixels(settings.width, settings.height).forEach((px, k) => (settings.marks[k].px = px));
      break;
    case "pick-mark":
      tool = tool && "mark" in tool && tool.mark === i ? null : { mark: i };
      break;
    case "tool":
      tool = tool && "kind" in tool && tool.kind === arg ? null : { kind: arg as PointKind, first: null };
      break;
    case "key":
      tool = tool && "key" in tool && tool.key === arg ? null : { key: arg as KeyName };
      break;
    case "spot":
      tool = tool && "spot" in tool ? null : { spot: true };
      break;
    case "add":
      steps.push(newStep(arg as "wait"));
      break;
    case "step-up":
      if (i > 0) [steps[i - 1], steps[i]] = [steps[i], steps[i - 1]];
      break;
    case "step-down":
      if (i < steps.length - 1) [steps[i + 1], steps[i]] = [steps[i], steps[i + 1]];
      break;
    case "step-del":
      steps.splice(i, 1);
      break;
    case "clear":
      settings.steps = [];
      break;
    case "create-script": {
      const count = settings.steps.length;
      return void create(settings.steps, t("program.title.script", { device: deviceName(), n: count }), settings.name.trim() || t("name.default"), settings.loops, settings.loopWait, null);
    }
    case "create-test": {
      const kind = arg as "grid" | "lines" | "endurance";
      if (testProblem(kind)) return;
      const { steps: made, plan } = testSteps(kind);
      return void create(made, t(`program.title.${kind}`, { device: deviceName(), n: kind === "endurance" ? settings.endurance.times : made.length }), t(`test.${kind}.name`), 1, 0, plan);
    }
  }
  keep();
  render();
}

/** The screenshot: the screen's size comes from it, and a small copy is kept with the project. */
function loadShot(file: File) {
  const reader = new FileReader();
  reader.onload = () => {
    const image = new Image();
    image.onload = () => {
      const corners = cornerPixels(settings.width, settings.height);
      const atCorners = settings.marks.every((m, k) => m.px[0] === corners[k][0] && m.px[1] === corners[k][1]);
      [settings.width, settings.height] = [image.naturalWidth, image.naturalHeight];
      if (atCorners) cornerPixels(settings.width, settings.height).forEach((px, k) => (settings.marks[k].px = px));
      shotFull = String(reader.result);
      const canvas = document.createElement("canvas");
      canvas.width = 320;
      canvas.height = Math.round((320 * image.naturalHeight) / image.naturalWidth);
      canvas.getContext("2d")?.drawImage(image, 0, 0, canvas.width, canvas.height);
      settings.shot = canvas.toDataURL("image/jpeg", 0.6);
      note = { kind: "ok", text: t("shot.read", { w: settings.width, h: settings.height }) };
      keep();
      render();
    };
    image.onerror = () => {
      note = { kind: "error", text: t("shot.bad") };
      render();
    };
    image.src = String(reader.result);
  };
  reader.readAsDataURL(file);
}

function readLog(name: string, content: string) {
  log = parseLog(content, settings.report.scaleX || 1, settings.report.scaleY || 1);
  logName = name;
  logText = content;
  note = log ? null : { kind: "error", text: t("report.bad") };
  render();
}

function loadLog(file: File) {
  const reader = new FileReader();
  reader.onload = () => readLog(file.name, String(reader.result));
  reader.readAsText(file);
}
/** The log as read, to read it again when its scale changes. */
let logText = "";

function bind() {
  document.body.addEventListener("click", (event) => {
    const target = event.target as Element;
    const button = target.closest<HTMLElement>("[data-act]");
    if (button) return act(button.dataset.act!, button.dataset.i ?? "");
    const svg = target.closest<SVGSVGElement>("#picture");
    if (!svg || !tool) return;
    const matrix = svg.getScreenCTM();
    if (!matrix) return;
    const p = new DOMPoint(event.clientX, event.clientY).matrixTransform(matrix.inverse());
    const clamp = (v: number, hi: number) => Math.round(Math.min(hi, Math.max(0, v)));
    clicked([clamp(p.x, settings.width), clamp(p.y, settings.height)]);
  });
  document.body.addEventListener("change", (event) => {
    const input = event.target as HTMLInputElement;
    if (input.id === "shot" && input.files?.[0]) return loadShot(input.files[0]);
    if (input.id === "log" && input.files?.[0]) return loadLog(input.files[0]);
    if (input.id === "pasted") return input.value.trim() ? readLog(t("report.pasted"), input.value) : undefined;
    if (input.dataset.check) setPath(input.dataset.check, input.checked);
    else if (input.dataset.set) {
      if (input.dataset.num) {
        const value = Number(input.value);
        if (input.value.trim() !== "" && Number.isFinite(value)) setPath(input.dataset.set, value);
      } else setPath(input.dataset.set, input.value);
      if (input.dataset.set.startsWith("report.scale") && logText) log = parseLog(logText, settings.report.scaleX || 1, settings.report.scaleY || 1);
    } else return;
    keep();
    render();
  });
}

async function reread() {
  try {
    project = await app.project();
    // The taught points of the app are the truth: a mark taught again there moves here too.
    MARK_POINTS.forEach((name, i) => {
      const p = project.points.find((x) => x.name === name);
      if (p) settings.marks[i].at = { x: p.x, y: p.y, z: p.z };
    });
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
  bind();
  const kept = await app.load<Partial<Settings>>().catch(() => null);
  if (kept) {
    settings = { ...settings, ...kept, motion: { ...settings.motion, ...kept.motion }, report: { ...settings.report, ...kept.report } };
    if (!Array.isArray(settings.marks) || settings.marks.length !== 3) settings.marks = marksAt(settings.width, settings.height);
  }
  await reread();
}

void start();
