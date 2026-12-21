// Mock backend slice: the production journal (runs, counts, faults), kept per project in
// `localStorage`, with the rules of the core (`crates/deltax-core/src/production.rs`): a
// Run of the cell is a line, a single program started from the editor is not; the count is
// what the count variable rises by; a fault ends the run as a fault.
// OWNER: ui-production.

import { currentBatch } from "./vision/feeder";
import { isActive } from "../programState";
import type {
  CellState,
  PracticeTally,
  Door,
  PluginCommand,
  MeasureStat,
  ProductionFault,
  ProductionPart,
  ProductionQuality,
  ProductionReport,
  ProductionRun,
  ProductionSetup,
  ProductionTotal,
  ProgramId,
  RunEnd,
  WorkerInfo,
} from "../types";
import { readJson, removeKey, writeJson } from "./project/storage";
import { db, emit, fail, now, subscribe, type ProductionApi } from "./state";

/** Rows of each table in a report. */
const REPORT_ROWS = 500;
/** Values of a measurement a report draws. */
const RECENT_VALUES = 200;

interface Live {
  before: PracticeTally;
  counting: boolean;
  last: number | null;
  count: number;
  stop: { door: Door; halt: boolean } | null;
  faulted: string | null;
}

interface StoredRun {
  practice?: PracticeTally;
  id: number;
  product: string | null;
  name: string;
  programs: ProgramId[];
  door: Door;
  startedAt: number;
  endedAt: number | null;
  end: RunEnd | null;
  endedBy: Door | null;
  message: string | null;
  /** The count so far at moments of the run, in time order. */
  points: [number, number][];
}

interface Journal {
  setup: ProductionSetup;
  runs: StoredRun[];
  faults: ProductionFault[];
  /** The parts programs wrote down (`logPart`), oldest first. */
  parts: ProductionPart[];
  /** What plugins allowed to control the cell did, oldest first. */
  pluginCommands?: PluginCommand[];
  /** Faults raised before this moment belong to a history that was cleared. */
  since: number;
}

const key = (path: string) => `deltax.mock.production:${path}`;

let loadedFor: string | null = null;
let journal: Journal = { setup: { countVar: null, shifts: [] }, runs: [], faults: [], parts: [], since: 0 };
/** What is known only while a run runs, by run id. */
const live = new Map<number, Live>();

function open(): Journal {
  const path = db.project.path;
  if (loadedFor === path) return journal;
  const stored = readJson<Partial<Journal>>(key(path));
  journal = {
    setup: { countVar: stored?.setup?.countVar ?? null, shifts: stored?.setup?.shifts ?? [] },
    runs: stored?.runs ?? [],
    faults: stored?.faults ?? [],
    parts: stored?.parts ?? [],
    since: now(),
  };
  loadedFor = path;
  live.clear();
  // What a closed page left open ends at the last moment the journal knows of.
  const last = Math.max(0, ...journal.runs.map((r) => r.points.at(-1)?.[0] ?? r.startedAt), ...journal.faults.map((f) => f.at));
  for (const run of journal.runs) {
    if (run.endedAt === null) Object.assign(run, { endedAt: Math.max(last, run.startedAt), end: "interrupted" satisfies RunEnd });
  }
  for (const fault of journal.faults) fault.resetAt ??= Math.max(last, fault.at);
  return journal;
}

function save() {
  writeJson(key(db.project.path), { setup: journal.setup, runs: journal.runs, faults: journal.faults, parts: journal.parts });
  emit({ kind: "production" });
}

function checked(setup: ProductionSetup): ProductionSetup {
  let countVar = setup.countVar?.trim() ?? "";
  if (countVar.startsWith("#")) countVar = countVar.slice(1).trim();
  if (/\s/.test(countVar)) fail("invalidArgument", "The count variable's name must not contain blanks.");
  if (setup.shifts.some((m) => !Number.isInteger(m) || m < 0 || m >= 24 * 60)) {
    fail("invalidArgument", "A shift starts between 00:00 and 23:59.");
  }
  const shifts = [...new Set(setup.shifts)].sort((a, b) => a - b);
  if (shifts.length > 6) fail("invalidArgument", "At most 6 shifts.");
  return { countVar: countVar || null, shifts };
}

function countNow(): number | null {
  const name = open().setup.countVar;
  const value = name ? db.vars.get(name)?.value : undefined;
  return value?.type === "number" ? value.value : null;
}

