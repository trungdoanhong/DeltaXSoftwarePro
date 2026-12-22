// An arm's pose as the app reads it, in one place for the whole interface (the control panel,
// the 3D view and its trail, the mock). The same rules as the core's (`deltax_protocol::arm`
// and the robot family's tool): `fixtures/arm/poses.json` is written by the core's tests and
// checked against this file (`armPose.test.ts`).
//
// - A turn W U V (degrees) is R = Rz(V) · Ry(U) · Rx(W), the way the robot turns its tool.
// - The tool's tip is a point in the flange's frame: X Y across, Z along the tool's axis.
// - The robot reports and moves its flange; with a tool set the app reads and moves the tip,
//   at the flange plus R times the tip. The turn is the same for both.
// OWNER: lead.
import type { Axis, NamedTool, WorkFrame } from "./types";

export type Vec3 = [number, number, number];
/** A turn as a matrix, by rows: `m[row][column]`. */
export type M3 = [Vec3, Vec3, Vec3];
/** A tool's tip in the flange's frame, mm (`x y` across, `z` along the tool). */
export type ToolTip = Vec3;

/** A pose: X Y Z (mm) and, when known, the turn W U V (degrees). */
export interface ArmPose {
  x: number;
  y: number;
  z: number;
  w?: number | null;
  u?: number | null;
  v?: number | null;
}

const RAD = Math.PI / 180;

/** Three decimals, as the robot and the core give them, and never −0. */
export const round3 = (n: number) => Math.round(n * 1000) / 1000 || 0;

/** The turn W U V as a matrix: R = Rz(v) · Ry(u) · Rx(w). */
export function turnMatrix([w, u, v]: readonly number[]): M3 {
  const [sw, cw] = [Math.sin(w * RAD), Math.cos(w * RAD)];
  const [su, cu] = [Math.sin(u * RAD), Math.cos(u * RAD)];
  const [sv, cv] = [Math.sin(v * RAD), Math.cos(v * RAD)];
  return [
    [cv * cu, cv * su * sw - sv * cw, cv * su * cw + sv * sw],
    [sv * cu, sv * su * sw + cv * cw, sv * su * cw - cv * sw],
    [-su, cu * sw, cu * cw],
  ];
}

/** The turn W U V (degrees) of a matrix; at U = ±90° the share of W and V is the core's. */
export function turnOf(m: M3): Vec3 {
  const u = Math.asin(Math.max(-1, Math.min(1, -m[2][0])));
  const w = Math.atan2(m[2][1], m[2][2]);
  const v = Math.atan2(m[1][0], m[0][0]);
  return [w / RAD, u / RAD, v / RAD];
}

export function times(a: M3, b: M3): M3 {
  return a.map((row) => [0, 1, 2].map((j) => row[0] * b[0][j] + row[1] * b[1][j] + row[2] * b[2][j])) as M3;
}

export function turned(m: M3, p: readonly number[]): Vec3 {
  return m.map((row) => row[0] * p[0] + row[1] * p[1] + row[2] * p[2]) as Vec3;
}

/** The turn of a pose, or null when it is not known. */
export function turnOfPose(p: ArmPose): Vec3 | null {
  return p.w != null && p.u != null && p.v != null ? [p.w, p.u, p.v] : null;
}

/** The tool tip of a robot's options, or null when none is set (the tip is the flange). */
export function toolTipOf(length: number | null | undefined, offset: readonly number[] | null | undefined): ToolTip | null {
  const tip: ToolTip = [offset?.[0] ?? 0, offset?.[1] ?? 0, length ?? 0];
  return tip.every((v) => Math.abs(v) < 1e-9) ? null : tip;
}

/** `p` moved by the tool `tip` turned with it: `sign` +1 from the flange to the tip, −1 back.
 * A pose without its turn stays where it is. */
function along<P extends ArmPose>(p: P, tip: ToolTip | null, sign: 1 | -1): P {
  const turn = turnOfPose(p);
  if (!tip || !turn) return p;
  const d = turned(turnMatrix(turn), tip);
  return { ...p, x: round3(p.x + sign * d[0]), y: round3(p.y + sign * d[1]), z: round3(p.z + sign * d[2]) };
}

/** Where the tool's tip is with the flange at `flange`. */
export function tipAt<P extends ArmPose>(flange: P, tip: ToolTip | null): P {
  return along(flange, tip, 1);
}

/** Where the flange is with the tool's tip at `at`. */
export function flangeAt<P extends ArmPose>(at: P, tip: ToolTip | null): P {
  return along(at, tip, -1);
}

/**
 * A pose of the old tool's tip as the same flange's new tool tip: a taught point kept for a
 * new tool, so the arm still goes where it went. Null for a pose without its turn.
 */
export function forTool<P extends ArmPose>(p: P, from: ToolTip | null, to: ToolTip | null): P | null {
  if (!turnOfPose(p)) return null;
  return tipAt(flangeAt(p, from), to);
}

/**
 * The pose a step in the tool's own frame ends at, from the tip at `p`: along the tool's X Y Z
 * by `step` mm, or about them (W U V) by `step` degrees with the tip kept. Null without the turn.
 */
export function toolStep<P extends ArmPose>(p: P, axis: Axis, step: number): P | null {
  return frameStep(p, axis, step);
}

export function workStep<P extends ArmPose>(p: P, frame: WorkFrame, axis: Axis, step: number): P | null {
  const basis = frameAxes(frame);
  return basis && frameStep(p, axis, step, basis);
}

/** A turn about the robot's axes through the current tool tip. */
export function robotTurnStep<P extends ArmPose>(p: P, axis: Axis, step: number): P | null {
  if (axis !== "w" && axis !== "u" && axis !== "v") return null;
  return frameStep(p, axis, step, turnMatrix([0, 0, 0]));
}

