// Delta X Pallet: palletizing and machine tending on a robot of the project. The page keeps a
// pallet design (pattern.ts), where it stands (cell.ts), how boxes come and what happens when
// it is full, draws it from above and in 3D, writes the program (program.ts, tending.ts),
// tries it on the robot's simulated twin and shows it in the app's 3D view. The user reads the
// program and runs it; the count of boxes lives in a project variable the page can reset.

import { AppError, connect, type DryRunReport, type Project, type Robot, type WorkFrame } from "../../sdk";
import { familyOf, level, outsideReach, PLACEMENT, TOOL_LINES, toRobot, type Signal, type SignalKind } from "./cell";
import { DESIGN, firstLayer, freeSpot, PALLETS, problems, snap, stats, type Corner, type NextLayer, type PatternKind, type Place } from "./pattern";
import { countVar, MOVES, palletProgram, varPrefix, writeProblem, type Job, type WriteProblem } from "./program";
import { TENDING, tendingProblem, tendingProgram, type Output, type Tending } from "./tending";
import { programWords, tendingWords, text, type Key, type Lang } from "./text";
import { palletScene, tendingScene } from "./scene";
import { boxAt, drawStack, drawTop, fromScreen, topMap, type Colors } from "./view";

const app = connect();

type Page = "pallet" | "tending";
type Tab = "pallet" | "cell" | "pick" | "moves" | "full" | "program";
const TABS: Tab[] = ["pallet", "cell", "pick", "moves", "full", "program"];

interface Kept {
  page: Page;
  robot: string | null;
  job: Job;
  tending: Tending;
  programName: string;
  tendingName: string;
  /** Names of the programs this page has saved: saving one again replaces it. */
  made?: string[];
}

const NONE: Signal = { kind: "none", index: 0, name: "" };

const JOB: Job = {
  name: "",
  key: "A",
  design: structuredClone(DESIGN),
  placement: { ...PLACEMENT },
  toolName: null,
  tool: { ...TOOL_LINES.arm },
  turnAxis: "none",
  source: { kind: "fixed", point: "PalletPick", ready: { ...NONE }, job: "", list: "" },
  moves: { ...MOVES },
  full: { signal: { ...NONE }, newPallet: { ...NONE }, then: "wait" },
};

let kept: Kept = { page: "pallet", robot: null, job: structuredClone(JOB), tending: structuredClone(TENDING), programName: "Pallet", tendingName: "Machine tending" };

let project: Project = { name: "", robots: [], points: [] };
let lang: Lang = "en";
let tab: Tab = "pallet";
let note: { kind: "ok" | "error" | "warn"; text: string } | null = null;
let saved: { id: string; name: string } | null = null;
let tried: { kind: "ok" | "error" | "warn"; text: string } | null = null;
let busy = false;
let editing = false;
let selected = -1;
let mode: "top" | "3d" = "3d";
let view = { yaw: -30, pitch: 35 };
let shown = 0;
let count: number | null = null;
let tendState: { slot: number; inMachine: number } | null = null;

const t = (key: Key, vars?: Record<string, string | number>) => text(lang, key, vars);
const escape = (s: string) => s.replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]!);
const fix = (v: number, digits = 2) => String(Math.round(v * 10 ** digits) / 10 ** digits);
const job = () => kept.job;
const d = () => kept.job.design;

function robot(): Robot | null {
  return project.robots.find((x) => x.id === kept.robot) ?? project.robots[0] ?? null;
}
const frames = (): WorkFrame[] => robot()?.frames ?? [];
const arm = () => familyOf(robot()) === "arm";

let saveTimer = 0;
function made(name: string) {
  kept.made = [...new Set([...(kept.made ?? []), name])];
  keep();
}

/** Whether saving under this name replaces a program this page made. */
function replaces(name: string): boolean {
  return saved !== null || (kept.made ?? []).includes(name.trim());
}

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

function select<T extends string>(label: Key | null, path: string, value: T, options: [T, string][], extra = "") {
  const opts = options.map(([v, l]) => `<option value="${escape(v)}" ${v === value ? "selected" : ""}>${escape(l)}</option>`).join("");
  const box = `<select data-set="${path}" ${extra}>${opts}</select>`;
  return label ? `<label class="field">${t(label)}${box}</label>` : box;
}

function check(label: Key, path: string, value: boolean) {
  return `<label class="tick"><input type="checkbox" data-check="${path}" ${value ? "checked" : ""}>${t(label)}</label>`;
}

const row = (...cells: string[]) => `<div class="row">${cells.join("")}</div>`;

/** An input signal: its kind, then its number or name. */
function signalField(label: Key, path: string, s: Signal, kinds: SignalKind[], none = t("signal.none")) {
  const names: Record<SignalKind, string> = { none, robot: t("signal.robot"), plc: t("signal.plc"), variable: t("signal.variable") };
  const kind = select(label, `${path}.kind`, s.kind, kinds.map((k) => [k, names[k]] as [SignalKind, string]));
  const more = s.kind === "robot" || s.kind === "plc" ? num("signal.index", `${path}.index`, s.index, "1") : s.kind === "variable" ? str("signal.name", `${path}.name`, s.name) : "";
  return more ? row(kind, `<div style="max-width:110px">${more}</div>`) : kind;
}

/** An output: none, the robot's D<n>, a PLC bit. */
function outputField(label: Key, path: string, o: Output, required = false) {
  const kinds: [Output["kind"], string][] = [
    ...(required ? [] : [["none", t("out.none")] as [Output["kind"], string]]),
    ["robot", t("out.robot")],
    ["plc", t("signal.plcOut")],
  ];
  const kind = select(label, `${path}.kind`, o.kind, kinds);
  return o.kind === "none" ? kind : row(kind, `<div style="max-width:110px">${num("signal.index", `${path}.index`, o.index, "1")}</div>`);
}

