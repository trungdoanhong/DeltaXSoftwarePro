// The arithmetic of a phone tracked in space (roadmap stage 39), kept pure so it is tested
// alone: the phone's displacement and turn from a zero, the robot target it asks for, and
// which pictures teach a camera well. Lengths in mm, the sheet's frame (X right, Y up the
// sheet, Z out of the paper). OWNER: ui-phone.

import { inFrame, times, turned, turnMatrix, turnOf as wuvOf } from "../../api/armPose";
import type { FollowTarget, WorkFrame } from "../../api/types";

export { turnMatrix, wuvOf };

export type V3 = [number, number, number];
/** Rows: the camera's axes (x right in the picture, y down, z where it looks) in the sheet's frame. */
export type M3 = [V3, V3, V3];

/** How the printed sheet lies under the robot: its X turned this much about Z from the robot's X. */
export type SheetTurn = 0 | 90 | 180 | 270;

/** The robot moves this much per mm of the phone. */
export const SCALES = [1, 0.5, 0.25] as const;
/** The tip stays within this distance (mm, per axis) of where it was when the hold began. */
export const BOX_MM = 150;
/** No new pose for this long and the robot stops. */
export const STALE_MS = 300;

export const sub = (a: V3, b: V3): V3 => [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
export const length = (a: V3) => Math.hypot(a[0], a[1], a[2]);
const dot = (a: V3, b: V3) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];

/** A displacement in the sheet's frame, in the robot's frame. */
export function turnSheet(d: V3, turn: SheetTurn | M3): V3 {
  if (typeof turn !== "number") return turned(turn, d);
  switch (turn) {
    case 90:
      return [-d[1], d[0], d[2]];
    case 180:
      return [-d[0], -d[1], d[2]];
    case 270:
      return [d[1], -d[0], d[2]];
    default:
      return [d[0], d[1], d[2]];
  }
}

export interface Xyz {
  x: number;
  y: number;
  z: number;
}

/**
 * Where the tip goes: where it was when the hold began (`base`), plus the phone's move since
 * then (`phoneNow − phoneBase`), scaled and turned into the robot's frame, held within
 * ±`box` mm per axis. `held` says an axis was at the edge.
 */
export function phoneTarget(
  base: Xyz,
  phoneBase: V3,
  phoneNow: V3,
  scale: number,
  turn: SheetTurn | M3,
  box = BOX_MM,
): { target: Xyz; held: boolean } {
  const d = turnSheet(sub(phoneNow, phoneBase), turn).map((v) => v * scale) as V3;
  let held = false;
  const clamp = (v: number) => {
    if (v > box) {
      held = true;
      return box;
    }
    if (v < -box) {
      held = true;
      return -box;
    }
    return v;
  };
  return {
    target: { x: base.x + clamp(d[0]), y: base.y + clamp(d[1]), z: base.z + clamp(d[2]) },
    held,
  };
}

/**
 * The phone's turn from `zero` to `now`, as a rotation vector in the sheet's frame (degrees
 * about X, Y, Z; its length is the whole angle).
 */
export function turnFrom(zero: M3, now: M3): V3 {
  // Q = nowᵀ · zero takes the zero's axes onto the current ones, in the sheet's frame.
  const q = (r: number, c: number) => now[0][r] * zero[0][c] + now[1][r] * zero[1][c] + now[2][r] * zero[2][c];
  const trace = q(0, 0) + q(1, 1) + q(2, 2);
  const angle = Math.acos(Math.min(1, Math.max(-1, (trace - 1) / 2)));
  if (angle < 1e-6) return [0, 0, 0];
  const axis: V3 = [q(2, 1) - q(1, 2), q(0, 2) - q(2, 0), q(1, 0) - q(0, 1)];
  const n = length(axis);
  if (n < 1e-9) return [180, 0, 0];
  const deg = (angle * 180) / Math.PI;
  return [(axis[0] / n) * deg, (axis[1] / n) * deg, (axis[2] / n) * deg];
}

/** The tool turns at most this far (degrees) from its direction when the hold began. */
export const TURN_MAX_DEG = 60;

/** The rotation (rows) of a rotation vector in degrees. */
function rotationOf(k: V3): M3 {
  const deg = length(k);
  if (deg < 1e-9) return [[1, 0, 0], [0, 1, 0], [0, 0, 1]];
  const [x, y, z] = k.map((v) => v / deg);
  const a = (deg * Math.PI) / 180;
  const [s, c] = [Math.sin(a), Math.cos(a)];
  const t = 1 - c;
  return [
    [t * x * x + c, t * x * y - s * z, t * x * z + s * y],
    [t * x * y + s * z, t * y * y + c, t * y * z - s * x],
    [t * x * z - s * y, t * y * z + s * x, t * z * z + c],
  ];
}

/**
 * Which way the tool points: its direction when the hold began (`toolBase`, W U V), turned
 * as the phone has turned since then (one degree for one degree, about the robot's axes,
 * with the sheet's turn), at most `max` degrees. `held` says it was at the limit.
 */
export function phoneToolTurn(
  toolBase: V3,
  phoneBase: M3,
  phoneNow: M3,
  turn: SheetTurn | M3,
  max = TURN_MAX_DEG,
): { turn: V3; degrees: number; held: boolean } {
  let k = turnSheet(turnFrom(phoneBase, phoneNow), turn);
  const deg = length(k);
  const held = deg > max;
  if (held) k = k.map((v) => (v * max) / deg) as V3;
  return { turn: wuvOf(times(rotationOf(k), turnMatrix(toolBase))), degrees: Math.min(deg, max), held };
}

/** The angle (degrees) between two view directions. */
export function viewAngle(a: M3, b: M3): number {
  return (Math.acos(Math.min(1, Math.max(-1, dot(a[2], b[2])))) * 180) / Math.PI;
}

/** Pictures that teach a camera: this many, each from a side unlike the others. */
export const TEACH_NEED = 15;
const TEACH_TURN_DEG = 10;
const TEACH_MOVE_MM = 60;

/** Is a picture from `pose` unlike every one kept, enough to teach the camera something? */
export function teachesMore(kept: { position: V3; rotation: M3 }[], pose: { position: V3; rotation: M3 }): boolean {
  return kept.every(
    (k) => viewAngle(k.rotation, pose.rotation) >= TEACH_TURN_DEG || length(sub(k.position, pose.position)) >= TEACH_MOVE_MM,
  );
}

/** Follow always takes robot coordinates. A recording replayed under useFrame needs
 * the inverse transform once, including the tool's orientation even for position-only follow. */
export function recordingTarget(target: FollowTarget, frame: WorkFrame | null, fixedTurn: V3 | null): FollowTarget | null {
  const turn = target.turn ?? fixedTurn;
  if (!frame) return { ...target, ...(turn ? { turn } : {}) };
  if (!turn) return null;
  const [w, u, v] = turn;
  const local = inFrame({ x: target.x, y: target.y, z: target.z, w, u, v }, frame);
  return local && { x: local.x, y: local.y, z: local.z, turn: [local.w, local.u, local.v] };
}
