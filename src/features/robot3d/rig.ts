// How the 3D model of a delta robot is posed: the arm angles for a platform position and
// the transform of every moving body (arms, rods, springs, platform, the shaft of a wrist
// axis). Pure math, no
// three.js, so it can be checked in the tests.
//
// The model is drawn in the robot's frame (mm, Z up, origin at the centre of the shoulder
// plane, arm 1 pointing to −Y) in the pose its CAD was drawn in. Its rig, written by
// scripts/models/build_glb.py, gives the arm geometry measured on the CAD, the arm angles of
// that pose and the ball joints of every rod.
// OWNER: ui-robot3d.
import type { Axis } from "../../api/types";

export type Vec3 = [number, number, number];
/** A 4×4 matrix, column-major (as three.js `Matrix4.fromArray` reads it). */
export type Mat4 = number[];

export interface ArmGeometry {
  /** Side of the base triangle (shoulders at f·tan30°/2 from the centre). */
  f: number;
  /** Side of the platform triangle. */
  e: number;
  /** Upper arm. */
  rf: number;
  /** Forearm. */
  re: number;
}

export interface DeltaRig {
  geometry: ArmGeometry;
  /** Arm angles of the drawn pose, degrees, positive = downwards. */
  theta0: Vec3;
  /** Centre of the platform's joints in the drawn pose. */
  platform0: Vec3;
  arms: { node: string; arm: number }[];
  rods: { node: string; arm: number; top: Vec3; bottom: Vec3 }[];
  springs: { node: string; arm: number; s: number }[];
  /**
   * A shaft that stretches from a joint on the base (`top`) to one on the platform (`bottom`),
   * as the wrist axis of a Delta X S: the `upper` node turns about the top joint, the `lower`
   * one rides on the platform and turns about the bottom joint, both along the shaft.
   */
  shafts?: { upper: string; lower: string; top: Vec3; bottom: Vec3 }[];
  /**
   * Bodies that hang from the platform and belong to one extra axis (the wrist of a Delta
   * X S with 5 or 6 axes): they move with the platform and are drawn only while that axis
   * is fitted. The shafts belong to W.
   */
  axisParts?: { node: string; axis: Axis }[];
  /**
   * How far below the platform's joints the point the robot reports lies. Missing: the
   * profile's Z offset (the robot's Z is measured from the shoulder plane).
   */
  toolDrop?: number;
}

const TAN30 = Math.tan(Math.PI / 6);
const SIN120 = Math.sin((2 * Math.PI) / 3);
const COS120 = -0.5;
/** Arm k points this way (degrees from +X): arm 1 to −Y, then 120° apart. */
export const ARM_DIRECTIONS = [-90, 30, 150];

/** Angle of one arm for a platform point in that arm's frame; null when out of reach. */
function armAngle(g: ArmGeometry, x0: number, y0: number, z0: number): number | null {
  if (z0 === 0) return null;
  const y1 = -0.5 * TAN30 * g.f;
  const y = y0 - 0.5 * TAN30 * g.e;
  const a = (x0 * x0 + y * y + z0 * z0 + g.rf * g.rf - g.re * g.re - y1 * y1) / (2 * z0);
  const b = (y1 - y) / z0;
  const d = -(a + b * y1) * (a + b * y1) + g.rf * (b * b * g.rf + g.rf);
  if (!(d >= 0) || !Number.isFinite(d)) return null;
  const yj = (y1 - a * b - Math.sqrt(d)) / (b * b + 1);
  const zj = a + b * yj;
  let theta = (Math.atan(-zj / (y1 - yj)) * 180) / Math.PI;
  if (yj > y1) theta += 180;
  return Number.isFinite(theta) ? theta : null;
}

/**
 * Arm angles (degrees) that put the platform's joints at (x, y, z) below the shoulders; null
 * when out of reach. The same solution as the app's core (deltax-protocol kinematics).
 */