function tally(): PracticeTally {
  const { taken = 0, missed = 0, putDown = 0 } = currentBatch()?.world ?? {};
  return { taken, missed, putDown };
}

function practiceSince(start: PracticeTally): PracticeTally | undefined {
  if (!currentBatch()) return undefined;
  const end = tally();
  return {
    taken: end.taken - start.taken,
    missed: end.missed - start.missed,
    putDown: end.putDown - start.putDown,
  };
}

/** A Run of the cell starts (Run on the operator screen, Run project). */
export function noteRunStarted(product: { id: string; name: string } | null, programs: ProgramId[], door: Door) {
  const j = open();
  const id = Math.max(0, ...j.runs.map((r) => r.id)) + 1;
  j.runs.push({
    id,
    product: product?.id ?? null,
    name: product?.name ?? "",
    programs,
    door,
    startedAt: now(),
    endedAt: null,
    end: null,
    endedBy: null,
    message: null,
    points: [],
  });
  live.set(id, { before: tally(), counting: j.setup.countVar !== null, last: countNow(), count: 0, stop: null, faulted: null });
  save();
}

/** The product changed while the runs with one of `programs` ran: each ends as a changeover
 * and a run of `product` goes on with the same programs, from the same door. */
export function noteChangeover(programs: ProgramId[], product: { id: string; name: string }) {
  for (const run of [...open().runs]) {
    const state = live.get(run.id);
    if (!state || !run.programs.some((p) => programs.includes(p))) continue;
    const value = countNow();
    if (value !== null) countChanged(value);
    live.delete(run.id);
    const at = Math.max(now(), run.startedAt);
    if (state.counting) run.points.push([at, state.count]);
    Object.assign(run, { endedAt: at, end: "changeover" satisfies RunEnd, endedBy: null, message: null });
    noteRunStarted(product, run.programs, run.door);
  }
  save();
  emit({ kind: "production" });
}

/** A plugin allowed to control the cell gave a command, or its switch was turned. */
export function notePluginCommand(command: PluginCommand) {
  const j = open();
  (j.pluginCommands ??= []).push(command);
  save();
  emit({ kind: "production" });
}

/** Someone asks to stop: the runs with one of `programs` (null: every run). */
export function noteStop(programs: ProgramId[] | null, door: Door, halt: boolean) {
  for (const run of open().runs) {
    const state = live.get(run.id);
    if (!state || state.stop) continue;
    if (programs && !run.programs.some((p) => programs.includes(p))) continue;
    state.stop = { door, halt };
  }
}

function countChanged(value: number) {
  const run = [...open().runs].reverse().find((r) => live.get(r.id)?.counting);
  const state = run && live.get(run.id);
  if (!run || !state) return;
  const rise = value - (state.last ?? 0);
  state.last = value;
  if (rise <= 0) return;
  state.count += rise;
  emit({ kind: "production" });
}

function settle() {
  for (const run of open().runs) {
    const state = live.get(run.id);
    if (!state) continue;
    const workers = run.programs.map((p) => db.workers.get(p));
    if (workers.some((w) => w && isActive(w.state))) continue;
    const value = countNow();
    if (value !== null) countChanged(value);
    const why = (w: WorkerInfo | undefined) =>
      w?.error ? `${w.program}, line ${w.error.line}: ${w.error.message} (${w.error.code})` : null;
    const faulted = workers.find((w) => w?.state === "faulted");
    const failed = workers.find((w) => w?.state === "failed");
    const stopped = workers.some((w) => w?.state !== "completed");
    let end: RunEnd = "finished";
    let endedBy: Door | null = null;
    let message: string | null = null;
    if (faulted || state.faulted) {
      end = "fault";
      message = why(faulted) ?? state.faulted;
    } else if (failed) {
      end = "failed";
      message = why(failed);
    } else if (stopped) {
      end = state.stop?.door === "system" ? "interrupted" : state.stop?.halt ? "halted" : "stopped";
      endedBy = end === "interrupted" ? null : (state.stop?.door ?? null);
    }
    live.delete(run.id);
    const at = Math.max(now(), run.startedAt);
    if (state.counting) run.points.push([at, state.count]);
    Object.assign(run, { endedAt: at, end, endedBy, message, practice: practiceSince(state.before) });
    save();
  }
}

