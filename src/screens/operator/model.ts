// What the operator screen shows and offers, worked out from the core's state alone: the
// phase of the cell, the one next step, and why Run is not offered yet. Pure, so it is tested
// without a screen. OWNER: ui-operator.

import type {
  CellState,
  DeviceId,
  DeviceInfo,
  OperatorInput,
  OperatorProduct,
  OperatorSetup,
  ProgramId,
  ProgramMeta,
  VarValue,
  WorkerInfo,
  WorkerState,
} from "../../api/types";

const ACTIVE: WorkerState[] = [
  "validating",
  "running",
  "waitingForDevice",
  "waitingForTimer",
  "waitingForCondition",
  "stopping",
];

export const isActive = (state: WorkerState | undefined) => ACTIVE.includes(state ?? "idle");

/**
 * - `fault`: the cell stopped on a fault; the recovery steps show.
 * - `stopping`: Stop was pressed, programs are ending.
 * - `running`: the product's programs run.
 * - `notConnected`: a device the programs need is not connected.
 * - `needsHome`: a robot they use must be homed first (when the safety settings ask for it).
 * - `nothingToRun`: the engineer has not chosen programs yet.
 * - `ready`: Run starts the cell.
 */
export type Phase = "fault" | "stopping" | "running" | "notConnected" | "needsHome" | "nothingToRun" | "ready";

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
}

export interface ViewInput {
  setup: OperatorSetup | null;
  cell: CellState;
  devices: DeviceInfo[];
  programs: Record<ProgramId, ProgramMeta>;
  workers: Record<ProgramId, WorkerInfo>;
  /** `settings.safety.requireHome`: motion waits for Home. */
  requireHome: boolean;
}

/** The programs Run starts: the chosen product's, else the project's start list. */
export function runList(
  setup: OperatorSetup | null,
  programs: Record<ProgramId, ProgramMeta>,
): { list: ProgramMeta[]; product: OperatorProduct | null; missing: string[] } {
  const product = setup?.products.find((p) => p.id === setup.product) ?? null;
  if (!product) {
    const list = Object.values(programs)
      .filter((p) => p.startOrder != null)
      .sort((a, b) => (a.startOrder ?? 0) - (b.startOrder ?? 0));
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
  const unhomed = [...used]
    .map((id) => byId.get(id))
    .filter(
      (d): d is DeviceInfo =>
        d !== undefined &&
        d.connection === "connected" &&
        d.state.robot !== null &&
        (d.state.robot.homed !== "homed" || d.state.robot.stopped),
    );

  const states = list.map((p) => workers[p.id]);
  const activeWorkers = states.filter((w): w is WorkerInfo => w !== undefined && isActive(w.state));
  const startedAt = activeWorkers.reduce<number | null>(
    (first, w) => (w.startedAt !== null && (first === null || w.startedAt < first) ? w.startedAt : first),
    null,
  );
  const failure = activeWorkers.length > 0 ? null : lastFailure(list, workers);
  const base = { list, product, offline, unhomed, startedAt, missing, failure };

  const faulted =
    cell.mode === "faulted" || (cell.mode === "recovering" && (cell.fault !== null || cell.quarantined.length > 0));
  if (faulted) return { ...base, phase: "fault" };
  if (activeWorkers.some((w) => w.state === "stopping")) return { ...base, phase: "stopping" };
  if (activeWorkers.length > 0) return { ...base, phase: "running" };
  if (list.length === 0 || missing.length > 0) return { ...base, phase: "nothingToRun" };
  if (offline.length > 0) return { ...base, phase: "notConnected" };
  if (requireHome && unhomed.length > 0) return { ...base, phase: "needsHome" };
  return { ...base, phase: "ready" };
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