export function armAngles(g: ArmGeometry, [x, y, z]: Vec3): Vec3 | null {
  if (![g.f, g.e, g.rf, g.re].every((v) => Number.isFinite(v) && v > 0)) return null;
  if (![x, y, z].every(Number.isFinite)) return null;
  const t1 = armAngle(g, x, y, z);
  const t2 = armAngle(g, x * COS120 + y * SIN120, y * COS120 - x * SIN120, z);
  const t3 = armAngle(g, x * COS120 - y * SIN120, y * COS120 + x * SIN120, z);
  return t1 == null || t2 == null || t3 == null ? null : [t1, t2, t3];
}

/** Where the platform's joints are for a tool position: the profile's Z offset above it. */
export function platformAt(position: { x: number; y: number; z: number }, zOffset: number): Vec3 {
  return [position.x, position.y, position.z + zOffset];
}

// ── small matrix helpers ──

export const IDENTITY: Mat4 = [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1];

export function translation([x, y, z]: Vec3): Mat4 {
  return [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, x, y, z, 1];
}

/** Rotation by `angle` radians about the unit `axis` through the origin. */
export function rotation([x, y, z]: Vec3, angle: number): Mat4 {
  const c = Math.cos(angle);
  const s = Math.sin(angle);
  const t = 1 - c;
  return [
    t * x * x + c, t * x * y + s * z, t * x * z - s * y, 0,
    t * x * y - s * z, t * y * y + c, t * y * z + s * x, 0,
    t * x * z + s * y, t * y * z - s * x, t * z * z + c, 0,
    0, 0, 0, 1,
  ];
}

export function multiply(a: Mat4, b: Mat4): Mat4 {
  const out = new Array<number>(16);
  for (let col = 0; col < 4; col++) {
    for (let row = 0; row < 4; row++) {
      let sum = 0;
      for (let k = 0; k < 4; k++) sum += a[k * 4 + row] * b[col * 4 + k];
      out[col * 4 + row] = sum;
    }
  }
  return out;
}

/** The inverse of a turn and a shift (no scaling): turned back, then shifted back. */
export function rigidInverse(m: Mat4): Mat4 {
  const [tx, ty, tz] = [m[12], m[13], m[14]];
  return [
    m[0], m[4], m[8], 0,
    m[1], m[5], m[9], 0,
    m[2], m[6], m[10], 0,
    -(m[0] * tx + m[1] * ty + m[2] * tz),
    -(m[4] * tx + m[5] * ty + m[6] * tz),
    -(m[8] * tx + m[9] * ty + m[10] * tz),
    1,
  ];
}

export function apply(m: Mat4, [x, y, z]: Vec3): Vec3 {
  return [
    m[0] * x + m[4] * y + m[8] * z + m[12],
    m[1] * x + m[5] * y + m[9] * z + m[13],
    m[2] * x + m[6] * y + m[10] * z + m[14],
  ];
}

