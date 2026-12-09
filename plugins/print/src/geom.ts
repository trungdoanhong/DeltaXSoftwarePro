// Plane geometry for paths: points, polylines, closed loops, their length, area, offset and
// resampling. Pure; millimetres throughout.

export type Pt = [number, number];

/** A path in the plane: a closed loop (the last point joins the first) or an open stroke. */
export interface Path {
  points: Pt[];
  closed: boolean;
}

export const dist = (a: Pt, b: Pt) => Math.hypot(b[0] - a[0], b[1] - a[1]);

/** Distances closer than this (mm) count as equal when choosing points. */
export const TIE = 1e-9;

/** Twice the signed area: positive when the loop turns counter-clockwise. */
export function signedArea(points: Pt[]): number {
  let s = 0;
  for (let i = 0, j = points.length - 1; i < points.length; j = i++) s += points[j][0] * points[i][1] - points[i][0] * points[j][1];
  return s / 2;
}

export function length(path: Path): number {
  const p = path.points;
  let s = 0;
  for (let i = 1; i < p.length; i++) s += dist(p[i - 1], p[i]);
  if (path.closed && p.length > 1) s += dist(p[p.length - 1], p[0]);
  return s;
}

/** The points of a path in walking order, the first repeated at the end of a closed one. */
export function walk(path: Path): Pt[] {
  return path.closed && path.points.length > 1 ? [...path.points, path.points[0]] : [...path.points];
}

/** Drop points closer than `eps` to the one before (and, on a loop, the last to the first). */
export function clean(points: Pt[], closed: boolean, eps = 1e-6): Pt[] {
  const out: Pt[] = [];
  for (const p of points) if (!out.length || dist(out[out.length - 1], p) > eps) out.push(p);
  if (closed) while (out.length > 1 && dist(out[out.length - 1], out[0]) <= eps) out.pop();
  return out;
}

/** Points at most `step` mm apart along the path; corners are kept. */
export function resample(path: Path, step: number): Path {
  const src = walk(path);
  if (src.length < 2 || !(step > 0)) return { points: [...path.points], closed: path.closed };
  const out: Pt[] = [src[0]];
  for (let i = 1; i < src.length; i++) {
    const [a, b] = [src[i - 1], src[i]];
    const n = Math.max(1, Math.ceil(dist(a, b) / step));
    for (let k = 1; k <= n; k++) out.push([a[0] + ((b[0] - a[0]) * k) / n, a[1] + ((b[1] - a[1]) * k) / n]);
  }
  if (path.closed) out.pop();
  return { points: out, closed: path.closed };
}

/** Remove points that lie within `tolerance` mm of the line through their neighbours. */
export function simplify(path: Path, tolerance: number): Path {
  const p = path.points;
  if (p.length < 3 || !(tolerance > 0)) return path;
  const keep = new Array<boolean>(p.length).fill(false);
  const off = (q: Pt, a: Pt, b: Pt) => {
    const d = dist(a, b);
    if (d < 1e-12) return dist(q, a);
    return Math.abs((b[0] - a[0]) * (a[1] - q[1]) - (a[0] - q[0]) * (b[1] - a[1])) / d;
  };
  const rdp = (i: number, j: number) => {
    let far = -1;
    let at = -1;
    for (let k = i + 1; k < j; k++) {
      const d = off(p[k], p[i], p[j]);
      // Ties (a round wall is symmetric) go to the first point, whatever the last bit of the
      // platform's arithmetic says, so every system writes the same program.
      if (d > far + TIE) [far, at] = [d, k];
    }
    if (far > tolerance + TIE) {
      keep[at] = true;
      rdp(i, at);
      rdp(at, j);
    }
  };
  keep[0] = keep[p.length - 1] = true;
  rdp(0, p.length - 1);
  return { points: p.filter((_, i) => keep[i]), closed: path.closed };
}

/** The unit normal to the left of the walking direction at each point (the bisector at corners). */
export function normals(points: Pt[], closed: boolean): Pt[] {
  const n = points.length;
  const edge = (i: number): Pt | null => {
    const a = points[i];
    const b = points[(i + 1) % n];
    const d = dist(a, b);
    return d < 1e-12 ? null : [-(b[1] - a[1]) / d, (b[0] - a[0]) / d];
  };
  const out: Pt[] = [];
  for (let i = 0; i < n; i++) {
    const before = i > 0 || closed ? edge((i - 1 + n) % n) : null;
    const after = i < n - 1 || closed ? edge(i) : null;
    const a = before ?? after ?? [0, 0];
    const b = after ?? before ?? [0, 0];
    const s: Pt = [a[0] + b[0], a[1] + b[1]];
    const l = Math.hypot(s[0], s[1]);
    out.push(l < 1e-9 ? a : [s[0] / l, s[1] / l]);
  }
  return out;
}

