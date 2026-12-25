// May a robot go there? The core's check (`check_travel` and `check_reach` in
// crates/deltax-protocol/src/family/robot.rs), for the browser mock. `reach.json` holds the core's
// answers for each delta robot; sim.test.ts compares. OWNER: ui-core.
import { armAngles, platformAt } from "../../../../shared/robot3d/rig";
import type { Axis, Position, ProfileInfo, Workspace } from "../../types";

/** An arm may stand this far past its angle limits (degrees): the geometry is a model. */
const THETA_TOLERANCE = 0.25;
const EPS = 1e-6;

const beyond = (value: number, min: number, max: number) => Math.max(min - value, value - max, 0);

/**
 * Whether a move of the axes `moved` to `to` is accepted. A move that brings the robot closer to
 * where it may be never is refused: a robot that stands outside can be driven back.
 */
export function mayGo(profile: ProfileInfo, ws: Workspace | null, from: Position | null, to: Position, moved: readonly Axis[]): boolean {
  let relaxed = false;
  /** False: refused. `was`: how far outside it stands now; null when not known. */
  const passes = (out: number, was: number | null) => {
    if (out <= EPS) return true;
    if (was === null || out >= was) return false;
    relaxed = true;
    return true;
  };
  const cartesian = moved.some((axis) => axis === "x" || axis === "y" || axis === "z");
  if (ws) {
    const radius = (p: Position) => Math.max(0, Math.hypot(p.x, p.y) - ws.radius);
    if ((moved.includes("x") || moved.includes("y")) && !passes(radius(to), from && radius(from))) return false;
    const ranges = [["z", { min: ws.zMin, max: ws.zMax }], ["w", ws.w], ["u", ws.u], ["v", ws.v]] as const;
    for (const [axis, range] of ranges) {
      const value = to[axis];
      if (!range || value == null || !moved.includes(axis)) continue;
      const was = from?.[axis];
      if (!passes(beyond(value, range.min, range.max), was == null ? null : beyond(was, range.min, range.max))) return false;
    }
  }
  const g = profile.geometry;
  // Omitted axes stay where the robot stands: without knowing that, the arms are not checked.
  const known = from !== null || (["x", "y", "z"] as const).every((axis) => moved.includes(axis));
  if (!g || !cartesian || relaxed || !known) return true;
  const past = (p: Position) => {
    const angles = armAngles(g, platformAt(p, g.zOffset));
    if (!angles) return null;
    const [min, max] = [(g.thetaMin ?? -Infinity) - THETA_TOLERANCE, (g.thetaMax ?? Infinity) + THETA_TOLERANCE];
    return Math.max(...angles.map((angle) => beyond(angle, min, max)));
  };
  const out = past(to);
  if (out === null) return false;
  const was = from && past(from);
  return out === 0 || (was !== null && out < was);
}
