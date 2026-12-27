import type { AxisRange, RobotState } from "../../api/types";
import { hasCode } from "../../api/errors";
import { hasTurn, type TaughtPoint } from "./points";

export function nearLimit(limit: AxisRange, angle?: number) {
  if (angle == null) return false;
  const margin = (limit.max - limit.min) * 0.05;
  return angle <= limit.min + margin || angle >= limit.max - margin;
}

/** Joint 5 this near 0 (degrees): a straight wrist, as after Home, from which the arm refuses some straight moves. */
const STRAIGHT_WRIST = 10;

export function wristStraight(joints?: readonly number[] | null) {
  return joints?.length === 6 && Math.abs(joints[4]) < STRAIGHT_WRIST;
}

/** What to do about a move the robot refused because it cannot get there, when the arm's pose is why. */
export function refusedMove(error: unknown, robot?: Pick<RobotState, "joints"> | null) {
  return hasCode(error, "outOfWorkspace") && wristStraight(robot?.joints) ? "control.ready.straight" : null;
}

export function driveStatus(word?: number | null) {
  if (word == null) return "unknown";
  if (word & 8) return "fault";
  return (word & 0x6f) === 0x27 ? "enabled" : "inactive";
}

export function armWarning(robot: RobotState) {
  if (robot.drives?.estopPressed) return "estop";
  if (robot.drives?.fault) return "fault";
  if (robot.drives?.motionStop) return "paused";
  if (robot.stopped) return "stopped";
  if (robot.motorsEnabled === false) return "inactive";
  if (!robot.positionTrusted || robot.homed !== "homed") return "unverified";
  return null;
}

// Capture exact base coordinates in both the preview and the new program. Never
// omit a deleted target or silently use a previous orientation for a 3-axis point.
export const poseAxes = ["x", "y", "z", "w", "u", "v"] as const;

export function teachingSource(points: TaughtPoint[], order: string[], feed: number) {
  if (!order.length || !(feed >= 0.1 && feed <= 300)) return null;
  const byName = new Map(points.map(({ name, point }) => [name, point]));
  const lines = ["G90", "useFrame()"];
  for (const name of order) {
    const p = byName.get(name);
    if (!p || !hasTurn(p) || poseAxes.some(axis => !Number.isFinite(p[axis]))) return null;
    const words = poseAxes.map(axis => axis.toUpperCase() + Number(p[axis]?.toFixed(3)));
    lines.push(`G01 ${words.join(" ")} F${feed}`);
  }
  return lines.join("\n") + "\n";
}
