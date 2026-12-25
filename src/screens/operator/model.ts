// What the operator screen shows and offers, worked out from the core's state alone: the
// phase of the cell, the one next step, and why Run is not offered yet. Pure, so it is tested
// without a screen. OWNER: ui-operator.

import { referenceBlock } from "../../api/motionReadiness";
import { isActive, startList } from "../../api/programState";
import type {
  CellState,
  DeviceId,
  DeviceInfo,
  OperatorInput,
  OperatorProduct,
  OperatorSetup,
  ProgramId,
  ProgramMeta,
  VarEntry,
  VarValue,
  VisionJob,
  WorkerInfo,
} from "../../api/types";

/**
 * - `fault`: the cell stopped on a fault; the recovery steps show.
 * - `locked`: the emergency stop is pressed or not known; nothing may move.
 * - `stopping`: Stop was pressed, programs are ending.
 * - `running`: the product's programs run.
 * - `notConnected`: a device the programs need is not connected.
 * - `homing`: wait for an in-progress Home to finish.
 * - `needsHome`: a used robot needs a reference or has a latched STOP.
 * - `nothingToRun`: the engineer has not chosen programs yet.
 * - `notSetUp`: something the programs need is not set up yet (`problems` says what): Run
 *   would stop at once, so it is not offered.
 * - `ready`: Run starts the cell.
 */
export type Phase = "fault" | "locked" | "stopping" | "running" | "notConnected" | "homing" | "needsHome" | "nothingToRun" | "notSetUp" | "ready";

/**
 * Something Run's programs need that is not set up, found before Run is pressed:
 * - `noCamera`: a Vision job they look with has no camera;
 * - `notChecked`: a program made for the simulator guards a real robot with `#Checked`, and
 *   nobody has said yet that its positions were checked on the machine.
 */
export type SetupProblem = { kind: "noCamera"; job: string } | { kind: "notChecked"; robot: string };

export interface OperatorView {
  phase: Phase;
  /** The programs Run starts, in order (the missing ones left out). */
  list: ProgramMeta[];
  /** The product chosen now, if the project has products. */
  product: OperatorProduct | null;
  /** Devices the programs need that are not connected. */
  offline: DeviceInfo[];
  /** Connected robots the programs use that must be homed first. */
  unhomed: DeviceInfo[];
  /** When the earliest running program started (ms), for the elapsed time. */
  startedAt: number | null;
  /** Programs of the product that are no longer in the project (names or ids). */
  missing: string[];
  /**
   * The program of the last Run that stopped on an error, while nothing runs: the operator
   * must see that the Run ended, and why, until the next Run. Null otherwise.
   */
  failure: { program: ProgramMeta; line: number | null; message: string } | null;
  /** What is not set up yet (phase `notSetUp`), each once. */
  problems: SetupProblem[];
}

export interface ViewInput {
  setup: OperatorSetup | null;
  cell: CellState;
  devices: DeviceInfo[];
  programs: Record<ProgramId, ProgramMeta>;
  workers: Record<ProgramId, WorkerInfo>;
  /** `settings.safety.requireHome`: motion waits for Home. */
  requireHome: boolean;
  /** What is not set up yet, from [`setupProblems`]; leave out while it is not known. */
  problems?: SetupProblem[];
}

/** The programs Run starts: the chosen product's, else the project's start list. */
export function runList(
  setup: OperatorSetup | null,
  programs: Record<ProgramId, ProgramMeta>,
): { list: ProgramMeta[]; product: OperatorProduct | null; missing: string[] } {
  const product = setup?.products.find((p) => p.id === setup.product) ?? null;
  if (!product) {
    const list = startList(Object.values(programs));
    return { list, product: null, missing: [] };
  }
  const list: ProgramMeta[] = [];
  const missing: string[] = [];
  for (const id of product.programs) {
    const meta = programs[id];
    if (meta) list.push(meta);
    else missing.push(id);
  }
  return { list, product, missing };
}