/** Whether two segments cross (touching at an end point does not count). */
function crosses(a: Pt, b: Pt, c: Pt, d: Pt): boolean {
  const o = (p: Pt, q: Pt, r: Pt) => (q[0] - p[0]) * (r[1] - p[1]) - (q[1] - p[1]) * (r[0] - p[0]);
  const [d1, d2, d3, d4] = [o(a, b, c), o(a, b, d), o(c, d, a), o(c, d, b)];
  return d1 * d2 < -1e-12 && d3 * d4 < -1e-12;
}

/** Whether a loop crosses itself. Quadratic: only for loops of a few thousand points. */
export function selfCrossing(points: Pt[]): boolean {
  const n = points.length;
  for (let i = 0; i < n; i++) {
    const [a, b] = [points[i], points[(i + 1) % n]];
    for (let j = i + 2; j < n; j++) {
      if (i === 0 && j === n - 1) continue;
      if (crosses(a, b, points[j], points[(j + 1) % n])) return true;
    }
  }
  return false;
}

/**
 * The loop moved `d` mm to the left of its walking direction (into the material, for an
 * outer loop walked counter-clockwise or a hole walked clockwise). Corners are mitred, at
 * most `2·d` out. Null when the loop does not survive: it turned over, shrank to nothing or
 * crosses itself (a narrow part closed up).
 */
export function offsetLoop(points: Pt[], d: number): Pt[] | null {
  const n = points.length;
  if (n < 3) return null;
  const out: Pt[] = [];
  const from: number[] = [];
  for (let i = 0; i < n; i++) {
    const p = points[(i - 1 + n) % n];
    const q = points[i];
    const r = points[(i + 1) % n];
    const e1 = dist(p, q);
    const e2 = dist(q, r);
    if (e1 < 1e-12 || e2 < 1e-12) continue;
    const n1: Pt = [-(q[1] - p[1]) / e1, (q[0] - p[0]) / e1];
    const n2: Pt = [-(r[1] - q[1]) / e2, (r[0] - q[0]) / e2];
    const s: Pt = [n1[0] + n2[0], n1[1] + n2[1]];
    const l = Math.hypot(s[0], s[1]);
    if (l < 1e-9) continue;
    // Miter length 1/cos(half the turn), at most 2.
    const cosHalf = l / 2;
    const k = Math.min(2, 1 / Math.max(cosHalf, 0.5));
    out.push([q[0] + (s[0] / l) * d * k, q[1] + (s[1] / l) * d * k]);
    from.push(i);
  }
  // An edge that now runs backwards: the loop went through itself there.
  for (let j = 0; j < out.length; j++) {
    const k = (j + 1) % out.length;
    const [i0, i1] = [from[j], from[k]];
    if (i1 !== (i0 + 1) % n) continue;
    const [a, b] = [points[i0], points[i1]];
    const [u, v] = [out[j], out[k]];
    if ((v[0] - u[0]) * (b[0] - a[0]) + (v[1] - u[1]) * (b[1] - a[1]) < 0) return null;
  }
  const cleaned = clean(out, true, 1e-4);
  if (cleaned.length < 3) return null;
  const before = signedArea(points);
  const after = signedArea(cleaned);
  if (Math.sign(before) !== Math.sign(after) || Math.abs(after) < 1e-3) return null;
  // Moving into the material shrinks an outer loop and grows a hole's: both lose area of the material.
  if (d > 0 && Math.abs(after) > Math.abs(before) + 1e-6 && before > 0) return null;
  if (cleaned.length <= 4000 && selfCrossing(cleaned)) return null;
  return cleaned;
}

/** Whether `p` is inside the loop (even-odd). */
export function inside(p: Pt, loop: Pt[]): boolean {
  let c = false;
  for (let i = 0, j = loop.length - 1; i < loop.length; j = i++) {
    const [a, b] = [loop[i], loop[j]];
    if (a[1] > p[1] !== b[1] > p[1] && p[0] < ((b[0] - a[0]) * (p[1] - a[1])) / (b[1] - a[1]) + a[0]) c = !c;
  }
  return c;
}

