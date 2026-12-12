// The trail the tool's tip leaves while the robot moves, from the positions the robot
// reports. A robot reports where a move ends (and, holding a jog, every tenth of a second);
// between two reports the tip is filled in the way the robot moves: its flange in a straight
// line while the tool turns the shortest way, so the tip of a tool off the turn's axis
// swings, as it truly does. No three.js here. OWNER: ui-robot3d.

export type Vec3 = [number, number, number];

/** A reported pose: the tip's X Y Z, and on an arm the tool's turn W U V (degrees). */
export interface TrailPose {
  x: number;
  y: number;
  z: number;
  w?: number | null;
  u?: number | null;
  v?: number | null;
}

/** The most points kept; the oldest go first. */
export const TRAIL_MAX = 6000;
/** Between two reports, a point at least every this many mm and degrees. */
const STEP_MM = 4;
const STEP_DEG = 3;
/** The most points filled in between two reports. */
const FILL_MAX = 90;

type Quat = [number, number, number, number];

/** R = Rz(v) · Ry(u) · Rx(w), as the robot turns its tool, as a unit quaternion (w x y z). */
export function quatOf(w: number, u: number, v: number): Quat {
  const rad = Math.PI / 360;
  const [sx, cx] = [Math.sin(w * rad), Math.cos(w * rad)];
  const [sy, cy] = [Math.sin(u * rad), Math.cos(u * rad)];
  const [sz, cz] = [Math.sin(v * rad), Math.cos(v * rad)];
  // qz · qy · qx
  return [
    cz * cy * cx + sz * sy * sx,
    cz * cy * sx - sz * sy * cx,
    cz * sy * cx + sz * cy * sx,
    sz * cy * cx - cz * sy * sx,
  ];
}

/** `v` turned by the unit quaternion `q`. */
export function turn(q: Quat, v: Vec3): Vec3 {
  const [w, x, y, z] = q;
  // t = 2 (q × v); v' = v + w t + q × t
  const t: Vec3 = [2 * (y * v[2] - z * v[1]), 2 * (z * v[0] - x * v[2]), 2 * (x * v[1] - y * v[0])];
  return [
    v[0] + w * t[0] + (y * t[2] - z * t[1]),
    v[1] + w * t[1] + (z * t[0] - x * t[2]),
    v[2] + w * t[2] + (x * t[1] - y * t[0]),
  ];
}

/** The shortest turn a fraction `k` of the way from `a` to `b`, and the angle between them (degrees). */
function slerp(a: Quat, b: Quat, k: number): Quat {
  let dot = a[0] * b[0] + a[1] * b[1] + a[2] * b[2] + a[3] * b[3];
  const s = dot < 0 ? -1 : 1;
  dot *= s;
  if (dot > 0.9995) {
    const q = a.map((ai, i) => ai + (s * b[i] - ai) * k) as Quat;
    const n = Math.hypot(...q);
    return q.map((x) => x / n) as Quat;
  }
  const theta = Math.acos(Math.min(1, dot));
  const sa = Math.sin((1 - k) * theta) / Math.sin(theta);
  const sb = (Math.sin(k * theta) / Math.sin(theta)) * s;
  return a.map((ai, i) => ai * sa + b[i] * sb) as Quat;
}

function angleDeg(a: Quat, b: Quat): number {
  const dot = Math.abs(a[0] * b[0] + a[1] * b[1] + a[2] * b[2] + a[3] * b[3]);
  return (2 * Math.acos(Math.min(1, dot)) * 180) / Math.PI;
}

const turned = (p: TrailPose) => p.w != null && p.u != null && p.v != null;

/**
 * The tip's points from `a` to `b` (`b` last, `a` left out). `tool`: the tip in the flange's
 * frame, or null when the reported point is the flange (or a delta's tool).
 */
export function between(a: TrailPose, b: TrailPose, tool: Vec3 | null): Vec3[] {
  const end: Vec3 = [b.x, b.y, b.z];
  const straight = Math.hypot(b.x - a.x, b.y - a.y, b.z - a.z);
  if (!tool || !turned(a) || !turned(b)) {
    const n = Math.min(FILL_MAX, Math.max(1, Math.ceil(straight / 50)));
    return Array.from({ length: n }, (_, i) => {
      const k = (i + 1) / n;
      return [a.x + (b.x - a.x) * k, a.y + (b.y - a.y) * k, a.z + (b.z - a.z) * k] as Vec3;
    });
  }
  const qa = quatOf(a.w!, a.u!, a.v!);
  const qb = quatOf(b.w!, b.u!, b.v!);
  const ra = turn(qa, tool);
  const rb = turn(qb, tool);
  const fa: Vec3 = [a.x - ra[0], a.y - ra[1], a.z - ra[2]];
  const fb: Vec3 = [b.x - rb[0], b.y - rb[1], b.z - rb[2]];
  const flangeMm = Math.hypot(fb[0] - fa[0], fb[1] - fa[1], fb[2] - fa[2]);
  const n = Math.min(FILL_MAX, Math.max(1, Math.ceil(Math.max(flangeMm / STEP_MM, angleDeg(qa, qb) / STEP_DEG))));
  const out: Vec3[] = [];
  for (let i = 1; i < n; i++) {
    const k = i / n;
    const r = turn(slerp(qa, qb, k), tool);
    out.push([fa[0] + (fb[0] - fa[0]) * k + r[0], fa[1] + (fb[1] - fa[1]) * k + r[1], fa[2] + (fb[2] - fa[2]) * k + r[2]]);
  }
  out.push(end);
  return out;
}

/** The trail: points added as the robot reports where it is; null splits it into pieces. */
export class TcpTrail {
  points: (Vec3 | null)[] = [];
  private last: TrailPose | null = null;

  clear() {
    this.points = [];
    this.last = null;
  }

  /** A position the robot reported. True when the trail grew. */
  add(p: TrailPose, tool: Vec3 | null): boolean {
    const last = this.last;
    const same =
      last != null &&
      Math.hypot(p.x - last.x, p.y - last.y, p.z - last.z) < 0.05 &&
      (["w", "u", "v"] as const).every((k) => Math.abs((p[k] ?? 0) - (last[k] ?? 0)) < 0.05);
    if (same) return false;
    this.last = { ...p };
    if (!last) {
      if (this.points.length > 0 && this.points[this.points.length - 1] != null) this.points.push(null);
      this.points.push([p.x, p.y, p.z]);
    } else {
      this.points.push(...between(last, p, tool));
    }
    if (this.points.length > TRAIL_MAX) this.points.splice(0, this.points.length - TRAIL_MAX);
    return true;
  }

  /** Stop joining: the next position starts a new piece (after the position was not known). */
  break() {
    this.last = null;
  }
}