/** A taught point to choose, with Teach here. */
function pointField(label: Key, path: string, value: string) {
  const names = project.points.map((p) => p.name);
  if (!names.includes(value)) names.unshift(value);
  const opts = names.map((n) => [n, n] as [string, string]);
  const p = project.points.find((x) => x.name === value);
  return `${row(select(label, path, value, opts), `<div style="align-self:end"><button class="btn" data-act="teach" data-i="${path}">${t("pick.teach")}</button></div>`)}
    <small>${p ? `X ${fix(p.x, 1)} · Y ${fix(p.y, 1)} · Z ${fix(p.z, 1)}` : t("pick.pointHint", { name: value })}</small>`;
}

// ---- What the design gives ----

function placeMap() {
  return toRobot(job().placement, frames());
}

/** The places in robot mm and how many are out of reach. */
function reach(): { outside: number; known: boolean } {
  const bot = robot();
  const map = placeMap();
  if (!bot || !map) return { outside: 0, known: false };
  if (!bot.workspace) return { outside: 0, known: false };
  const w = palletProgram(job(), bot, programWords(lang), true);
  return { outside: outsideReach(bot, w.places.map((p) => map(p))), known: true };
}

/** The robot's base on the pallet's own plane (pallet mm), for the pictures. */
function robotOnPallet(): [number, number] | null {
  const map = placeMap();
  if (!map) return null;
  const o = map([0, 0, 0]);
  const ax = map([1, 0, 0]).map((v, i) => v - o[i]);
  const ay = map([0, 1, 0]).map((v, i) => v - o[i]);
  const r = [-o[0], -o[1]];
  const along = (a: number[]) => (r[0] * a[0] + r[1] * a[1]) / (a[0] * a[0] + a[1] * a[1] || 1);
  return [along(ax), along(ay)];
}

function whyText(p: WriteProblem | string): string {
  return t(`why.${p === "tool" ? "toolLines" : p}` as Key);
}

// ---- Tabs ----

function palletTab(): string {
  const dd = d();
  const preset = Object.entries(PALLETS).find(([, s]) => s.length === dd.pallet.length && s.width === dd.pallet.width)?.[0] ?? "custom";
  const presets = select(
    "pallet.preset",
    "",
    preset,
    [...Object.keys(PALLETS).map((k) => [k, t(`preset.${k}` as Key)] as [string, string]), ["custom", t("preset.custom")]],
    'data-act-change="preset"',
  );
  const kinds: [PatternKind, string][] = (["column", "interlock", "pinwheel"] as PatternKind[]).map((k) => [k, t(`kind.${k}` as Key)]);
  const nexts: [NextLayer, string][] = (["same", "turn180", "mirrorX", "mirrorY"] as NextLayer[]).map((k) => [k, t(`next.${k}` as Key)]);
  const corners: [Corner, string][] = (["x0y0", "x1y0", "x0y1", "x1y1"] as Corner[]).map((k) => [k, t(`corner.${k}` as Key)]);
  const s = stats(dd);
  const probs = problems(dd);
  const edit = editing
    ? `<p class="hint">${t("edit.hint")}</p>
       <div class="tools">
         <button class="btn" data-act="edit-turn" ${selected < 0 ? "disabled" : ""}>${t("edit.turn")}</button>
         <button class="btn" data-act="edit-remove" ${selected < 0 ? "disabled" : ""}>${t("edit.remove")}</button>
         <button class="btn" data-act="edit-add">${t("edit.add")}</button>
         <button class="btn" data-act="edit-back">${t("edit.back")}</button>
       </div>`
    : `<div class="tools"><button class="btn" data-act="edit-start">${t("edit.start")}</button></div>`;
  return `
    <section>
      <h2>${t("pallet.size")}</h2>
      ${presets}
      ${row(num("pallet.length", "job.design.pallet.length", dd.pallet.length), num("pallet.width", "job.design.pallet.width", dd.pallet.width), num("pallet.overhang", "job.design.pallet.overhang", dd.pallet.overhang))}
    </section>
    <section>
      <h2>${t("box.title")}</h2>
      ${row(num("box.length", "job.design.box.length", dd.box.length), num("box.width", "job.design.box.width", dd.box.width))}
      ${row(num("box.height", "job.design.box.height", dd.box.height), num("box.mass", "job.design.box.mass", dd.box.mass, "0.1"))}
    </section>
    <section>
      <h2>${t("layout.title")}</h2>
      ${dd.custom ? "" : select("layout.kind", "job.design.kind", dd.kind, kinds)}
      ${select("layout.next", "job.design.next", dd.next, nexts)}
      ${row(num("layout.gap", "job.design.gap", dd.gap), num("layout.layers", "job.design.layers", dd.layers, "1"))}
      ${row(`<label class="field">${t("layout.maxHeight")}<input type="number" id="max-height" value="${fix(dd.layers * dd.box.height)}"></label>`, `<div style="align-self:end"><button class="btn" data-act="fill">${t("layout.fill")}</button></div>`)}
      ${select("layout.start", "job.design.start", dd.start, corners)}
      ${edit}
      <p class="stats">${t("stats.line", { ...s })}</p>
      ${probs.map((p) => `<p class="error">${t(`problem.${p.key}` as Key)}</p>`).join("")}
    </section>`;
}