const sub = (a: Vec3, b: Vec3): Vec3 => [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
const add = (a: Vec3, b: Vec3): Vec3 => [a[0] + b[0], a[1] + b[1], a[2] + b[2]];
const scale = (a: Vec3, k: number): Vec3 => [a[0] * k, a[1] * k, a[2] * k];
const dot = (a: Vec3, b: Vec3) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
const cross = (a: Vec3, b: Vec3): Vec3 => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
const length = (a: Vec3) => Math.sqrt(dot(a, a));
const unit = (a: Vec3): Vec3 => scale(a, 1 / (length(a) || 1));

/** The rotation that turns direction `from` into direction `to` (both non-zero). */
function turn(from: Vec3, to: Vec3): Mat4 {
  const a = unit(from);
  const b = unit(to);
  const axis = cross(a, b);
  const sin = length(axis);
  const cos = dot(a, b);
  if (sin < 1e-12) {
    if (cos > 0) return IDENTITY;
    // Half a turn about any axis square to `a`.
    const other: Vec3 = Math.abs(a[0]) < 0.9 ? [1, 0, 0] : [0, 1, 0];
    return rotation(unit(cross(a, other)), Math.PI);
  }
  return rotation(scale(axis, 1 / sin), Math.atan2(sin, cos));
}

/** About the shoulder axis of `arm`, from the drawn angle to `theta` (degrees). */
function armMatrix(g: ArmGeometry, arm: number, theta: number, theta0: number): Mat4 {
  const phi = (ARM_DIRECTIONS[arm] * Math.PI) / 180;
  const u: Vec3 = [Math.cos(phi), Math.sin(phi), 0];
  const shoulder = scale(u, (g.f * TAN30) / 2);
  // Turning about Z×u carries u towards −Z: a positive angle is downwards.
  const axis: Vec3 = [-u[1], u[0], 0];
  const turnBy = ((theta - theta0) * Math.PI) / 180;
  return multiply(translation(shoulder), multiply(rotation(axis, turnBy), translation(scale(shoulder, -1))));
}

export interface Posed {
  /** Transform of each moving node, from the drawn pose to this one. */
  nodes: Map<string, Mat4>;
  theta: Vec3;
}

/** The transforms that put the model's platform joints at `platform`; null when out of reach. */
export function pose(rig: DeltaRig, platform: Vec3): Posed | null {
  const theta = armAngles(rig.geometry, platform);
  if (!theta) return null;
  const nodes = new Map<string, Mat4>();
  const arms = [0, 1, 2].map((k) => armMatrix(rig.geometry, k, theta[k], rig.theta0[k]));
  const move = sub(platform, rig.platform0);
  nodes.set("platform", translation(move));
  for (const a of rig.arms) nodes.set(a.node, arms[a.arm]);

  const ends: { top: Vec3; bottom: Vec3; top0: Vec3; bottom0: Vec3; n: number }[] = [0, 1, 2].map(() => ({
    top: [0, 0, 0],
    bottom: [0, 0, 0],
    top0: [0, 0, 0],
    bottom0: [0, 0, 0],
    n: 0,
  }));
  for (const rod of rig.rods) {
    const top = apply(arms[rod.arm], rod.top);
    const bottom = add(rod.bottom, move);
    const m = multiply(translation(top), multiply(turn(sub(rod.bottom, rod.top), sub(bottom, top)), translation(scale(rod.top, -1))));
    nodes.set(rod.node, m);
    const e = ends[rod.arm];
    e.top = add(e.top, top);
    e.bottom = add(e.bottom, bottom);
    e.top0 = add(e.top0, rod.top);
    e.bottom0 = add(e.bottom0, rod.bottom);
    e.n += 1;
  }
  // A spring between the two rods of an arm stays square to them, at the same place along them.
  for (const spring of rig.springs) {
    const e = ends[spring.arm];
    if (e.n === 0) continue;
    const at = (top: Vec3, bottom: Vec3) => add(scale(top, (1 - spring.s) / e.n), scale(bottom, spring.s / e.n));
    nodes.set(spring.node, translation(sub(at(e.top, e.bottom), at(e.top0, e.bottom0))));
  }
  for (const shaft of rig.shafts ?? []) {
    const bottom = add(shaft.bottom, move);
    const along = turn(sub(shaft.bottom, shaft.top), sub(bottom, shaft.top));
    nodes.set(shaft.upper, multiply(translation(shaft.top), multiply(along, translation(scale(shaft.top, -1)))));
    nodes.set(shaft.lower, multiply(translation(bottom), multiply(along, translation(scale(shaft.bottom, -1)))));
  }
  for (const part of rig.axisParts ?? []) nodes.set(part.node, translation(move));
  return { nodes, theta };
}

/** Read the rig the model builder put in the scene's extras; null when it is not one. */
export function readRig(extras: unknown): DeltaRig | null {
  const rig = (extras as { deltaRig?: DeltaRig } | null)?.deltaRig;
  if (!rig || !rig.geometry || !Array.isArray(rig.rods) || !Array.isArray(rig.arms)) return null;
  return rig;
}