/**
 * Loops oriented so that "left" is the material: outer loops counter-clockwise, holes (a
 * loop inside an odd number of others) clockwise.
 */
export function orient(loops: Pt[][]): Pt[][] {
  return loops.map((loop, i) => {
    const depth = loops.reduce((n, other, j) => (j !== i && other.length > 2 && inside(loop[0], other) ? n + 1 : n), 0);
    const ccw = signedArea(loop) > 0;
    const hole = depth % 2 === 1;
    return ccw === !hole ? loop : [...loop].reverse();
  });
}

/** The loop walked from the point nearest the direction `angle` (radians) from its centre. */
export function startAt(loop: Pt[], angle: number): Pt[] {
  if (loop.length < 2) return loop;
  const c = centroid(loop);
  const far = 1e6;
  const target: Pt = [c[0] + far * Math.cos(angle), c[1] + far * Math.sin(angle)];
  let best = 0;
  let bestD = Infinity;
  loop.forEach((p, i) => {
    const d = dist(p, target);
    if (d < bestD) [best, bestD] = [i, d];
  });
  return [...loop.slice(best), ...loop.slice(0, best)];
}

export function centroid(points: Pt[]): Pt {
  let [x, y] = [0, 0];
  for (const p of points) [x, y] = [x + p[0], y + p[1]];
  return points.length ? [x / points.length, y / points.length] : [0, 0];
}

/** The index of the point of `points` nearest to `p`. */
export function nearest(points: Pt[], p: Pt): number {
  let best = 0;
  let bestD = Infinity;
  points.forEach((q, i) => {
    const d = (q[0] - p[0]) ** 2 + (q[1] - p[1]) ** 2;
    if (d < bestD) [best, bestD] = [i, d];
  });
  return best;
}

/** Each corner sharper than a straight line cut back by up to `radius` mm and rounded. */
export function roundCorners(path: Path, radius: number, pieces = 4): Path {
  const p = path.points;
  const n = p.length;
  if (!(radius > 0) || n < 3) return path;
  const out: Pt[] = [];
  for (let i = 0; i < n; i++) {
    const ends = !path.closed && (i === 0 || i === n - 1);
    if (ends) {
      out.push(p[i]);
      continue;
    }
    const a = p[(i - 1 + n) % n];
    const q = p[i];
    const b = p[(i + 1) % n];
    const [la, lb] = [dist(a, q), dist(q, b)];
    if (la < 1e-9 || lb < 1e-9) {
      out.push(q);
      continue;
    }
    const ua: Pt = [(a[0] - q[0]) / la, (a[1] - q[1]) / la];
    const ub: Pt = [(b[0] - q[0]) / lb, (b[1] - q[1]) / lb];
    const turn = Math.acos(Math.max(-1, Math.min(1, ua[0] * ub[0] + ua[1] * ub[1])));
    // Nearly straight: nothing to round.
    if (turn > Math.PI - 0.05) {
      out.push(q);
      continue;
    }
    const cut = Math.min(radius, la / 2, lb / 2);
    const s: Pt = [q[0] + ua[0] * cut, q[1] + ua[1] * cut];
    const e: Pt = [q[0] + ub[0] * cut, q[1] + ub[1] * cut];
    // A quadratic curve from s to e with q as its control point.
    for (let k = 0; k <= pieces; k++) {
      const t = k / pieces;
      out.push([(1 - t) ** 2 * s[0] + 2 * (1 - t) * t * q[0] + t * t * e[0], (1 - t) ** 2 * s[1] + 2 * (1 - t) * t * q[1] + t * t * e[1]]);
    }
  }
  return { points: clean(out, path.closed, 1e-4), closed: path.closed };
}

/** Bounds of many points: [minX, minY, maxX, maxY]. */
export function bounds(points: Iterable<Pt>): [number, number, number, number] {
  let [x0, y0, x1, y1] = [Infinity, Infinity, -Infinity, -Infinity];
  for (const [x, y] of points) {
    if (x < x0) x0 = x;
    if (y < y0) y0 = y;
    if (x > x1) x1 = x;
    if (y > y1) y1 = y;
  }
  return [x0, y0, x1, y1];
}