function cellTab(): string {
  const bot = robot();
  const j = job();
  const isArm = arm();
  let place = "";
  if (isArm) {
    const opts: [string, string][] = [["", t("cell.byNumbers")], ...frames().map((f) => [f.name, f.name] as [string, string])];
    place += select("cell.frame", "job.placement.frame", j.placement.frame ?? "", opts, 'data-null="1"');
    place += `<small>${frames().length ? t("cell.frameHint") : t("cell.noFrames")}</small>`;
  }
  if (!j.placement.frame || !isArm) {
    place += `${row(num("cell.x", "job.placement.x", j.placement.x), num("cell.y", "job.placement.y", j.placement.y))}
      ${row(num("cell.z", "job.placement.z", j.placement.z), num("cell.turn", "job.placement.turn", j.placement.turn))}
      <small>${t("cell.numbersHint")}</small>`;
  }
  const map = placeMap();
  if (j.placement.frame && isArm && !map) place += `<p class="error">${t("cell.frameBad")}</p>`;
  if (map && !level(map)) place += `<p class="warn">${t("cell.notLevel")}</p>`;
  const r = reach();
  const reachLine = !bot ? "" : !r.known ? `<p class="hint">${t("cell.reachUnknown")}</p>` : r.outside ? `<p class="error">${t("cell.reachBad", { n: r.outside })}</p>` : `<p class="ok">${t(arm() ? "cell.reachArm" : "cell.reachOk")}</p>`;
  const tools = isArm
    ? select("cell.namedTool", "job.toolName", j.toolName ?? "", [["", t("cell.toolInUse")], ...(bot?.tools ?? []).map((x) => [x.name, `${x.name} (${fix(x.length, 1)} mm)`] as [string, string])], 'data-null="1"')
    : select("cell.turnAxis", "job.turnAxis", j.turnAxis, [
        ["none", t("turn.none")],
        ["W", t("turn.W")],
      ]);
  return `
    <section><h2>${t("cell.place")}</h2>${place}${reachLine}</section>
    <section>
      <h2>${t("cell.tool")}</h2>
      ${tools}
      ${row(str("cell.select", "job.tool.select", j.tool.select), str("cell.on", "job.tool.on", j.tool.on), str("cell.off", "job.tool.off", j.tool.off))}
      <small>${t("cell.toolHint")}</small>
    </section>`;
}

function pickTab(): string {
  const src = job().source;
  const kinds: SignalKind[] = ["none", ...(familyOf(robot()) === "x2" || familyOf(robot()) === "other" ? [] : (["robot"] as SignalKind[])), "plc", "variable"];
  const body =
    src.kind === "fixed"
      ? signalField("pick.ready", "job.source.ready", src.ready, kinds)
      : `${row(str("pick.job", "job.source.job", src.job), str("pick.list", "job.source.list", src.list))}<small>${t("pick.visionHint")}</small>`;
  return `<section>
    ${select("pick.source", "job.source.kind", src.kind, [
      ["fixed", t("source.fixed")],
      ["vision", t("source.vision")],
    ])}
    ${pointField("pick.point", "job.source.point", src.point)}
    ${body}
  </section>`;
}

function movesTab(): string {
  const m = job().moves;
  const turns = arm() || job().turnAxis !== "none";
  return `<section>
    <h2>${t("moves.title")}</h2>
    ${row(num("moves.approach", "job.moves.approach", m.approach), num("moves.clear", "job.moves.clear", m.clear))}
    <small>${t("moves.clearHint")}</small>
    ${row(num("moves.travelZ", "job.moves.travelZ", m.travelZ), `<div style="align-self:end"><button class="btn" data-act="clear-auto">${t("moves.clearAuto")}</button></div>`)}
    ${row(num("moves.speed", "job.moves.speed", m.speed), num("moves.slow", "job.moves.slow", m.slow))}
    ${turns ? row(num("moves.pickTurn", "job.moves.pickTurn", m.pickTurn), num("moves.placeTurn", "job.moves.placeTurn", m.placeTurn)) : ""}
    ${row(num("moves.grip", "job.moves.gripMs", m.gripMs, "10"), num("moves.release", "job.moves.releaseMs", m.releaseMs, "10"))}
  </section>`;
}

function fullTab(): string {
  const f = job().full;
  const total = stats(d()).boxes;
  const v = countVar(job());
  return `<section>
    <h2>${t("full.title")}</h2>
    ${signalField("full.signal", "job.full.signal", f.signal, ["none", "plc", "variable"], t("signal.noneOut", { v: `${varPrefix(job())}Full` }))}
    ${signalField("full.new", "job.full.newPallet", f.newPallet, ["none", "robot", "plc", "variable"], t("new.operator"))}
    ${select("full.then", "job.full.then", f.then, [
      ["wait", t("then.wait")],
      ["stop", t("then.stop")],
    ])}
  </section>
  <section>
    <h2>${t("full.progress")}</h2>
    <p><b>${count === null ? t("full.noCount") : t("full.count", { done: count, total })}</b></p>
    <div class="tools"><button class="btn" data-act="count-new" ${count === null ? "disabled" : ""}>${t("full.newPallet")}</button></div>
    ${row(`<label class="field">${t("full.setTo")}<input type="number" id="count-to" min="0" max="${total}" step="1" value="${count ?? 0}"></label>`, `<div style="align-self:end"><button class="btn" data-act="count-set">${t("full.set")}</button></div>`)}
    <small>${t("full.countHint", { v })}</small>
  </section>`;
}

/** The tab where each problem is put right; the others are on the Run tab or beside the tabs. */
const FIX_ON: Partial<Record<WriteProblem, Tab>> = { frame: "cell", toolLines: "cell", turn: "cell", point: "pick", vision: "pick", robotId: "pick", pattern: "pallet" };

/** Why there is no program yet, and the tab to put it right on. */
function programProblem(): { text: string; tab: Tab } | null {
  const bot = robot();
  const why = writeProblem(job(), bot, frames(), project.points);
  if (why) return { text: whyText(why), tab: FIX_ON[why] ?? "program" };
  if (problems(d()).length) return { text: t(`problem.${problems(d())[0].key}` as Key), tab: "pallet" };
  if (reach().outside) return { text: t("why.reach"), tab: "cell" };
  return null;
}

/** On to the next tab, so a first pallet is a walk from left to right. */
function nextTab(): string {
  const next = TABS[TABS.indexOf(tab) + 1];
  return next ? `<div class="tools next"><button class="btn" data-act="tab" data-i="${next}">${t("tab.next", { name: t(`tab.${next}` as Key) })} →</button></div>` : "";
}