export function operatorView(input: ViewInput): OperatorView {
  const { setup, cell, devices, programs, workers, requireHome } = input;
  const { list, product, missing } = runList(setup, programs);
  const byId = new Map<DeviceId, DeviceInfo>(devices.map((d) => [d.config.id, d]));

  // The devices the programs are set to; a program without one uses the first robot.
  const used = new Set<DeviceId>();
  for (const meta of list) {
    if (meta.defaultDevice) used.add(meta.defaultDevice);
    else {
      const robot = devices.find((d) => d.state.robot !== null) ?? devices[0];
      if (robot) used.add(robot.config.id);
    }
  }
  const offline = [...used]
    .map((id) => byId.get(id))
    .filter((d): d is DeviceInfo => d !== undefined && d.connection !== "connected");
  const unhomed: DeviceInfo[] = [];
  let homing = false;
  for (const id of used) {
    const device = byId.get(id);
    const robot = device?.state.robot;
    if (!robot || device?.connection !== "connected") continue;
    const block = referenceBlock(robot.homed, robot.stopped, requireHome);
    if (block === "homing") homing = true;
    else if (block) unhomed.push(device);
  }

  const states = list.map((p) => workers[p.id]);
  const activeWorkers = states.filter((w): w is WorkerInfo => w !== undefined && isActive(w.state));
  const startedAt = activeWorkers.reduce<number | null>(
    (first, w) => (w.startedAt !== null && (first === null || w.startedAt < first) ? w.startedAt : first),
    null,
  );
  const failure = activeWorkers.length > 0 ? null : lastFailure(list, workers);
  const problems = input.problems ?? [];
  const base = { list, product, offline, unhomed, startedAt, missing, failure, problems };

  const faulted =
    cell.mode === "faulted" || (cell.mode === "recovering" && (cell.fault !== null || cell.quarantined.length > 0));
  if (faulted) return { ...base, phase: "fault" };
  if (cell.interlock) return { ...base, phase: "locked" };
  if (activeWorkers.some((w) => w.state === "stopping")) return { ...base, phase: "stopping" };
  if (activeWorkers.length > 0) return { ...base, phase: "running" };
  if (list.length === 0 || missing.length > 0) return { ...base, phase: "nothingToRun" };
  if (problems.length > 0) return { ...base, phase: "notSetUp" };
  if (offline.length > 0) return { ...base, phase: "notConnected" };
  if (homing) return { ...base, phase: "homing" };
  if (unhomed.length > 0) return { ...base, phase: "needsHome" };
  return { ...base, phase: "ready" };
}

