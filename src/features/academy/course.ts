import type { AppState } from "../../store/app";
import { startList } from "../../api/programState";
import type { DeviceInfo, VarEntry } from "../../api/types";
import { runKey, type TaskFact } from "../../workspace/tasks";
import { readFeederTray } from "../templates/feeder";

// The first panel is the landing tab. Other entries are shortcuts for this task.
export const course = [
  { panels: ["workspace"] },
  { panels: ["control"] },
  { panels: ["control"] },
  { panels: ["control"] },
  { panels: ["control"] },
  { panels: ["program", "control"] },
  { panels: ["vision"] },
  { panels: ["vision"] },
  { panels: ["vision"] },
  { panels: ["workspace", "control"] },
  { panels: ["program", "vision", "workspace", "control"] },
  { panels: ["variables", "workspace", "control"] },
  { panels: ["production"] },
  { panels: ["production", "control"] },
  { panels: ["workspace"] },
] as const;
export const lessons = course.map((_, i) => i + 1);

export function readProgress(raw: string | null) {
  try {
    const data = JSON.parse(raw || "{}");
    return { step: lessons.includes(data.step ?? data.current) ? Number(data.step ?? data.current) : 1,
      done: lessons.filter(i => Array.isArray(data.done) && data.done.includes(i)) };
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
export const faults = ["miss", "empty", "full"];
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
  const success = finished && total > 0 && made === total && picked === total && released === total;
  return { main, current, picked, released, placed, total, finished, success, tray };
}

export function evaluateLesson(step: number, app: AppState, device: DeviceInfo,
  facts: Partial<Record<TaskFact, string>>, checks: string[], active?: string, batch = batchState(app, facts, step === 14)) {
  const { vars, workers } = app;
  const robot = device.state.robot;
  const home = robot?.homed === "homed" && !robot.stopped && robot.positionTrusted;
  const p = robot?.position;
  const { current, success, tray, placed } = batch;
  const saved = taught.map(point => atPoint(vars[point[0]], point));
  const prepared = !!facts.created && workers[facts.created]?.state === "completed" && facts.running === runKey(workers[facts.created]);
  const detected = Number(facts.detected) > 0;
  const all = (names: string[]) => names.every(name => checks.includes(name));
  switch (step) {
    case 1: return [active === "workspace" || !!facts.workspace, checks.includes("view"), !!tray && checks.includes("tray")];
    case 2: return [home, !!facts.turned, home && !!facts.turned && facts.jog === "w-" && p?.w === 0];
    case 3: return [home && p?.x === 20, home && p?.y === -10, home && p?.z === -672 && p?.w === 30];
    case 4: return [home && !!p && p.z >= -672, !!facts.tool, home && !!facts.tool && !robot.endEffector?.on];
    case 5: return saved;
    case 6: return [saved.every(Boolean), !!facts.created && !!app.programs[facts.created], !!facts.created && facts.dry === facts.created];
    case 7: return [!!facts.image, !!facts.region, !!facts.output && detected];
    case 8: return [!!facts.calibration, Math.abs(Number(facts.calibration) - 0.25) < 0.005, checks.includes("scale")];
    case 9: return [!!facts.parts, facts.sample === "yes", !!facts.output && detected];
    case 10: return [home && !robot.endEffector?.on, current, success];
    case 11: return [!!facts.created && !!app.programs[facts.created], !!prepared, !!prepared && facts.output === "yes" && facts.detected === "3"];
    case 12: return [tray?.rows === 2 && tray.columns === 3 && tray.pitch === 48, current && placed >= 4, success && placed === 6];
    case 13: return faults.map(k => checks.includes(k));
    case 14: return [!!facts.setup, current, success && checks.includes("journal")];
    case 15: return [all(topics.slice(0, 2)), all(topics.slice(2, 4)), all(topics)];
    default: return [false, false, false];
  }
}