function programTab(): string {
  const bot = robot();
  const why = programProblem();
  const source = !why && bot ? palletProgram(job(), bot, programWords(lang)).source : "";
  return `<section>
    ${row(str("program.name", "programName", kept.programName), `<div style="max-width:120px">${str("program.key", "job.key", job().key)}</div>`)}
    <small>#${escape(varPrefix(job()))}Done, #${escape(varPrefix(job()))}Full</small>
    <div class="tools">
      <button class="btn primary" data-act="create" ${why || busy ? "disabled" : ""}>${t(replaces(kept.programName || "Pallet") ? "program.update" : "program.create")}</button>
      <button class="btn" data-act="try" ${why || busy ? "disabled" : ""}>${t("program.try")}</button>
      ${saved ? `<button class="btn" data-act="open">${t("program.open")}</button>` : ""}
    </div>
    <small>${t("program.tryHint")}</small>
    ${why ? `<p class="error">${escape(why.text)}</p>` : ""}
    ${why && why.tab !== "program" ? `<div class="tools"><button class="btn" data-act="tab" data-i="${why.tab}">${t("tab.go", { name: t(`tab.${why.tab}` as Key) })}</button></div>` : ""}
    ${tried ? `<p class="${tried.kind}" role="status">${escape(tried.text)}</p>` : ""}
    ${source ? `<label class="field">${t("program.text")}<textarea rows="16" readonly>${escape(source)}</textarea></label>` : ""}
  </section>`;
}

function tendingPage(): string {
  const x = kept.tending;
  const bot = robot();
  const why = tendingProblem(x, bot, project.points);
  const source = !why && bot ? tendingProgram(x, bot, tendingWords(lang)) : "";
  const tray = (path: string, tr: Tending["tray"]) => `
    ${pointField("pick.point", `${path}.point`, tr.point)}
    ${row(num("tend.columns", `${path}.columns`, tr.columns, "1"), num("tend.rows", `${path}.rows`, tr.rows, "1"), num("tend.pitchX", `${path}.pitchX`, tr.pitchX), num("tend.pitchY", `${path}.pitchY`, tr.pitchY))}`;
  const inKinds: SignalKind[] = ["none", "robot", "plc", "variable"];
  const total = x.tray.columns * x.tray.rows;
  return `
    <section><p class="hint">${t("tend.intro")}</p></section>
    <section><h2>${t("tend.tray")}</h2>${tray("tending.tray", x.tray)}<small>${t("tend.trayHint")}</small>
      ${check("tend.back", "tending.backToSlot", x.backToSlot)}
    </section>
    ${x.backToSlot ? "" : `<section><h2>${t("tend.out")}</h2>${tray("tending.out", x.out)}</section>`}
    <section><h2>${t("tend.load")}</h2>
      ${pointField("tend.load", "tending.load", x.load)}
      <small>${t("tend.loadHint")}</small>
      <label class="field">${t("tend.approach")}</label>
      ${row(...[0, 1, 2].map((i) => `<input type="number" data-set="tending.approach.${i}" data-num="1" value="${fix(x.approach[i])}">`))}
      <label class="field">${t("tend.turn")}</label>
      ${row(...[0, 1, 2].map((i) => `<input type="number" data-set="tending.loadTurn.${i}" data-num="1" value="${fix(x.loadTurn[i])}">`))}
    </section>
    <section><h2>${t("tend.signals")}</h2>
      ${signalField("tend.ready", "tending.ready", x.ready, inKinds)}
      ${outputField("tend.doorOpen", "tending.doorOpen", x.doorOpen)}
      ${x.doorOpen.kind !== "none" ? signalField("tend.doorIsOpen", "tending.doorIsOpen", x.doorIsOpen, inKinds) : ""}
      ${outputField("tend.doorClose", "tending.doorClose", x.doorClose)}
      ${outputField("tend.chuckClose", "tending.chuckClose", x.chuckClose, true)}
      ${signalField("tend.chuckIsClosed", "tending.chuckIsClosed", x.chuckIsClosed, inKinds)}
      ${outputField("tend.chuckOpen", "tending.chuckOpen", x.chuckOpen, true)}
      ${outputField("tend.start", "tending.start", x.start, true)}
      ${row(num("tend.startMs", "tending.startMs", x.startMs, "10"), num("tend.chuckMs", "tending.chuckMs", x.chuckMs, "10"))}
    </section>
    <section><h2>${t("moves.title")}</h2>
      ${row(num("moves.travelZ", "tending.travelZ", x.travelZ), num("moves.speed", "tending.speed", x.speed), num("moves.slow", "tending.slow", x.slow))}
      ${row(num("moves.grip", "tending.gripMs", x.gripMs, "10"), num("moves.release", "tending.releaseMs", x.releaseMs, "10"))}
      ${row(str("cell.on", "tending.tool.on", x.tool.on), str("cell.off", "tending.tool.off", x.tool.off))}
    </section>
    <section>
      ${row(str("program.name", "tendingName", kept.tendingName), `<div style="max-width:120px">${str("program.key", "tending.key", x.key)}</div>`)}
      <div class="tools">
        <button class="btn primary" data-act="tend-create" ${why || busy ? "disabled" : ""}>${t(replaces(kept.tendingName || "Machine tending") ? "program.update" : "program.create")}</button>
        <button class="btn" data-act="tend-try" ${why || busy ? "disabled" : ""}>${t("program.try")}</button>
        ${saved ? `<button class="btn" data-act="open">${t("program.open")}</button>` : ""}
      </div>
      ${why ? `<p class="error">${escape(whyText(why))}</p>` : ""}
      ${tried ? `<p class="${tried.kind}">${escape(tried.text)}</p>` : ""}
      <p><b>${tendState ? t("tend.state", { slot: tendState.slot, total, in: t(tendState.inMachine ? "yes" : "no") }) : t("full.noCount")}</b></p>
      <div class="tools"><button class="btn" data-act="tend-reset">${t("tend.reset")}</button></div>
      <small>${t("tend.stateHint", { slot: `Tend${x.key}_Slot`, in: `Tend${x.key}_InMachine` })}</small>
      ${source ? `<label class="field">${t("program.text")}<textarea rows="14" readonly>${escape(source)}</textarea></label>` : ""}
    </section>`;
}