function cellChanged(cell: CellState) {
  const j = open();
  const last = j.faults.at(-1);
  if (cell.fault) {
    const fault = cell.fault;
    if (fault.at < j.since || last?.at === fault.at) return;
    const running = j.runs.filter((r) => live.has(r.id));
    const hit = running.find((r) => fault.program !== null && r.programs.includes(fault.program)) ?? running.at(-1);
    for (const run of running) {
      const state = live.get(run.id);
      if (state) state.faulted ??= fault.message;
    }
    j.faults.push({
      at: fault.at,
      code: fault.code,
      message: fault.message,
      device: fault.device,
      program: fault.program,
      run: hit?.id ?? null,
      resetAt: null,
    });
    save();
  } else if (last && last.resetAt === null) {
    last.resetAt = Math.max(now(), last.at);
    save();
  }
}

// The journal follows the mock core's events, like the core's own watcher.
subscribe((batch) => {
  for (const event of batch) {
    if (event.kind === "worker" && !isActive(event.worker.state)) settle();
    else if (event.kind === "cell") cellChanged(event.cell);
    else if (event.kind === "vars" && live.size > 0) {
      const name = open().setup.countVar;
      const value = event.changed.find((v) => v.name === name)?.value;
      if (value?.type === "number") countChanged(value.value);
    } else if (event.kind === "project") open();
  }
});

/** Parts counted before `t`; a run still running has its latest count at `at`. */
function countBefore(run: StoredRun, t: number, at: number): number {
  let count = 0;
  for (const [moment, value] of run.points) {
    if (moment >= t) return count;
    count = value;
  }
  const state = live.get(run.id);
  return state?.counting && at < t ? state.count : count;
}

const counted = (run: StoredRun) => run.points.length > 0 || live.get(run.id)?.counting === true;

/** The report of a period, by the rules of the core. */
export function buildReport(j: Journal, at: number, from: number, to: number): ProductionReport {
  const emptyTotal = (product: string | null, name: string): ProductionTotal => ({
    product,
    name,
    runs: 0,
    runMs: 0,
    count: null,
    faults: 0,
    faultMs: 0,
  });
  const total = emptyTotal(null, "");
  const products: ProductionTotal[] = [];
  const runs: ProductionRun[] = [];
  for (const run of j.runs) {
    const end = run.endedAt ?? at;
    if (run.startedAt >= to || end < from) continue;
    const runMs = Math.max(0, Math.min(end, to) - Math.max(run.startedAt, from));
    const inRange = counted(run) ? Math.max(0, countBefore(run, to, at) - countBefore(run, from, at)) : null;
    let line = products.find((p) => p.product === run.product);
    if (!line) products.push((line = emptyTotal(run.product, run.name)));
    line.name = run.name;
    for (const sum of [total, line]) {
      sum.runs += 1;
      sum.runMs += runMs;
      if (inRange !== null) sum.count = (sum.count ?? 0) + inRange;
    }
    const { points: _points, ...row } = run;
    const logged = j.parts.filter((p) => p.run === run.id);
    runs.push({
      ...row,
      practice: live.has(run.id) ? practiceSince(live.get(run.id)!.before) : run.practice,
      count: counted(run) ? countBefore(run, Infinity, at) : null,
      countInRange: inRange,
      parts: logged.length,
      failed: logged.filter((p) => p.pass === false).length,
    });
  }
  const faults: ProductionFault[] = [];
  for (const fault of j.faults) {
    if (fault.at < from || fault.at >= to) continue;
    const down = Math.max(0, (fault.resetAt ?? at) - fault.at);
    total.faults += 1;
    total.faultMs += down;
    const run = j.runs.find((r) => r.id === fault.run);
    const line = run && products.find((p) => p.product === run.product);
    if (line) {
      line.faults += 1;
      line.faultMs += down;
    }
    faults.push({ ...fault });
  }
  runs.reverse();
  faults.reverse();
  const inPeriod = j.parts.filter((p) => p.at >= from && p.at < to);
  const parts = [...inPeriod].reverse();
  const pluginCommands = (j.pluginCommands ?? []).filter((c) => c.at >= from && c.at < to).reverse();
  const truncated = runs.length > REPORT_ROWS || faults.length > REPORT_ROWS || parts.length > REPORT_ROWS || pluginCommands.length > REPORT_ROWS;
  return {
    from,
    to,
    total,
    products,
    runs: runs.slice(0, REPORT_ROWS),
    faults: faults.slice(0, REPORT_ROWS),
    truncated,
    quality: quality(inPeriod),
    parts: parts.slice(0, REPORT_ROWS),
    ...(pluginCommands.length ? { pluginCommands: pluginCommands.slice(0, REPORT_ROWS) } : {}),
  };
}

