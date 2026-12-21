import type { TaskScene } from "../../workspace/tasks";

export const chapters = ["motion", "code", "vision", "production", "operations"] as const;
export type Chapter = typeof chapters[number];

// The author chooses evidence, panel shortcuts and a replay for each skill.
// IDs belong to saved progress and translations, never to the evaluation logic.
function lesson<K extends string, C extends string>(id: number, skill: K, chapter: Chapter, minutes: number,
  panels: [string, ...string[]], scene: TaskScene, checks: [C, C, C]) {
  return { id, skill, chapter, minutes, panels, scene, checks };
}

export const course = [
  lesson(1, "tour", "motion", 4, ["workspace"], "cell", ["workspace", "table", "pockets"]),
  lesson(2, "wrist", "motion", 5, ["control"], "tool", ["home", "turned", "returned"]),
  lesson(3, "position", "motion", 7, ["control"], "tool", ["x", "y", "zw"]),
  lesson(4, "vacuum", "motion", 4, ["control"], "tool", ["clearance", "tool", "released"]),
  lesson(5, "points", "code", 10, ["control"], "transfer", ["safe", "pick", "place"]),
  lesson(6, "fixed", "code", 9, ["program", "control"], "transfer", ["points", "fixedProgram", "dry"]),
  lesson(7, "region", "vision", 7, ["vision"], "tray", ["image", "region", "output"]),
  lesson(8, "scale", "vision", 8, ["vision"], "tray", ["calibration", "baseline", "verify"]),
  lesson(9, "model", "vision", 9, ["vision"], "tray", ["parts", "sample", "classified"]),
  lesson(10, "batch", "production", 6, ["workspace", "control"], "transfer", ["idle", "current", "success"]),
  lesson(11, "feed", "production", 6, ["program", "vision", "workspace", "control"], "tray", ["feedProgram", "prepared", "settled"]),
  lesson(12, "matrix", "production", 8, ["variables", "workspace", "control"], "transfer", ["matrix", "secondRow", "six"]),
  lesson(13, "recovery", "operations", 12, ["production"], "tray", ["gripFaults", "visionFaults", "supplyFaults"]),
  lesson(14, "operator", "operations", 8, ["production", "control"], "transfer", ["setup", "current", "journal"]),
  lesson(15, "review", "operations", 6, ["workspace"], "cell", ["installation", "protection", "trial"]),
];
export type Lesson = typeof course[number];
export type Skill = Lesson["skill"];
export type Criterion = Lesson["checks"][number];
export const lessons = course.map(item => item.id);
export const byId = (id: number): Lesson => {
  const item = course.find(row => row.id === id);
  if (!item) throw new Error("Unknown lesson " + id);
  return item;
};
export const isBatch = (skill: Skill) => skill === "batch" || skill === "matrix" || skill === "operator";

export const incidents = ["miss", "stopped", "wrong", "overlap", "drift", "empty", "full"] as const;
export type Incident = typeof incidents[number];

export function evaluate<C extends string>(checks: readonly C[], evidence: Record<C, boolean>) {
  return checks.map(key => evidence[key] === true);
}

export function shuffle<T>(values: readonly T[], random = Math.random) {
  const result = [...values];
  for (let i = result.length - 1; i > 0; i--) {
    const j = Math.floor(random() * (i + 1));
    [result[i], result[j]] = [result[j], result[i]];
  }
  return result;
}