function render() {
  const bot = robot();
  const side = document.querySelector("aside")?.scrollTop ?? 0;
  const robots = project.robots
    .map((x) => `<option value="${escape(x.id)}" ${x.id === bot?.id ? "selected" : ""}>${escape(x.name)}${x.modelName ? ` · ${escape(x.modelName)}` : ""}${x.simulated ? ` (${t("simulated")})` : ""}</option>`)
    .join("");
  const pages = (["pallet", "tending"] as Page[]).map((p) => `<button class="tab ${kept.page === p ? "on" : ""}" data-act="page" data-i="${p}">${t(`page.${p}` as Key)}</button>`).join("");
  const why = kept.page === "pallet" ? programProblem() : null;
  const tabs = TABS.map((x) => `<button class="tab ${tab === x ? "on" : ""}" data-act="tab" data-i="${x}">${t(`tab.${x}` as Key)}${why && (x === "program" || x === why.tab) ? ` <span class="dot"></span>` : ""}</button>`).join("");
  const body = kept.page === "tending" ? tendingPage() : { pallet: palletTab, cell: cellTab, pick: pickTab, moves: movesTab, full: fullTab, program: programTab }[tab]() + nextTab();
  const layers = d().layers;
  const picture =
    kept.page === "tending"
      ? `<canvas id="view"></canvas>`
      : `<div class="viewbar">
          <div class="seg"><button class="btn ${mode === "3d" ? "on" : ""}" data-act="mode" data-i="3d">${t("view.3d")}</button><button class="btn ${mode === "top" ? "on" : ""}" data-act="mode" data-i="top">${t("view.top")}</button></div>
          <label class="field slim"><span>${t("view.layer")} <b id="layer-n">${shown || layers}</b> / ${layers}</span><input type="range" id="layer" min="1" max="${Math.max(1, layers)}" value="${shown || layers}"></label>
        </div>
        <canvas id="view" class="${mode === "top" && editing ? "editing" : ""}"></canvas>
        <small>${mode === "3d" ? t("view.drag") : ""}</small>`;
  document.body.innerHTML = `
  <main data-tab="${kept.page === "tending" ? "tending" : tab}">
    <aside>
      <nav class="tabs pages">${pages}</nav>
      <section>
        ${bot ? `<label class="field">${t("robot.label")}<select data-set="robot">${robots}</select></label>
          <small>${t(bot.connected ? "connected" : "offline")} · ${t(bot.homed ? "homed" : "notHomed")}${bot.modelName ? ` · ${escape(bot.modelName)}` : ""}</small>` : `<p class="hint">${t("robot.none")}</p>`}
      </section>
      ${kept.page === "pallet" ? `<nav class="tabs">${tabs}</nav>` : ""}
      ${body}
      ${note ? `<div class="note" role="${note.kind === "ok" ? "status" : "alert"}"><p class="${note.kind} grow">${escape(note.text)}</p><button class="icon" data-act="note-close" aria-label="${t("note.close")}">×</button></div>` : ""}
    </aside>
    <div class="preview">${picture}</div>
  </main>`;
  const aside = document.querySelector("aside");
  if (aside) aside.scrollTop = side;
  draw();
}

// ---- Pictures ----

function color(name: string, fallback: string): string {
  return getComputedStyle(document.documentElement).getPropertyValue(name).trim() || fallback;
}

function colors(): Colors {
  return {
    bg: color("--dx-bg", "#fff"),
    line: color("--dx-border-strong", "rgba(0,0,0,.25)"),
    text: color("--dx-text", "#1c1c1a"),
    text3: color("--dx-text-3", "#8b8a84"),
    accent: color("--dx-accent", "#2563eb"),
    danger: color("--dx-danger", "#dc2626"),
    success: color("--dx-success", "#15803d"),
    wood: "#b7791f",
    box: document.documentElement.dataset.theme === "dark" ? "#8a6a43" : "#d9b98b",
  };
}

function canvas(): { g: CanvasRenderingContext2D; w: number; h: number } | null {
  const c = document.querySelector<HTMLCanvasElement>("#view");
  if (!c) return null;
  const box = c.getBoundingClientRect();
  const dpr = window.devicePixelRatio || 1;
  c.width = Math.max(1, Math.round(box.width * dpr));
  c.height = Math.max(1, Math.round(box.height * dpr));
  const g = c.getContext("2d");
  if (!g) return null;
  g.scale(dpr, dpr);
  return { g, w: box.width, h: box.height };
}

function draw() {
  const cv = canvas();
  if (!cv) return;
  if (kept.page === "tending") return drawTending(cv.g, cv.w, cv.h);
  const bad = new Set(problems(d()).flatMap((p) => p.boxes));
  if (mode === "top") {
    drawTop(cv.g, cv.w, cv.h, d(), {
      layer: Math.max(0, (shown || d().layers) - 1),
      editing: editing ? d().custom : null,
      selected,
      bad,
      robot: robotOnPallet(),
      colors: colors(),
      words: { robot: t("view.robot"), start: "" },
    });
  } else {
    drawStack(cv.g, cv.w, cv.h, d(), { view, layers: shown || d().layers, done: count, colors: colors(), robot: robotOnPallet(), words: { robot: t("view.robot") } });
  }
}