/** Pass and fail, the reasons and the spread of each value over `parts` (oldest first), as the core counts them. */
export function quality(parts: readonly ProductionPart[]): ProductionQuality {
  const out: ProductionQuality = { parts: parts.length, passed: 0, failed: 0, codes: 0, reasons: [], stats: [] };
  const series: { job: string; label: string; check: string; values: number[]; low: number | null; high: number | null }[] = [];
  for (const part of parts) {
    if (part.pass === true) out.passed++;
    if (part.pass === false) out.failed++;
    if (part.text !== undefined) out.codes++;
    for (const check of part.failed ?? []) {
      const reason = out.reasons.find((r) => r.job === part.job && r.label === part.label && r.check === check);
      if (reason) reason.count++;
      else out.reasons.push({ job: part.job, label: part.label, check, count: 1 });
    }
    for (const value of part.values ?? []) {
      let line = series.find((s) => s.job === part.job && s.label === part.label && s.check === value.name);
      if (!line) series.push((line = { job: part.job, label: part.label, check: value.name, values: [], low: null, high: null }));
      line.values.push(value.value);
      line.low = value.min ?? null;
      line.high = value.max ?? null;
    }
  }
  out.reasons.sort((a, b) => b.count - a.count);
  out.stats = series.map(({ job, label, check, values, low, high }): MeasureStat => {
    const n = values.length;
    const mean = values.reduce((a, b) => a + b, 0) / n;
    const spread = n < 2 ? 0 : Math.sqrt(values.reduce((a, v) => a + (v - mean) ** 2, 0) / (n - 1));
    const up = high === null ? null : (high - mean) / (3 * spread);
    const down = low === null ? null : (mean - low) / (3 * spread);
    const cpk = !(spread > 0) ? null : up !== null && down !== null ? Math.min(up, down) : (up ?? down);
    return { job, label, check, count: n, mean, spread, min: Math.min(...values), max: Math.max(...values), low, high, cpk, recent: values.slice(-RECENT_VALUES) };
  });
  return out;
}