/** The Vision jobs (or product roles) a program looks with: the first argument of each `detect`. */
export function detectNames(source: string): string[] {
  const names: string[] = [];
  for (const raw of source.split("\n")) {
    const line = raw.trimStart();
    if (line.startsWith(";") || line.startsWith("//")) continue;
    for (const m of line.matchAll(/\bdetect\s*\(\s*(["'])(.*?)\1/g)) {
      if (!names.includes(m[2])) names.push(m[2]);
    }
  }
  return names;
}

/** `assert(#Checked == 1 OR #robot0.Simulated == 1, …)`: the robot a program guards this way. */
const CHECK_GUARD = /assert\s*\(\s*#Checked\s*==\s*1\s+OR\s+#(\w+)\.Simulated\s*==\s*1/i;

/** What Run's programs need that is not set up yet, each once, in the order found. */
export function setupProblems(input: {
  /** The source of each program Run starts, in order. */
  sources: string[];
  jobs: Pick<VisionJob, "id" | "name" | "camera">[];
  product: OperatorProduct | null;
  vars: Record<string, VarEntry>;
  devices: DeviceInfo[];
}): SetupProblem[] {
  const problems: SetupProblem[] = [];
  const add = (p: SetupProblem) => {
    if (!problems.some((q) => JSON.stringify(q) === JSON.stringify(p))) problems.push(p);
  };
  for (const source of input.sources) {
    for (const name of detectNames(source)) {
      // A product names the job of a role; otherwise the name is the job's own.
      const role = input.product?.jobs.find((j) => j.role === name);
      const job = role ? input.jobs.find((j) => j.id === role.job) : input.jobs.find((j) => j.name === name);
      if (job && !job.camera) add({ kind: "noCamera", job: job.name });
    }
    const guard = CHECK_GUARD.exec(source);
    if (guard) {
      const device = input.devices.find((d) => d.config.id === guard[1]);
      if (device && device.config.link.type !== "simulated") {
        // The program may set it itself (older templates wrote `#Checked = 0` above the guard).
        const head = source.slice(0, guard.index);
        const set = [...head.matchAll(/^\s*#Checked\s*=\s*(-?\d+(?:\.\d+)?)\s*(?:;.*)?$/gim)].pop();
        const entry = input.vars.Checked ?? Object.values(input.vars).find((v) => v.name.toLowerCase() === "checked");
        const value = set ? Number(set[1]) : entry?.value.type === "number" ? entry.value.value : entry?.value.type === "bool" ? Number(entry.value.value) : 0;
        if (value !== 1) add({ kind: "notChecked", robot: device.config.name });
      }
    }
  }
  return problems;
}

/** The program of the list whose latest run ended on an error most recently, if any. */
function lastFailure(list: ProgramMeta[], workers: Record<ProgramId, WorkerInfo>): OperatorView["failure"] {
  let found: { program: ProgramMeta; worker: WorkerInfo } | null = null;
  for (const program of list) {
    const worker = workers[program.id];
    if (worker?.state !== "failed") continue;
    if (!found || (worker.finishedAt ?? 0) > (found.worker.finishedAt ?? 0)) found = { program, worker };
  }
  if (!found) return null;
  const { program, worker } = found;
  return { program, line: worker.error?.line ?? worker.line, message: worker.error?.message ?? "" };
}

/** A variable's value as the operator reads it: numbers grouped, units appended. */
export function showValue(value: VarValue | undefined, unit: string, locale: string): string {
  if (!value || value.type === "null") return "—";
  let text: string;
  switch (value.type) {
    case "number":
      text = new Intl.NumberFormat(locale, { maximumFractionDigits: 3 }).format(value.value);
      break;
    case "bool":
      text = value.value ? "✓" : "✗";
      break;
    case "text":
      text = value.value;
      break;
    default:
      text = "…";
  }
  return unit ? `${text} ${unit}` : text;
}

/** Elapsed time as h:mm:ss (or m:ss under an hour). */
export function elapsed(ms: number): string {
  const total = Math.max(0, Math.floor(ms / 1000));
  const h = Math.floor(total / 3600);
  const m = Math.floor((total % 3600) / 60);
  const s = total % 60;
  const two = (n: number) => String(n).padStart(2, "0");
  return h > 0 ? `${h}:${two(m)}:${two(s)}` : `${m}:${two(s)}`;
}

/** Why the operator may not give `input` this value (the core refuses it too); null: fine. */
export function inputProblem(input: OperatorInput, value: number): "range" | "step" | null {
  if (!Number.isFinite(value) || value < input.min || value > input.max) return "range";
  if (input.step !== null) {
    const steps = (value - input.min) / input.step;
    if (Math.abs(steps - Math.round(steps)) > 1e-6) return "step";
  }
  return null;
}

/** Digits after the point of a number as written ("0.25" → 2). */
function decimalsOf(n: number): number {
  const text = String(n);
  const point = text.indexOf(".");
  return point < 0 || text.includes("e") ? 0 : text.length - point - 1;
}

/** What − and + change a value by: the input's step, else a round number near a twentieth of its range. */
export function nudgeStep(input: OperatorInput): number {
  if (input.step !== null && input.step > 0) return input.step;
  const raw = (input.max - input.min) / 20;
  if (!Number.isFinite(raw) || raw <= 0) return 1;
  const scale = 10 ** Math.floor(Math.log10(raw));
  const lead = raw / scale;
  return (lead < 1.5 ? 1 : lead < 3.5 ? 2 : lead < 7.5 ? 5 : 10) * scale;
}

/**
 * The typed text after − (`dir` −1) or + (1): one step from what is typed, kept on the input's
 * steps and in its range. An empty or unreadable field starts at the low end (+) or the high end (−).
 */
export function nudgeInput(input: OperatorInput, text: string, dir: 1 | -1): string {
  const step = nudgeStep(input);
  const typed = Number(text.replace(",", "."));
  const from = text.trim() !== "" && Number.isFinite(typed) ? typed : dir > 0 ? input.min - step : input.max + step;
  let next = from + dir * step;
  if (input.step !== null && input.step > 0) next = input.min + Math.round((next - input.min) / input.step) * input.step;
  next = Math.min(input.max, Math.max(input.min, next));
  const decimals = Math.min(10, Math.max(decimalsOf(step), decimalsOf(input.min)));
  return String(Number(next.toFixed(decimals)));
}