/** The tending cell from above, robot mm: the tray's slots, the chuck and its way in, the robot. */
function drawTending(g: CanvasRenderingContext2D, w: number, h: number) {
  const c = colors();
  const x = kept.tending;
  const at = (name: string) => project.points.find((p) => p.name === name) ?? null;
  const raw = at(x.tray.point);
  const chuck = at(x.load);
  const pts: [number, number][] = [[0, 0]];
  const slots: [number, number][] = [];
  if (raw) for (let r = 0; r < x.tray.rows; r++) for (let k = 0; k < x.tray.columns; k++) slots.push([raw.x + k * x.tray.pitchX, raw.y + r * x.tray.pitchY]);
  pts.push(...slots);
  if (chuck) pts.push([chuck.x, chuck.y], [chuck.x + x.approach[0], chuck.y + x.approach[1]]);
  const xs = pts.map((p) => p[0]);
  const ys = pts.map((p) => p[1]);
  const [x0, x1, y0, y1] = [Math.min(...xs) - 100, Math.max(...xs) + 100, Math.min(...ys) - 100, Math.max(...ys) + 100];
  const k = Math.min(w / (x1 - x0), h / (y1 - y0));
  const s = (p: [number, number]): [number, number] => [(w - (x1 - x0) * k) / 2 + (p[0] - x0) * k, (h + (y1 - y0) * k) / 2 - (p[1] - y0) * k];
  g.clearRect(0, 0, w, h);
  g.font = "11px sans-serif";
  slots.forEach((p, i) => {
    const [a, b] = s(p);
    g.fillStyle = tendState && i < tendState.slot ? c.text3 : c.box;
    g.fillRect(a - 8, b - 8, 16, 16);
    g.strokeStyle = c.line;
    g.strokeRect(a - 8, b - 8, 16, 16);
  });
  if (raw) {
    const [a, b] = s(slots[0]);
    g.fillStyle = c.text;
    g.fillText(t("tend.tray"), a - 8, b + 22);
  }
  if (chuck) {
    const [a, b] = s([chuck.x, chuck.y]);
    const [e, f] = s([chuck.x + x.approach[0], chuck.y + x.approach[1]]);
    g.strokeStyle = c.accent;
    g.lineWidth = 2;
    g.beginPath();
    g.moveTo(e, f);
    g.lineTo(a, b);
    g.stroke();
    g.fillStyle = c.accent;
    g.beginPath();
    g.arc(a, b, 9, 0, Math.PI * 2);
    g.fill();
    g.fillStyle = c.text;
    g.fillText(t("tend.load"), a + 12, b - 10);
  }
  const [rx, ry] = s([0, 0]);
  g.fillStyle = c.success;
  g.beginPath();
  g.arc(rx, ry, 10, 0, Math.PI * 2);
  g.fill();
  g.fillStyle = c.text;
  g.fillText(t("view.robot"), rx + 13, ry - 8);
}

// ---- Actions ----

async function readCount() {
  try {
    const v = await app.variables.get(countVar(job()));
    const value = (v.value as { value?: unknown })?.value;
    count = typeof value === "number" ? value : null;
  } catch {
    count = null;
  }
}

async function readTendState() {
  const p = `Tend${kept.tending.key}_`;
  try {
    const [a, b] = await Promise.all([app.variables.get(`${p}Slot`), app.variables.get(`${p}InMachine`)]);
    const n = (v: { value: unknown }) => Number((v.value as { value?: unknown })?.value);
    tendState = { slot: n(a), inMachine: n(b) };
  } catch {
    tendState = null;
  }
}

async function setNumber(name: string, value: number) {
  await app.variables.set(name, { type: "number", value }, true);
}

async function teach(path: string) {
  try {
    project = await app.project();
    const bot = robot();
    const p = bot?.position;
    if (!bot || !p || !bot.homed) {
      note = { kind: "error", text: t("pick.noPosition") };
      return render();
    }
    const keys = path.split(".");
    let o = kept as unknown as Record<string, unknown>;
    for (const k of keys.slice(0, -1)) o = o[k] as Record<string, unknown>;
    let name = String(o[keys[keys.length - 1]]);
    if (!/^Pallet[A-Za-z0-9_]+$/.test(name)) name = path.includes("load") ? "PalletChuck" : path.includes("tray") ? "PalletRaw" : "PalletPick";
    await app.savePoint({ name, x: Math.round(p.x * 100) / 100, y: Math.round(p.y * 100) / 100, z: Math.round(p.z * 100) / 100 });
    setPath(path, name);
    keep();
    project = await app.project();
    note = { kind: "ok", text: t("pick.taught", { name, x: fix(p.x, 1), y: fix(p.y, 1), z: fix(p.z, 1) }) };
  } catch (e) {
    note = { kind: "error", text: message(e) };
  }
  render();
}

function duration(ms: number): string {
  const s = Math.round(ms / 1000);
  if (s < 90) return `${s} s`;
  const m = Math.round(s / 60);
  return m < 90 ? `${m} min` : `${Math.floor(m / 60)} h ${m % 60} min`;
}

function report(r: DryRunReport, boxes: number) {
  if (r.verdict === "timeLimit") return { kind: "error" as const, text: t("try.limit") };
  if (r.verdict !== "completed") return { kind: "error" as const, text: t("try.failed", { why: r.error ? `${r.error.message}${r.error.line ? ` (${r.error.line})` : ""}` : r.verdict }) };
  if (r.collisions?.length) {
    const c = r.collisions[0];
    return { kind: "error" as const, text: t("try.collisions", { n: r.collisions.length, what: c.name ?? c.with, line: c.line ?? "?" }) };
  }
  return { kind: "ok" as const, text: t("try.ok", { time: duration(r.simulatedMs), per: fix(r.simulatedMs / 1000 / Math.max(1, boxes), 1) }) };
}

