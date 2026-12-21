// Delta X Paint: glue and paint on a six-joint arm of the project. The Glue page lays beads
// along the strokes of a DXF or SVG drawing placed on a work frame (glue.ts); the Paint page
// covers a face of a work frame with zig-zag passes, the gun square to it (spray.ts). Each
// writes a GScript program the user reads and runs, tries it on the robot's simulated twin and
// plays the try in the app's 3D view. The By hand page links a phone: the robot's gun follows
// it while its button is held, Spray marks where to paint, and a recording of that becomes a
// program that paints it again (hand.ts).

import { AppError, bindTabs, numberField, tabList, tabPanel, usePluginStyles, connect, type ControlState, type DryRunReport, type PhoneState, type Project, type Robot } from "../../sdk";
import { GUN, gunProblem, isArm, tilt, type Gun } from "./common";
import { BEAD, beadProblem, beadStats, glueProgram, ordered, placed, type Bead } from "./glue";
import { HAND, handProblem, handProgram, handStats, MAX_SAMPLES, pack, sprayRuns, strokesOf, unpack, type Hand, type Packed, type Recording } from "./hand";
import { FACE, faceProblem, passCount, passes, runUp, sprayProgram, type Face } from "./spray";
import { glueWords, handWords, sprayWords, text, type Key, type Lang } from "./text";
import { drawBeads, drawFace, drawHand, type Colors } from "./view";

usePluginStyles("form");
const app = connect();

type Page = "glue" | "paint" | "hand";

/** How the robot follows the phone on the By hand page. */
interface Follow {
  scale: number;
  feed: number;
  turnTool: boolean;
  turn: 0 | 90 | 180 | 270;
  frame: string | null;
}

interface Kept {
  page: Page;
  robot: string | null;
  tool: string | null;
  gun: Gun;
  bead: Bead;
  face: Face;
  glueName: string;
  paintName: string;
  handName: string;
  follow: Follow;
  hand: Hand;
  /** The last painting recorded on the By hand page. */
  recording: Packed | null;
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
  handName: "Paint by hand",
  follow: { scale: 0.5, feed: 100, turnTool: true, turn: 0, frame: null },
  hand: { ...HAND },
  recording: null,
};

// The By hand page: the phone as the app last told it, the plugin's control switch, a recording
// under way.
let phone: PhoneState | null = null;
let control: ControlState | null = null;
let rec: Recording | null = null;
let recStart = 0;
let link = 0;
let liveKey = "";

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
  return numberField({
    label:t(label), value:Number(fix(value,3)), step:step === "any" ? step : Number(step),
    data:{set:path,num:"1"},
  });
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