// Match the core's frame_step. Rotate at the TCP in base coordinates so a
// singular Euler representation of the work frame cannot affect the step.
function frameStep<P extends ArmPose>(p: P, axis: Axis, step: number, basis?: M3): P | null {
  const turn = turnOfPose(p);
  if (!turn) return null;
  const r = turnMatrix(turn);
  const axes = basis ?? r;
  const index = axis === "x" || axis === "w" ? 0 : axis === "y" || axis === "u" ? 1 : 2;
  if (axis === "x" || axis === "y" || axis === "z") {
    return { ...p, x: round3(p.x + axes[0][index] * step), y: round3(p.y + axes[1][index] * step), z: round3(p.z + axes[2][index] * step) };
  }
  const about: Vec3 = [0, 0, 0];
  about[index] = step;
  const delta = times(times(axes, turnMatrix(about)), transposed(axes));
  const [w, u, v] = turnOf(times(delta, r));
  return { ...p, w: round3(w), u: round3(u), v: round3(v) };
}

/** The tip of a named tool, or null for one at the flange. */
export function namedToolTip(tool: NamedTool): ToolTip | null {
  return toolTipOf(tool.length, tool.offset ?? null);
}

/** How far apart a frame's three points must be (mm), as the core asks. */
export const FRAME_MIN_SPAN = 10;

/**
 * A work frame's axes in the robot's coordinates, as the columns of a turn (X, Y, Z = X × Y),
 * or null when its points are too near each other or on one line (the core's `WorkFrame::axes`).
 */
export function frameAxes(frame: Pick<WorkFrame, "origin" | "xPoint" | "planePoint">): M3 | null {
  const sub = (a: readonly number[], b: readonly number[]): Vec3 => [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
  const cross = (a: Vec3, b: Vec3): Vec3 => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
  const norm = (a: Vec3) => Math.hypot(a[0], a[1], a[2]);
  const points = [frame.origin, frame.xPoint, frame.planePoint];
  if (points.some((p) => p.some((v) => !Number.isFinite(v)))) return null;
  const along = sub(frame.xPoint, frame.origin);
  if (norm(along) < FRAME_MIN_SPAN) return null;
  const x = along.map((v) => v / norm(along)) as Vec3;
  const up = cross(x, sub(frame.planePoint, frame.origin));
  if (norm(up) < FRAME_MIN_SPAN) return null;
  const z = up.map((v) => v / norm(up)) as Vec3;
  const y = cross(z, x);
  return [0, 1, 2].map((i) => [x[i], y[i], z[i]]) as M3;
}

function transposed(m: M3): M3 {
  return [0, 1, 2].map((i) => [m[0][i], m[1][i], m[2][i]]) as M3;
}

/**
 * A pose written in `frame` in the robot's coordinates: X Y Z from its origin along its axes,
 * the turn turned with it. Null for a frame that cannot be.
 */
export function fromFrame<P extends ArmPose>(p: P, frame: WorkFrame): P | null {
  const axes = frameAxes(frame);
  if (!axes) return null;
  const d = turned(axes, [p.x, p.y, p.z]);
  const out: P = { ...p, x: round3(frame.origin[0] + d[0]), y: round3(frame.origin[1] + d[1]), z: round3(frame.origin[2] + d[2]) };
  const turn = turnOfPose(p);
  if (turn) {
    const [w, u, v] = turnOf(times(axes, turnMatrix(turn)));
    Object.assign(out, { w: round3(w), u: round3(u), v: round3(v) });
  }
  return out;
}

/** A pose in the robot's coordinates written in `frame`. Null for a frame that cannot be. */
export function inFrame<P extends ArmPose>(p: P, frame: WorkFrame): P | null {
  const axes = frameAxes(frame);
  if (!axes) return null;
  const back = transposed(axes);
  const d = turned(back, [p.x - frame.origin[0], p.y - frame.origin[1], p.z - frame.origin[2]]);
  const out: P = { ...p, x: round3(d[0]), y: round3(d[1]), z: round3(d[2]) };
  const turn = turnOfPose(p);
  if (turn) {
    const [w, u, v] = turnOf(times(back, turnMatrix(turn)));
    Object.assign(out, { w: round3(w), u: round3(u), v: round3(v) });
  }
  return out;
}

/** A turn as a unit quaternion (w x y z), for the shortest way between two turns. */
export type Quat = [number, number, number, number];

/** The turn W U V as a unit quaternion: the same turn as `turnMatrix`. */
export function quatOf([w, u, v]: readonly number[]): Quat {
  const h = RAD / 2;
  const [sx, cx] = [Math.sin(w * h), Math.cos(w * h)];
  const [sy, cy] = [Math.sin(u * h), Math.cos(u * h)];
  const [sz, cz] = [Math.sin(v * h), Math.cos(v * h)];
  // qz · qy · qx
  return [
    cz * cy * cx + sz * sy * sx,
    cz * cy * sx - sz * sy * cx,
    cz * sy * cx + sz * cy * sx,
    sz * cy * cx - cz * sy * sx,
  ];
}

/** `p` turned by the unit quaternion `q`. */
export function turnedBy(q: Quat, p: readonly number[]): Vec3 {
  const [w, x, y, z] = q;
  // t = 2 (q × p); p' = p + w t + q × t
  const t: Vec3 = [2 * (y * p[2] - z * p[1]), 2 * (z * p[0] - x * p[2]), 2 * (x * p[1] - y * p[0])];
  return [
    p[0] + w * t[0] + (y * t[2] - z * t[1]),
    p[1] + w * t[1] + (z * t[0] - x * t[2]),
    p[2] + w * t[2] + (x * t[1] - y * t[0]),
  ];
}