async function create(which: Page) {
  const bot = robot();
  if (!bot) return;
  busy = true;
  render();
  try {
    if (which === "pallet") {
      const w = palletProgram(job(), bot, programWords(lang));
      saved = await app.saveProgram({ name: kept.programName.trim() || "Pallet", source: w.source, device: bot.id });
      made(saved.name);
      await readCount();
      if (count === null) {
        await setNumber(countVar(job()), 0);
        count = 0;
      }
    } else {
      const source = tendingProgram(kept.tending, bot, tendingWords(lang));
      saved = await app.saveProgram({ name: kept.tendingName.trim() || "Machine tending", source, device: bot.id });
      made(saved.name);
      await readTendState();
      if (!tendState) {
        await setNumber(`Tend${kept.tending.key}_Slot`, 0);
        await setNumber(`Tend${kept.tending.key}_InMachine`, 0);
        await readTendState();
      }
    }
    note = { kind: "ok", text: t("program.saved", { name: saved.name }) };
  } catch (e) {
    note = { kind: "error", text: message(e) };
  }
  busy = false;
  render();
}

async function tryIt(which: Page) {
  const bot = robot();
  if (!bot) return;
  busy = true;
  tried = { kind: "warn", text: t("try.running") };
  render();
  try {
    const source = which === "pallet" ? palletProgram(job(), bot, programWords(lang), true).source : tendingProgram(kept.tending, bot, tendingWords(lang), true);
    const boxes = which === "pallet" ? stats(d()).boxes : kept.tending.tray.columns * kept.tending.tray.rows;
    // The pallet (or the trays) and the boxes the tool carries, drawn with the try in the 3D view.
    const scene = which === "pallet" ? palletScene(job(), frames()) : tendingScene(kept.tending, project.points);
    const r = await app.dryRun({
      source,
      device: bot.id,
      homed: true,
      maxSeconds: 3600,
      show: true,
      pathPoints: 3000,
      name: which === "pallet" ? kept.programName : kept.tendingName,
      ...(scene ? { scene } : {}),
    });
    tried = report(r, boxes);
  } catch (e) {
    tried = { kind: "error", text: message(e) };
  }
  busy = false;
  render();
}

function act(what: string, arg: string) {
  const dd = d();
  switch (what) {
    case "page":
      kept.page = arg as Page;
      saved = null;
      tried = null;
      note = null;
      keep();
      if (kept.page === "tending") void readTendState().then(render);
      return render();
    case "note-close":
      note = null;
      return render();
    case "tab":
      tab = arg as Tab;
      note = null;
      scrollTo(0, 0);
      document.querySelector("aside")?.scrollTo(0, 0);
      if (tab === "full") void readCount().then(render);
      return render();
    case "mode":
      mode = arg as "top" | "3d";
      return render();
    case "fill": {
      const h = Number(document.querySelector<HTMLInputElement>("#max-height")?.value);
      if (Number.isFinite(h) && dd.box.height > 0) dd.layers = Math.max(1, Math.min(50, Math.floor(h / dd.box.height)));
      break;
    }
    case "edit-start":
      dd.custom = firstLayer(dd).map((p) => ({ ...p }));
      editing = true;
      mode = "top";
      shown = 1;
      selected = -1;
      break;
    case "edit-back":
      dd.custom = null;
      editing = false;
      selected = -1;
      break;
    case "edit-turn":
      if (dd.custom && dd.custom[selected]) dd.custom[selected] = snap(dd, { ...dd.custom[selected], turned: !dd.custom[selected].turned });
      break;
    case "edit-remove":
      if (dd.custom && selected >= 0) dd.custom.splice(selected, 1);
      selected = -1;
      break;
    case "edit-add": {
      if (!dd.custom) break;
      const spot = freeSpot(dd, dd.custom, false) ?? freeSpot(dd, dd.custom, true);
      if (spot) {
        dd.custom.push(spot);
        selected = dd.custom.length - 1;
        note = null;
      } else note = { kind: "warn", text: t("edit.full") };
      break;
    }
    case "clear-auto": {
      const m = job().moves;
      m.clear = Math.round(dd.layers * dd.box.height + m.approach + 50);
      const map = placeMap();
      if (map) m.travelZ = Math.round(map([dd.pallet.length / 2, dd.pallet.width / 2, m.clear])[2]);
      break;
    }
    case "teach":
      return void teach(arg);
    case "create":
      return void create("pallet");
    case "tend-create":
      return void create("tending");
    case "try":
      return void tryIt("pallet");
    case "tend-try":
      return void tryIt("tending");
    case "open":
      if (saved) void app.openProgram(saved.id).catch((e) => ((note = { kind: "error", text: message(e) }), render()));
      return;
    case "count-new":
    case "count-set": {
      const total = stats(dd).boxes;
      const to = what === "count-new" ? 0 : Math.round(Number(document.querySelector<HTMLInputElement>("#count-to")?.value));
      if (!(to >= 0 && to <= total)) return;
      void setNumber(countVar(job()), to)
        .then(readCount)
        .then(render)
        .catch((e) => ((note = { kind: "error", text: message(e) }), render()));
      return;
    }
    case "tend-reset": {
      const p = `Tend${kept.tending.key}_`;
      void Promise.all([setNumber(`${p}Slot`, 0), setNumber(`${p}InMachine`, 0)])
        .then(readTendState)
        .then(render)
        .catch((e) => ((note = { kind: "error", text: message(e) }), render()));
      return;
    }
    default:
      return;
  }
  saved = null;
  tried = null;
  keep();
  render();
}

/** Something changed that sets other things: a new robot's tool lines, a preset. */
function changed(path: string) {
  if (path === "robot") {
    const fam = familyOf(robot());
    kept.job.tool = { ...TOOL_LINES[fam] };
    kept.tending.tool = { ...TOOL_LINES[fam] };
    if (fam !== "arm") kept.job.placement.frame = null;
  }
  if (path === "job.design.kind" || path.startsWith("job.design.box") || path.startsWith("job.design.pallet")) {
    if (d().custom && !path.startsWith("job.design.pallet")) {
      d().custom = null;
      editing = false;
    }
  }
  if (path === "job.key") void readCount();
}