function programSection(problem: string | null, name: "glueName" | "paintName" | "handName", source: string | null): string {
  const replace = saved !== null || (kept.made ?? []).includes(kept[name].trim());
  return section(
    "program.title",
    str("program.name", name, kept[name]),
    problem ? `<p class="warn">${escape(problem)}</p>` : "",
    `<div class="dx-actions">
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

// ---- By hand ----

const recording = (): Recording | null => rec ?? unpack(kept.recording);

function when(at: number): string {
  const d = new Date(at);
  const two = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${two(d.getMonth() + 1)}-${two(d.getDate())} ${two(d.getHours())}:${two(d.getMinutes())}`;
}

/** What the phone and the drive are doing, in one line. */
function phoneLine(): { kind: "ok" | "warn" | "error" | "hint"; text: string } {
  const p = phone;
  if (!p || p.status === "closed") return { kind: "hint", text: p?.error ?? t("phone.closed") };
  if (p.status !== "connected") return { kind: "warn", text: t(p.status === "connecting" ? "phone.connecting" : "phone.waiting") };
  const name = p.phone?.name || t("phone.aPhone");
  if (!p.seen) return { kind: "warn", text: t("phone.lost", { name }) };
  return { kind: "ok", text: t("phone.seen", { name, how: t(p.aligned ? "sheet.aligned" : p.tracking === "ar" ? "phone.ar" : "phone.sheet"), rate: Math.round(p.rate) }) };
}

function driveLine(): { kind: "ok" | "warn" | "error" | "hint"; text: string } {
  const d = phone?.drive;
  if (d?.mine && d.blocked) return { kind: "error", text: d.blocked };
  if (!d?.mine || !d.on) return { kind: "hint", text: t(d && !d.mine && d.on ? "drive.other" : "drive.isOff") };
  if (d.ended) return { kind: "warn", text: t("drive.ended") };
  if (d.atEdge) return { kind: "warn", text: t("drive.atEdge") };
  if (d.moving) return { kind: "ok", text: t(phone?.spray ? "drive.spraying" : "drive.moving") };
  return { kind: "hint", text: t("drive.ready") };
}

function recLine(): string {
  if (rec) {
    const last = rec.samples[rec.samples.length - 1];
    return t("rec.live", { samples: rec.samples.length, seconds: fix(last ? last.t / 1000 : 0), strokes: sprayRuns(rec.samples).length });
  }
  const r = unpack(kept.recording);
  if (!r) return t("rec.none");
  const s = handStats(r, kept.hand);
  return t("rec.kept", { samples: s.samples, seconds: fix(s.recorded), when: when(r.at) });
}

const line = (id: string, l: { kind: string; text: string }) => `<p id="${id}" class="${l.kind}">${escape(l.text)}</p>`;

function qr(): string {
  const links = phone?.link?.links ?? [];
  if (!links.length || phone?.status === "connected") return "";
  const at = links[Math.min(link, links.length - 1)];
  const nets: [string, string][] = links.map((l, i) => [String(i), l.door] as [string, string]);
  return `<img class="qr" alt="QR" src="data:image/svg+xml;charset=utf-8,${encodeURIComponent(at.qrSvg)}">
    <small>${t("phone.scan")}</small>
    <small class="url">${escape(at.url)}</small>
    ${links.length > 1 ? `<label class="field">${t("phone.network")}<select data-link="1">${nets.map(([v, l]) => `<option value="${v}" ${Number(v) === link ? "selected" : ""}>${escape(l)}</option>`).join("")}</select></label>` : ""}`;
}

function sheetSection(p: PhoneState, problem: string | null) {
  const frame = kept.follow.frame;
  const frames: [string, string][] = [["", t("sheet.manual")]];
  for (const name of frameNames()) frames.push([name, name]);
  if (frame && !frameOf(frame)) frames.push([frame, frame]);
  const door = p.link?.links[link]?.door ?? p.link?.links[0]?.door;
  const teach = p.teach;
  const locked = p.drive.on || p.hold || !!teach || p.aligned;
  return section(
    "sheet.title",
    select("sheet.frame", "follow.frame", frame ?? "", frames, true),
    `<small>${t("sheet.how")}</small>`,
    problem ? `<p class="warn">${problem}</p>` : "",
    `<label class="field">${t("sheet.size")}<input id="square" type="number" min="2" max="200" step="any" value="${p.squareMm}" ${locked ? "disabled" : ""}></label>`,
    door && p.status !== "connected" ? `<small class="url">${t("sheet.print")}<br>${escape(door)}/phone/sheet.svg?square=${p.squareMm}</small>` : "",
    p.tracking !== "sheet" ? "" : `<p class="hint">${teach ? teach.solving ? t("sheet.solving") : t("sheet.progress", { n: teach.count, total: teach.need }) : t(p.camera === "taught" ? "sheet.taught" : "sheet.guessed")}</p>
      <div class="tools"><button class="btn" data-act="teach" ${p.drive.on || p.hold || teach?.solving ? "disabled" : ""}>${t(teach ? "sheet.cancel" : "sheet.calibrate")}</button></div>`,
    p.error ? `<p class="error">${escape(p.error)}</p>` : "",
  );
}

function handPage(bot: Robot): string {
  const p = phone;
  const open = !!p && p.status !== "closed";
  const d = p?.drive;
  const on = !!d?.mine && d.on;
  const allowed = control?.allowed ?? false;
  const f = kept.follow;
  const h = kept.hand;
  const r = recording();
  const why = rec ? null : (gunProblem(kept.gun) ?? handProblem(r, h, bot));
  const problem = rec ? null : why ? t(`${why}.bad` as Key) : null;
  const source = problem || rec ? null : handProgram(r!, h, kept.gun, bot, handWords(lang), when(r!.at));
  const stats = handStats(r, h);
  const sheetProblem = p && !p.squareMm ? t("sheet.update")
    : f.frame && !frameOf(f.frame) ? t("sheet.missing")
    : f.frame && p?.tracking === "ar" && !p.aligned ? t("sheet.align") : null;
  const turns: [string, string][] = ["0", "90", "180", "270"].map((v) => [v, `${v}°`]);
  return [
    `<section><p class="hint">${t("hand.intro")}</p></section>`,
    section(
      "phone.title",
      line("phoneLine", phoneLine()),
      qr(),
      `<div class="tools">
        ${open ? "" : `<button class="btn primary" data-act="link" ${busy ? "disabled" : ""}>${t("phone.link")}</button>`}
        ${open && p?.status !== "connected" ? `<button class="btn" data-act="newCode">${t("phone.newCode")}</button>` : ""}
        ${open ? `<button class="btn" data-act="unlink">${t("phone.unlink")}</button>` : ""}
      </div>`,
      open ? "" : `<small>${t("phone.linkHint")}</small>`,
    ),
    p?.squareMm ? sheetSection(p, sheetProblem) : sheetProblem ? `<p class="warn">${sheetProblem}</p>` : "",
    section(
      "drive.title",
      allowed ? "" : `<p class="warn">${t("drive.noControl")}</p><div class="tools"><button class="btn" data-act="recheck">${t("drive.recheck")}</button></div>`,
      row(num("drive.scale", "follow.scale", f.scale, "0.05"), num("drive.speed", "follow.feed", f.feed, "10")),
      !f.frame && (p?.tracking === "sheet" || p?.aligned) ? select("drive.sheetTurn", "follow.turn", String(f.turn), turns) : "",
      check("drive.turnTool", "follow.turnTool", f.turnTool),
      `<div class="tools"><button class="btn ${on ? "" : "primary"}" data-act="${on ? "driveOff" : "driveOn"}" ${!on && (!allowed || p?.status !== "connected" || !p.seen || p.hold || p.teach || sheetProblem) ? "disabled" : ""}>${t(on ? "drive.off" : "drive.on")}</button></div>`,
      line("driveLine", driveLine()),
      `<small>${t("drive.hint")}</small>`,
    ),
    section(
      "rec.title",
      `<div class="tools">
        <button class="btn ${rec ? "on" : ""}" data-act="${rec ? "recStop" : "recStart"}" ${!rec && !on ? "disabled" : ""}>${rec ? `<span class="dot"></span> ${t("rec.stop")}` : t("rec.start")}</button>
        ${!rec && kept.recording ? `<button class="btn" data-act="recClear">${t("rec.clear")}</button>` : ""}
      </div>`,
      `<p id="recLine" class="hint">${escape(recLine())}</p>`,
      r && !rec ? `<small>${t("rec.where", { tool: r.tool ?? t("rec.flange"), frame: r.frame ?? t("rec.robotFrame") })}</small>` : "",
      `<small>${t("rec.hint")}</small>`,
    ),
    section(
      "hand.title",
      row(num("hand.smooth", "hand.smooth", h.smooth, "1"), num("hand.tolerance", "hand.tolerance", h.tolerance, "0.5")),
      row(num("hand.pace", "hand.pace", h.pace, "10"), num("hand.minLength", "hand.minLength", h.minLength, "1")),
      row(num("hand.lift", "hand.lift", h.lift, "5"), num("hand.travel", "hand.travel", h.travel, "10")),
      stats.strokes ? `<small>${t("hand.stats", { strokes: stats.strokes, points: stats.points, length: fix(stats.length, 0), time: duration(stats.seconds) })}</small>` : "",
    ),
    gunSection(),
    programSection(problem, "handName", source),
  ].join("");
}

/** The parts of the By hand page that change with every pose, without drawing it all again. */
function live() {
  const key = JSON.stringify([
    phone?.status, phone?.link?.code, phone?.tracking, phone?.aligned, phone?.camera, phone?.teach,
    phone?.error, phone?.squareMm, !phone?.drive.on && [phone?.hold, phone?.seen],
    phone?.drive.mine && phone?.drive.on, control?.allowed, !!rec,
  ]);
  if (key !== liveKey) {
    liveKey = key;
    return render();
  }
  const put = (id: string, l: { kind: string; text: string }) => {
    const el = document.getElementById(id);
    if (el && (el.textContent !== l.text || el.className !== l.kind)) {
      el.textContent = l.text;
      el.className = l.kind;
    }
  };
  put("phoneLine", phoneLine());
  put("driveLine", driveLine());
  put("recLine", { kind: "hint", text: recLine() });
  if (rec) draw();
}

function onPhone(state: PhoneState) {
  phone = state;
  const d = state.drive;
  if (rec && (!d.mine || !d.on || d.device !== rec.robot || d.frame !== rec.frame)) stopRecording();
  // A release clears the target. Keep the break so two separate presses of Spray
  // cannot become one painted line across the gap.
  if (rec && !d.sample) {
    const last = rec.samples.at(-1);
    if (last?.spray) rec.samples.push({ ...last, t: Math.max(last.t + 1, Math.round(performance.now() - recStart)), spray: false });
  }
  if (rec && d.sample) {
    const now = performance.now();
    if (!rec.samples.length) recStart = now;
    const s = rec.samples[rec.samples.length - 1];
    const tm = Math.round(now - recStart);
    if (!s || tm > s.t) {
      rec.samples.push({ t: tm, p: [d.sample.x, d.sample.y, d.sample.z], turn: d.sample.turn ?? null, spray: state.spray && d.moving });
      if (rec.samples.length >= MAX_SAMPLES) {
        stopRecording();
        note = { kind: "warn", text: t("rec.full") };
        return render();
      }
    }
  }
  if (kept.page === "hand") live();
}

function stopRecording() {
  if (!rec) return;
  // The time of the first sample is the start: a pause before it is not kept.
  kept.recording = rec.samples.length ? pack(rec) : kept.recording;
  rec = null;
  saved = null;
  tried = null;
  keep();
}

async function phoneCall(what: () => Promise<PhoneState>) {
  try {
    onPhone(await what());
    note = null;
  } catch (e) {
    const code = e instanceof AppError ? e.code : "";
    note = { kind: "error", text: code === "controlDisabled" ? t("drive.noControl") : code === "conflict" ? t("drive.other") : message(e) };
  }
  render();
}

function driveRequest(on: boolean) {
  const bot = robot()!;
  const f = kept.follow;
  const turn = f.frame || (phone?.tracking === "ar" && !phone.aligned) ? 0 : f.turn;
  return { device: bot.id, on, scale: f.scale, frame: f.frame, turn, feed: f.feed, turnTool: f.turnTool, spray: true };
}

async function readControl() {
  try {
    control = await app.controlState();
  } catch {
    control = null;
  }
}

let controlTimer = 0;
async function enterHand() {
  await readControl();
  try {
    phone = await app.phone.state();
  } catch (e) {
    note = { kind: "error", text: message(e) };
  }
  window.clearInterval(controlTimer);
  controlTimer = window.setInterval(() => {
    if (kept.page !== "hand") return window.clearInterval(controlTimer);
    const was = control?.allowed;
    void readControl().then(() => {
      if (control?.allowed !== was) live();
    });
  }, 2000);
  render();
}

function render() {
  const tabFocused = document.activeElement?.matches(".dx-tabs [role=tab]");
  const bot = robot();
  const side = document.querySelector("aside")?.scrollTop ?? 0;
  const robots = project.robots
    .map((x) => `<option value="${escape(x.id)}" ${x.id === bot?.id ? "selected" : ""}>${escape(x.name)}${x.modelName ? ` · ${escape(x.modelName)}` : ""}${x.simulated ? ` (${t("simulated")})` : ""}</option>`)
    .join("");
  const keys: Page[] = ["glue","paint","hand"];
  const pages = tabList("Delta X Paint", keys.map(key => ({
    key, label:t(`page.${key}` as Key),
  })),kept.page);
  const body = !bot ? "" : !isArm(bot) ? `<section><p class="warn">${t("robot.notArm")}</p></section>` : kept.page === "glue" ? gluePage(bot) : kept.page === "paint" ? paintPage(bot) : handPage(bot);
  document.body.innerHTML = `
  <main class="dx-workspace">
    <aside>
      ${pages}
      <section>
        ${bot ? `<label class="field">${t("robot.label")}<select data-set="robot">${robots}</select></label>
          <small class="dx-status" role="status">${t(bot.connected ? "connected" : "offline")} · ${t(bot.homed ? "homed" : "notHomed")}${bot.modelName ? ` · ${escape(bot.modelName)}` : ""}</small>` : `<p class="hint">${t("robot.none")}</p>`}
      </section>
      ${keys.map(key=>tabPanel(key,key===kept.page?body:"",key!==kept.page)).join("")}
      ${note ? `<p class="${note.kind}">${escape(note.text)}</p>` : ""}
    </aside>
    <div class="preview"><canvas id="view"></canvas></div>
  </main>`;
  if (tabFocused) document.querySelector<HTMLButtonElement>('.dx-tabs [aria-selected=true]')?.focus({preventScroll:true});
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
  if (kept.page === "hand") {
    const r = recording();
    const path = (r?.samples ?? []).map((q) => [q.p[0], q.p[1]] as [number, number]);
    const strokes = r && !rec ? strokesOf(r, kept.hand).map((s) => s.poses.map((q) => [q.p[0], q.p[1]] as [number, number])) : [];
    drawHand(g, box.width, box.height, path, strokes, colors(), t("view.hand"));
  } else if (kept.page === "glue") drawBeads(g, box.width, box.height, ordered(placed(kept.bead)), colors(), t("view.empty"));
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
  if (kept.page === "hand") {
    const r = recording()!;
    return handProgram(r, kept.hand, kept.gun, bot, handWords(lang), when(r.at), trial);
  }
  return kept.page === "glue" ? glueProgram(kept.bead, kept.gun, kept.tool, bot, glueWords(lang), trial) : sprayProgram(kept.face, kept.gun, kept.tool, bot, sprayWords(lang), trial);
}

function programName(): string {
  const names = { glue: [kept.glueName, "Glue"], paint: [kept.paintName, "Paint"], hand: [kept.handName, "Paint by hand"] };
  const [name, fallback] = names[kept.page];
  return name.trim() || fallback;
}

async function create() {
  const bot = robot();
  if (!bot) return;
  busy = true;
  render();
  try {
    const name = programName();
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
      name: programName(),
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
      if (kept.page === "hand" && arg !== "hand") {
        stopRecording();
        if (phone?.drive.mine && phone.drive.on) void phoneCall(() => app.phone.stopDrive());
      }
      kept.page = arg as Page;
      saved = null;
      tried = null;
      note = null;
      keep();
      if (kept.page === "hand") void enterHand();
      return render();
    case "link":
      return void phoneCall(() => app.phone.open({ openDoor: true }));
    case "newCode":
      return void phoneCall(() => app.phone.open({ newCode: true }));
    case "unlink":
      stopRecording();
      return void phoneCall(() => app.phone.close());
    case "recheck":
      return void readControl().then(render);
    case "teach":
      return void phoneCall(() => app.phone.sheet({ teach: !phone?.teach }));
    case "driveOn":
      return void phoneCall(() => app.phone.drive(driveRequest(true)));
    case "driveOff":
      stopRecording();
      return void phoneCall(() => app.phone.stopDrive());
    case "recStart":
      rec = { robot: robot()!.id, tool: robot()!.toolName ?? null, frame: phone!.drive.frame, at: Date.now(), samples: [] };
      note = null;
      return render();
    case "recStop":
      stopRecording();
      return render();
    case "recClear":
      kept.recording = null;
      saved = null;
      tried = null;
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
  bindTabs(key => act("page",key));
  document.body.addEventListener("click", (event) => {
    const button = (event.target as HTMLElement).closest<HTMLElement>("[data-act]");
    if (button && !(button as HTMLButtonElement).disabled) act(button.dataset.act!, button.dataset.i ?? "");
  });
  document.body.addEventListener("change", (event) => {
    const input = event.target as HTMLInputElement;
    if (input.dataset.link) {
      link = Number(input.value) || 0;
      return render();
    }
    if (input.id === "square") {
      if (!input.value || !input.checkValidity()) return render();
      return void phoneCall(() => app.phone.sheet({ squareMm: Number(input.value) }));
    }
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
      if (path === "robot") {
        kept.tool = null;
        kept.follow.frame = null;
      }
      if (path === "follow.turn") kept.follow.turn = Number(input.value) as Follow["turn"];
    } else return;
    // Changing robot or axes always requires a fresh decision to follow.
    const field = input.dataset.set ?? input.dataset.check ?? "";
    if ((field === "robot" || field.startsWith("follow.")) && phone?.drive.mine && phone.drive.on) {
      stopRecording();
      void phoneCall(() => app.phone.stopDrive());
    }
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
    follow: { ...kept.follow, ...stored.follow },
    hand: { ...HAND, ...stored.hand },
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
  app.phone.onChange(onPhone);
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
  if (kept.page === "hand") void enterHand();
}

void start();