/** A drawing of a failed part, as the core keeps its picture (the mock has no camera picture). */
function mockPicture(part: ProductionPart): string {
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="640" height="480"><rect width="640" height="480" fill="#3a3d42"/><g transform="translate(320 240) rotate(-18)"><rect x="-90" y="-55" width="180" height="110" fill="#c9ccc7"/><circle cx="-45" cy="0" r="16" fill="#3a3d42"/><rect x="25" y="-18" width="34" height="34" fill="#3a3d42"/><rect x="-100" y="-65" width="200" height="130" fill="none" stroke="#e61e1e" stroke-width="4"/></g><text x="16" y="460" fill="#fff" font-family="sans-serif" font-size="16">${part.job} · ${(part.failed ?? []).join(", ")}</text></svg>`;
  return `data:image/svg+xml;charset=utf-8,${encodeURIComponent(svg)}`;
}

export const productionMock: ProductionApi = {
  async productionSetup() {
    return { ...open().setup };
  },

  async setProductionSetup(setup) {
    const j = open();
    j.setup = checked(setup);
    save();
    return { ...j.setup };
  },

  async productionReport(from, to) {
    return buildReport(open(), now(), from, to);
  },

  async productionFindParts(text) {
    const wanted = text.trim().toLowerCase();
    if (!wanted) return [];
    return open()
      .parts.filter((p) => p.text?.toLowerCase().includes(wanted))
      .reverse()
      .slice(0, 500)
      .map((p) => ({ ...p }));
  },

  async productionPicture(path) {
    if (!path.startsWith(".failed-parts/") || path.includes("..") || !path.endsWith(".jpg")) {
      fail("invalidArgument", "That is not the picture of a failed part.");
    }
    const part = open().parts.find((p) => p.picture === path);
    if (!part) fail("notFound", "This picture is no longer kept (only the latest 2000 are).");
    return mockPicture(part);
  },

  async exportProduction(dest, table, from, to) {
    const report = buildReport(open(), now(), from, to);
    console.info(`[mock] export ${report[table].length} ${table} of the production journal to ${dest}`);
  },

  async clearProduction() {
    const j = open();
    if (live.size > 0) fail("busy", "Stop the cell before clearing the production history.");
    j.runs = [];
    j.faults = [];
    j.parts = [];
    j.since = now();
    save();
  },
};

// ── development helpers ──

/** Fill the journal with a few days of made-up history, to look at the panel. */
export function seedDemoProduction(days = 3) {
  const j = open();
  const hour = 3_600_000;
  const start = new Date();
  start.setHours(6, 0, 0, 0);
  j.setup = { countVar: j.setup.countVar ?? "made", shifts: j.setup.shifts.length ? j.setup.shifts : [6 * 60, 14 * 60, 22 * 60] };
  j.runs = [];
  j.faults = [];
  j.parts = [];
  let id = 1;
  const names = [
    { id: "product-1", name: "Round cakes" },
    { id: "product-2", name: "Square cakes" },
  ];
  for (let day = days - 1; day >= 0; day--) {
    const base = start.getTime() - day * 24 * hour;
    for (let n = 0; n < 5; n++) {
      const startedAt = base + n * 1.6 * hour;
      const endedAt = startedAt + (0.6 + ((n * 7 + day * 3) % 5) / 6) * hour;
      if (endedAt > now()) break;
      const product = names[(n + day) % 2];
      const faulty = (n + day) % 4 === 3;
      const count = Math.round((endedAt - startedAt) / 4_000);
      j.runs.push({
        id,
        product: product.id,
        name: product.name,
        programs: ["pick"],
        door: n % 3 === 2 ? "app" : "operator",
        startedAt,
        endedAt,
        end: faulty ? "fault" : n % 3 === 1 ? "stopped" : "finished",
        endedBy: !faulty && n % 3 === 1 ? "operator" : null,
        message: faulty ? "robot0 did not answer `G01 X40 Y10 Z-290` in 5000 ms" : null,
        points: [[endedAt, count]],
      });
      seedParts(j, id, startedAt, endedAt);
      if (faulty) {
        j.faults.push({
          at: endedAt,
          code: "timeout",
          message: "robot0 did not answer `G01 X40 Y10 Z-290` in 5000 ms",
          device: "robot0",
          program: "pick",
          run: id,
          resetAt: endedAt + 4 * 60_000,
        });
      }
      id++;
    }
  }
  save();
}

if (typeof window !== "undefined") {
  const host = window as unknown as { __mock?: Record<string, unknown> };
  host.__mock = Object.assign(host.__mock ?? {}, {
    /** `__mock.production()` — a few days of made-up runs and faults. */
    production: seedDemoProduction,
  });
}

/** Plates checked and labels read in run `run`: what `logPart` writes down. */
function seedParts(j: Journal, run: number, from: number, to: number) {
  const faults = ["Length", "Hole", "Surface", "Mark"];
  const lots = ["LOT 4471-B", "LOT 4472-A", "LOT 4473-C"];
  let seed = run * 7919;
  const random = () => ((seed = (seed * 16807) % 2147483647) - 1) / 2147483646;
  const gauss = () => Math.sqrt(-2 * Math.log(random() || 1e-9)) * Math.cos(2 * Math.PI * random());
  const n = 60;
  for (let k = 0; k < n; k++) {
    const at = Math.round(from + ((to - from) * (k + 0.5)) / n);
    if (k % 6 === 5) {
      const lot = lots[(run + k) % lots.length];
      j.parts.push({ at, run, job: "Codes practice", label: "Label", pass: null, code: "DataMatrix", text: `${lot} ${String(k).padStart(3, "0")}`, x: 20, y: -10 });
      continue;
    }
    const length = 40 + 0.03 * gauss() + (k % 23 === 22 ? -1.6 : 0);
    const hole = 8 + 0.008 * gauss();
    const failed = k % 23 === 22 ? ["Length", "Surface"] : random() < 0.04 ? [faults[1 + Math.floor(random() * 3)]] : [];
    const at0 = at;
    j.parts.push({
      at: at0,
      run,
      job: "Checks practice",
      label: "Plate",
      pass: failed.length === 0,
      failed,
      values: [
        { name: "Length", value: Math.round(length * 1000) / 1000, min: 39.9, max: 40.1 },
        { name: "Hole", value: Math.round(hole * 1000) / 1000, min: 7.95, max: 8.05 },
      ],
      x: Math.round(random() * 1000) / 10 - 50,
      y: Math.round(random() * 600) / 10 - 30,
      picture: failed.length ? `.failed-parts/run-${run}/${at0}-${k}.jpg` : undefined,
    });
  }
}

/** Forget the journal of the open project (tests). */
export function resetProductionMock() {
  removeKey(key(db.project.path));
  loadedFor = null;
  live.clear();
}