function bind() {
  document.body.addEventListener("click", (event) => {
    const button = (event.target as HTMLElement).closest<HTMLElement>("[data-act]");
    if (button && button.tagName !== "SELECT" && !(button as HTMLButtonElement).disabled) act(button.dataset.act!, button.dataset.i ?? "");
  });
  document.body.addEventListener("change", (event) => {
    const input = event.target as HTMLInputElement;
    if (input.id === "layer" || input.id === "max-height" || input.id === "count-to") return;
    if (input.dataset.actChange === "preset") {
      const s = PALLETS[input.value];
      if (s) {
        d().pallet.length = s.length;
        d().pallet.width = s.width;
      }
    } else if (input.dataset.check) setPath(input.dataset.check, input.checked);
    else if (input.dataset.set) {
      const path = input.dataset.set;
      if (input.dataset.num) {
        const value = Number(input.value);
        if (input.value.trim() === "" || !Number.isFinite(value)) return render();
        setPath(path, value);
      } else if (input.dataset.null) setPath(path, input.value || null);
      else setPath(path, input.value);
      changed(path);
    } else return;
    saved = null;
    tried = null;
    keep();
    render();
  });
  document.body.addEventListener("input", (event) => {
    const input = event.target as HTMLInputElement;
    if (input.id !== "layer") return;
    shown = Number(input.value) >= d().layers ? 0 : Number(input.value);
    const label = document.querySelector("#layer-n");
    if (label) label.textContent = String(shown || d().layers);
    draw();
  });

  // The picture: turn the 3D view, or move boxes of a layer laid by hand.
  let drag: { x: number; y: number; yaw: number; pitch: number } | null = null;
  let moving: { index: number; dx: number; dy: number; moved: boolean } | null = null;
  const pallet = (event: PointerEvent) => {
    const c = event.target as HTMLCanvasElement;
    const box = c.getBoundingClientRect();
    return fromScreen(topMap(d(), box.width, box.height), event.clientX - box.left, event.clientY - box.top);
  };
  document.body.addEventListener("pointerdown", (event) => {
    const target = event.target as HTMLElement;
    if (target.id !== "view" || kept.page !== "pallet") return;
    if (mode === "3d") {
      drag = { x: event.clientX, y: event.clientY, yaw: view.yaw, pitch: view.pitch };
    } else if (editing && d().custom) {
      const [x, y] = pallet(event);
      const i = boxAt(d(), d().custom!, x, y);
      selected = i;
      if (i >= 0) moving = { index: i, dx: d().custom![i].x - x, dy: d().custom![i].y - y, moved: false };
      render();
    } else return;
    target.setPointerCapture(event.pointerId);
  });
  document.body.addEventListener("pointermove", (event) => {
    if (drag) {
      view.yaw = drag.yaw - (event.clientX - drag.x) * 0.5;
      view.pitch = Math.max(5, Math.min(89, drag.pitch + (event.clientY - drag.y) * 0.3));
      draw();
    } else if (moving && d().custom) {
      const [x, y] = pallet(event);
      const p: Place = d().custom![moving.index];
      d().custom![moving.index] = snap(d(), { x: x + moving.dx, y: y + moving.dy, turned: p.turned });
      moving.moved = true;
      draw();
    }
  });
  document.body.addEventListener("pointerup", () => {
    drag = null;
    if (moving?.moved) {
      saved = null;
      tried = null;
      keep();
      render();
    }
    moving = null;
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
  const j = stored.job ?? ({} as Partial<Job>);
  kept = {
    ...kept,
    ...stored,
    job: {
      ...JOB,
      ...j,
      design: { ...DESIGN, ...j.design, pallet: { ...DESIGN.pallet, ...j.design?.pallet }, box: { ...DESIGN.box, ...j.design?.box } },
      placement: { ...PLACEMENT, ...j.placement },
      tool: { ...JOB.tool, ...j.tool },
      source: { ...JOB.source, ...j.source },
      moves: { ...MOVES, ...j.moves },
      full: { ...JOB.full, ...j.full },
    },
    tending: { ...TENDING, ...stored.tending },
  };
  editing = !!kept.job.design.custom;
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
  const fresh = !stored;
  restore(stored);
  await reread();
  if (fresh) {
    // The first time: the tool lines of the robot, and a frame named like a pallet if it has one.
    const bot = robot();
    const fam = familyOf(bot);
    kept.job.tool = { ...TOOL_LINES[fam] };
    kept.tending.tool = { ...TOOL_LINES[fam] };
    const frame = (bot?.frames ?? []).find((f) => /pallet/i.test(f.name)) ?? null;
    if (fam === "arm" && frame) kept.job.placement.frame = frame.name;
    if (fam === "arm" && !frame) {
      // An arm without a pallet frame: a pallet on the floor beside it and two layers, which
      // the Elbot reaches all over with the tool down (tried on its simulated twin).
      kept.job.placement = { frame: null, x: -600, y: 250, z: 0, turn: 0 };
      kept.job.design = { ...kept.job.design, layers: 2 };
      kept.job.moves = { ...kept.job.moves, clear: 650, travelZ: 650 };
    }
    if (fam !== "arm" && bot?.workspace) {
      // A Delta X robot: a small tray under it, and small boxes.
      const z = Math.round(bot.workspace.zMin + 40);
      kept.job.design = { ...DESIGN, pallet: { length: 200, width: 120, overhang: 0 }, box: { length: 60, width: 40, height: 20, mass: 0.1 }, kind: "column", layers: 2 };
      kept.job.placement = { frame: null, x: -100, y: -60, z, turn: 0 };
      kept.job.moves = { ...MOVES, approach: 20, clear: 80, travelZ: z + 100, speed: 200, slow: 50 };
    }
    render();
  }
  await readCount();
  render();
}

void start();

