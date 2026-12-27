// Teaching the corners of a tray one after the other. Pure helpers. OWNER: ui-paths.
import type { Point3, RobotState } from "../../api/types";

export type Corner = "first" | "rowEnd" | "lastRow";
export const CORNERS: readonly Corner[] = ["first", "rowEnd", "lastRow"];

/** One row needs no last row, one column no end of the row. */
export function cornersNeeded(rows: number | null, columns: number | null): Corner[] {
  return CORNERS.filter((c) => !(c === "rowEnd" && columns === 1) && !(c === "lastRow" && rows === 1));
}

/** The corner to go to after the ones in `done`, or null when none is left. */
export function nextCorner(needed: readonly Corner[], done: ReadonlySet<Corner>): Corner | null {
  return needed.find((c) => !done.has(c)) ?? null;
}

/** Why the robot's position cannot be kept as a corner now: a text key, or null. */
export function positionBlock(robot: Pick<RobotState, "position" | "positionTrusted" | "moving"> | null | undefined): string | null {
  if (!robot) return "paths.tray.teach.connect";
  if (robot.moving) return "paths.tray.teach.moving";
  return robot.position && robot.positionTrusted ? null : "paths.tray.teach.home";
}

/** Closer than this is the same place: Here was pressed again before the robot moved on. */
const SAME_PLACE_MM = 0.5;

export function samePlace(a: Point3, b: Point3): boolean {
  return Math.hypot(a.x - b.x, a.y - b.y, a.z - b.z) < SAME_PLACE_MM;
}
