// Mouse control of the workspace view, the pure part: where a click lands in robot
// millimetres, what it snaps to, and the target it makes. A click only places a target;
// the robot moves when the operator confirms it. OWNER: ui-core.
import type { Workspace } from "../../api/types";
import type { TaughtPoint } from "../control/points";
import { inside, type Box } from "../../api/geometry";

export type View = "top" | "side";

export interface Xyz {
  x: number;
  y: number;
  z: number;
}

/** A target placed with the mouse. */
export interface Target extends Xyz {
  /** The taught point it snapped to, if any. */
  point: string | null;
}

/** How close (drawing units) the pointer must be to a point to snap to it. */
export const SNAP_PX = 8;

export interface SnapOptions {
  view: View;
  box: Box;
  points: TaughtPoint[];
  /** Grid (mm) the free position is rounded to: the jog step. */
  step: number;
  /** Shift: keep only the larger move away from `from`, along one axis of the view. */
  lockAxis: boolean;
  /** Alt: no snapping to points or the centre, the grid only. */
  free: boolean;
  /** Where the line starts: the robot, else the current target. */
  from: Xyz | null;
}

/** The two coordinates a view shows: X–Y from above, X–Z from the side. */
export function viewOf(view: View, p: Xyz): [number, number] {
  return view === "top" ? [p.x, p.y] : [p.x, p.z];
}

function roundTo(value: number, step: number): number {
  if (!(step > 0)) return Math.round(value * 1000) / 1000;
  const rounded = Math.round(value / step) * step;
  // Clean decimals of steps like 0.1, and no "-0".
  const clean = Math.round(rounded * 1000) / 1000;
  return Object.is(clean, -0) ? 0 : clean;
}

/**
 * The view coordinates (mm) a pointer at drawing point `px, py` stands for, and the taught
 * point it snapped to. Snaps to a taught point or the centre within SNAP_PX, else to the
 * step grid; Shift keeps the move along one axis.
 */
export function snapPointer(px: number, py: number, o: SnapOptions): { h: number; v: number; point: string | null } {
  if (!o.free) {
    let best: { d: number; point: TaughtPoint } | null = null;
    for (const p of o.points) {
      const [ph, pv] = viewOf(o.view, p.point);
      const [qx, qy] = o.box.at(ph, pv);
      const d = Math.hypot(qx - px, qy - py);
      if (d <= SNAP_PX && (!best || d < best.d)) best = { d, point: p };
    }
    if (best) {
      const [h, v] = viewOf(o.view, best.point.point);
      return { h, v, point: best.point.name };
    }
  }
  let [h, v] = o.box.from(px, py);
  if (!o.free && o.view === "top") {
    const [cx, cy] = o.box.at(0, 0);
    if (Math.hypot(cx - px, cy - py) <= SNAP_PX) return { h: 0, v: 0, point: null };
  }
  h = roundTo(h, o.step);
  v = roundTo(v, o.step);
  if (o.lockAxis && o.from) {
    const [fh, fv] = viewOf(o.view, o.from);
    if (Math.abs(h - fh) >= Math.abs(v - fv)) v = fv;
    else h = fh;
  }
  return { h, v, point: null };
}

/** The target a click in `view` makes: the view's two axes, the third kept from `base`. */
export function targetFrom(view: View, h: number, v: number, base: Xyz, point: string | null): Target {
  return view === "top" ? { x: h, y: v, z: base.z, point } : { x: h, y: base.y, z: v, point };
}

/** Wheel over the view: Z of the target one step up (+1) or down (−1). */
export function nudgeZ(target: Target, direction: number, step: number): Target {
  return { ...target, z: roundTo(target.z + Math.sign(direction) * step, step), point: null };
}

/** Straight-line distance (mm) and a time estimate (s) at `feed` mm/s, capped by the limit. */
export function travel(from: Xyz | null, to: Xyz, feed: number, limit: number | null): { mm: number; s: number } | null {
  if (!from) return null;
  const mm = Math.hypot(to.x - from.x, to.y - from.y, to.z - from.z);
  const speed = Math.min(feed, limit ?? Infinity);
  return { mm, s: speed > 0 ? mm / speed : Infinity };
}

/** Whether the target is inside the reach moves are checked against. */
export function reachable(ws: Workspace, target: Xyz): boolean {
  return inside(ws, target.x, target.y, target.z);
}

/** The program line that moves to the target (3 decimals at most). */
export function targetLine(target: Xyz): string {
  const n = (value: number) => String(Math.round(value * 1000) / 1000);
  return `G01 X${n(target.x)} Y${n(target.y)} Z${n(target.z)}`;
}
