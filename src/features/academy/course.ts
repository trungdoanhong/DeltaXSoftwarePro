import type { AppState } from "../../store/app";
import { startList } from "../../api/programState";
import type { DeviceInfo, VarEntry } from "../../api/types";
import { runKey, type TaskFact } from "../../workspace/tasks";
import { readFeederTray } from "../templates/feeder";

import { byId, evaluate, lessons, type Criterion } from "./curriculum";
import { inspectionKey } from "./inspection";
export { course, lessons } from "./curriculum";

export function readProgress(raw: string | null, ids: readonly number[] = lessons) {
  try {
    const data = JSON.parse(raw || "{}");
    return { step: ids.includes(data.step ?? data.current) ? Number(data.step ?? data.current) : 1,
      done: ids.filter(i => Array.isArray(data.done) && data.done.includes(i)) };
  } catch { return { step: 1, done: [] as number[] }; }
}

export const taught = [
  ["Safe", 0, -10, -672], ["Pick", 0, -10, -702], ["Place", -48, -116, -702],
] as const;

export function atPoint(entry: VarEntry | undefined, [, x, y, z]: typeof taught[number]) {
  if (!entry?.persistent || entry.value.type !== "point3") return false;
  const p = entry.value.value;
  return Math.hypot(p.x - x, p.y - y, p.z - z) < 0.1;
}

export function fixedSource(robot: string, guard: string) {
  return [
    `assert(#${robot}.Simulated == 1, "${guard}")`,
    "practiceFeed()", "delay(500)", "G90",
    "G01 X[#Safe.X] Y[#Safe.Y] Z[#Safe.Z] W0 F[#Speed]",
    "G01 X[#Pick.X] Y[#Pick.Y]", "G01 Z[#Pick.Z]", "M03 D0 W1", "delay(300)",
    "G01 Z[#Safe.Z]", "G01 X[#Place.X] Y[#Place.Y]", "G01 Z[#Place.Z]", "M05 D0",
    "delay(300)", "G01 Z[#Safe.Z]", "",
  ].join("\n");
}

export function feedSource(robot: string, guard: string) {
  return [`assert(#${robot}.Simulated == 1, "${guard}")`, "practiceFeed()", "delay(500)",
    'detect("Practice", "Parts")', ""].join("\n");
}

export const topics = ["station", "calibration", "gripCheck", "protection", "trial"];
export const numeric = (entry?: VarEntry) => entry?.value.type === "number" ? entry.value.value : NaN;

// Count only a run observed during this attempt. Made is retained by the project
// between batches, so cap the display by the current pickup and release deltas.
export function batchState(app: AppState, facts: Partial<Record<TaskFact, string>>, operator: boolean) {
  const { vars, programs, workers } = app;
  const starts = startList(Object.values(programs));
  const main = starts.length === 1 ? starts[0].id : undefined;
  const worker = main && workers[main];
  const current = !!worker && (operator ? facts.operator : facts.running) === runKey(worker);
  const delta = (name: string, base: string) => current ? Math.max(0, numeric(vars[name]) - numeric(vars[base]) || 0) : 0;
  const picked = delta("Practice.Taken", "StartTaken");
  const released = delta("Practice.PutDown", "StartPlaced");
  const made = numeric(vars.Made);
  const tray = readFeederTray(vars.Tray?.value);
  const total = tray ? tray.rows * tray.columns : 0;
  const placed = Math.max(0, Math.min(made || 0, picked, released, total));
  const finished = current && worker.state === "completed";
  const countsOK = finished && total > 0 && made === total && picked === total && released === total;
  const key = finished && tray ? inspectionKey(runKey(worker), tray) : undefined;
  const success = countsOK && !!key && facts.inspected === key;
  return { main, current, picked, released, placed, total, finished, success, tray, countsOK, key };
}

export function assessExam(batch: ReturnType<typeof batchState>, facts: Partial<Record<TaskFact, string>>) {
  const { main, tray } = batch;
  const grid = tray?.rows === 2 && tray.columns === 3 && tray.pitch === 48 && tray.offset === 0;
  const vision = !!facts.region && !!facts.output && facts.detected === "3";
  const assembled = !!main && main === facts.created;
  const dry = assembled && facts.dry === main;
  const ready = grid && vision && dry;
  const qualified = batch.current && facts.running === facts.qualified;
  const pass = ready && qualified && batch.success;
  const done = [vision, grid, assembled, dry, pass];
  return { ready, qualified, pass, done, score: done.filter(Boolean).length * 20 };
}

export function evaluateLesson(step: number, app: AppState, device: DeviceInfo,
  facts: Partial<Record<TaskFact, string>>, checks: string[], active?: string, batch = batchState(app, facts, byId(step).skill === "operator")) {
  const { vars, workers } = app;
  const robot = device.state.robot;
  const home = robot?.homed === "homed" && !robot.stopped && robot.positionTrusted;
  const p = robot?.position;
  const { current, success, tray, placed } = batch;
  const saved = taught.map(point => atPoint(vars[point[0]], point));
  const prepared = !!facts.created && workers[facts.created]?.state === "completed" && facts.running === runKey(workers[facts.created]);
  const detected = Number(facts.detected) > 0;
  const all = (names: string[]) => names.every(name => checks.includes(name));
  const created = !!facts.created && !!app.programs[facts.created];
  const output = !!facts.output && detected;
  const evidence: Record<Criterion, boolean> = {
    workspace: active === "workspace" || !!facts.workspace,
    table: !!facts.table, pockets: !!tray && checks.includes("pockets"),
    home: !!home, turned: !!facts.turned, returned: !!home && !!facts.turned && facts.jog === "w-" && p?.w === 0,
    x: !!home && p?.x === 20, y: !!home && p?.y === -10, zw: !!home && p?.z === -672 && p?.w === 30,
    clearance: !!home && !!p && p.z >= -672, tool: !!facts.tool, released: !!home && !!facts.tool && !robot?.endEffector?.on,
    safe: saved[0], pick: saved[1], place: saved[2], points: saved.every(Boolean),
    fixedProgram: created && !!facts.assembled, dry: created && facts.dry === facts.created,
    image: !!facts.image, region: !!facts.region, output,
    calibration: !!facts.calibration && Math.abs(Number(facts.calibration) - 0.25) < 0.005,
    baseline: checks.includes("baseline"), verify: checks.includes("verify"),
    parts: !!facts.parts, sample: facts.sample === "yes", classified: output && checks.includes("classified"),
    idle: !!home && !robot?.endEffector?.on, current, success,
    feedProgram: created && !!facts.assembled, prepared: !!prepared,
    settled: !!prepared && facts.output === "yes" && facts.detected === "3",
    matrix: tray?.rows === 2 && tray.columns === 3 && tray.pitch === 48 && tray.offset === 0,
    secondRow: current && placed >= 4, six: success && placed === 6,
    gripFaults: all(["miss", "stopped"]), visionFaults: all(["wrong", "overlap", "drift"]), supplyFaults: all(["empty", "full"]),
    setup: !!facts.setup, journal: success && checks.includes("journal"),
    installation: all(topics.slice(0, 2)), protection: all(topics.slice(2, 4)), trial: all(topics) && checks.includes("limits"),
  };
  return evaluate(byId(step).checks, evidence);
}
