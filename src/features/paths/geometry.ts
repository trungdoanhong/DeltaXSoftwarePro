// Geometry shared by the path tools: a drawing as lines and curves, turned into strokes of
// points in robot millimetres. Pure. OWNER: ui-paths.

export type Pt = [number, number];

/** A straight piece to `to`, or a cubic curve to `to` with two control points. */
export type Seg = { to: Pt } | { c1: Pt; c2: Pt; to: Pt };

export interface Subpath {
  start: Pt;
  segs: Seg[];
  closed: boolean;
}

/** What a file gave: its shapes in the file's own units. */
export interface Drawing {
  paths: Subpath[];
  /** Millimetres per unit of the file, as the file says (1 when it does not say). */
  unitMm: number;
  /** The file's Y grows downwards (SVG); it is turned so the drawing reads from above. */
  yDown: boolean;
  /** Things in the file that were left out, by kind (`text`, `use`, `image`…). */
  skipped: Record<string, number>;
}

/** A 2D affine transform: x' = a·x + c·y + e, y' = b·x + d·y + f. */
export type Matrix = [number, number, number, number, number, number];

export const IDENTITY: Matrix = [1, 0, 0, 1, 0, 0];

/** The transform that applies `inner` first and `outer` after it. */
export function multiply(outer: Matrix, inner: Matrix): Matrix {
  const [a1, b1, c1, d1, e1, f1] = outer;
  const [a2, b2, c2, d2, e2, f2] = inner;
  return [
    a1 * a2 + c1 * b2,
    b1 * a2 + d1 * b2,
    a1 * c2 + c1 * d2,
    b1 * c2 + d1 * d2,
    a1 * e2 + c1 * f2 + e1,
    b1 * e2 + d1 * f2 + f1,
  ];
}

export function apply(m: Matrix, [x, y]: Pt): Pt {
  return [m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5]];
}

export function transformPath(path: Subpath, m: Matrix): Subpath {
  return {
    start: apply(m, path.start),
    closed: path.closed,
    segs: path.segs.map((seg) =>
      "c1" in seg ? { c1: apply(m, seg.c1), c2: apply(m, seg.c2), to: apply(m, seg.to) } : { to: apply(m, seg.to) },
    ),
  };
}

/**
 * An arc of an ellipse as cubic curves (each at most a quarter turn). `start` and `sweep`
 * are in radians; a positive sweep turns from +X towards +Y. `tilt` turns the ellipse.
 */
export function arcSegs(cx: number, cy: number, rx: number, ry: number, start: number, sweep: number, tilt = 0): Seg[] {
  const pieces = Math.max(1, Math.ceil(Math.abs(sweep) / (Math.PI / 2) - 1e-9));
  const step = sweep / pieces;
  const k = (4 / 3) * Math.tan(step / 4);
  const cos = Math.cos(tilt);
  const sin = Math.sin(tilt);
  const place = (x: number, y: number): Pt => [cx + x * cos - y * sin, cy + x * sin + y * cos];
  const segs: Seg[] = [];
  for (let i = 0; i < pieces; i++) {
    const a0 = start + i * step;
    const a1 = a0 + step;
    const [c0, s0, c1, s1] = [Math.cos(a0), Math.sin(a0), Math.cos(a1), Math.sin(a1)];
    segs.push({
      c1: place(rx * (c0 - k * s0), ry * (s0 + k * c0)),
      c2: place(rx * (c1 + k * s1), ry * (s1 - k * c1)),
      to: place(rx * c1, ry * s1),
    });
  }
  return segs;
}

/** Where an arc starts (the point `arcSegs` continues from). */
export function arcStart(cx: number, cy: number, rx: number, ry: number, start: number, tilt = 0): Pt {
  const [x, y] = [rx * Math.cos(start), ry * Math.sin(start)];
  return [cx + x * Math.cos(tilt) - y * Math.sin(tilt), cy + x * Math.sin(tilt) + y * Math.cos(tilt)];
}

const dist = (a: Pt, b: Pt) => Math.hypot(a[0] - b[0], a[1] - b[1]);

/** The points of a path, curves cut so that they stay within `tolerance` of the curve. */
export function flatten(path: Subpath, tolerance: number): Pt[] {
  const out: Pt[] = [path.start];
  let from = path.start;
  for (const seg of path.segs) {
    if ("c1" in seg) {
      // How far the curve can bend away from its chord decides how many pieces it needs.
      const bend = Math.max(
        Math.hypot(from[0] - 2 * seg.c1[0] + seg.c2[0], from[1] - 2 * seg.c1[1] + seg.c2[1]),
        Math.hypot(seg.c1[0] - 2 * seg.c2[0] + seg.to[0], seg.c1[1] - 2 * seg.c2[1] + seg.to[1]),
      );
      const n = Math.min(400, Math.max(1, Math.ceil(Math.sqrt((0.75 * bend) / Math.max(tolerance, 1e-9)))));
      for (let i = 1; i <= n; i++) {
        const t = i / n;
        const u = 1 - t;
        const [w0, w1, w2, w3] = [u * u * u, 3 * u * u * t, 3 * u * t * t, t * t * t];
        out.push([
          w0 * from[0] + w1 * seg.c1[0] + w2 * seg.c2[0] + w3 * seg.to[0],
          w0 * from[1] + w1 * seg.c1[1] + w2 * seg.c2[1] + w3 * seg.to[1],
        ]);
      }
    } else {
      out.push(seg.to);
    }
    from = seg.to;
  }
  if (path.closed) {
    // End exactly on the start, not where rounding left the last curve.
    if (out.length > 1 && dist(out[out.length - 1], path.start) <= 1e-9) out[out.length - 1] = path.start;
    else out.push(path.start);
  }
  return out;
}

/** Drop the points a straight line already passes within `tolerance` of (Douglas–Peucker). */
export function simplify(points: Pt[], tolerance: number): Pt[] {
  if (points.length <= 2) return points;
  const keep = new Uint8Array(points.length);
  keep[0] = keep[points.length - 1] = 1;
  const stack: [number, number][] = [[0, points.length - 1]];
  while (stack.length > 0) {
    const [first, last] = stack.pop()!;
    const [ax, ay] = points[first];
    const [bx, by] = points[last];
    const length = Math.hypot(bx - ax, by - ay);
    let worst = -1;
    let far = tolerance;
    for (let i = first + 1; i < last; i++) {
      const [px, py] = points[i];
      const d = length < 1e-12 ? Math.hypot(px - ax, py - ay) : Math.abs((bx - ax) * (ay - py) - (ax - px) * (by - ay)) / length;
      if (d > far) {
        far = d;
        worst = i;
      }
    }
    if (worst >= 0) {
      keep[worst] = 1;
      stack.push([first, worst], [worst, last]);
    }
  }
  return points.filter((_, i) => keep[i] === 1);
}

export interface Bounds {
  minX: number;
  minY: number;
  maxX: number;
  maxY: number;
}

export function boundsOf(strokes: Pt[][]): Bounds | null {
  let b: Bounds | null = null;
  for (const stroke of strokes) {
    for (const [x, y] of stroke) {
      if (!b) b = { minX: x, minY: y, maxX: x, maxY: y };
      else {
        b.minX = Math.min(b.minX, x);
        b.minY = Math.min(b.minY, y);
        b.maxX = Math.max(b.maxX, x);
        b.maxY = Math.max(b.maxY, y);
      }
    }
  }
  return b;
}

export function strokeLength(stroke: Pt[]): number {
  let sum = 0;
  for (let i = 1; i < stroke.length; i++) sum += dist(stroke[i - 1], stroke[i]);
  return sum;
}

/**
 * Put strokes in an order that keeps the moves between them short: always the nearest
 * end next, starting from `from`. An open stroke may be drawn from either end.
 */
export function orderStrokes(strokes: Pt[][], from: Pt = [0, 0]): Pt[][] {
  const left = strokes.slice();
  const out: Pt[][] = [];
  let at = from;
  while (left.length > 0) {
    let best = 0;
    let reversed = false;
    let bestDist = Infinity;
    for (let i = 0; i < left.length; i++) {
      const stroke = left[i];
      const head = dist(at, stroke[0]);
      const tail = dist(at, stroke[stroke.length - 1]);
      if (head < bestDist) {
        bestDist = head;
        best = i;
        reversed = false;
      }
      if (tail < bestDist) {
        bestDist = tail;
        best = i;
        reversed = true;
      }
    }
    const [stroke] = left.splice(best, 1);
    const next = reversed ? stroke.slice().reverse() : stroke;
    out.push(next);
    at = next[next.length - 1];
  }
  return out;
}

export interface Placement {
  /** Width of the drawing on the table, in mm (its height follows). */
  width: number;
  /** Where the middle of the drawing goes, in robot coordinates. */
  centerX: number;
  centerY: number;
  /** Turned counter-clockwise seen from above, in degrees. */
  rotation: number;
  /** Curves and nearly straight runs are cut to stay within this of the drawing, in mm. */
  detail: number;
}

/** The natural size of a drawing in mm (before it is resized), or null when it is empty. */
export function naturalSize(drawing: Drawing): { width: number; height: number } | null {
  const b = boundsOf(drawing.paths.map((p) => flatten(p, Infinity)));
  if (!b) return null;
  // Control points can lie outside the curve, so measure a fine version instead.
  const span = Math.max(b.maxX - b.minX, b.maxY - b.minY);
  const fine = boundsOf(drawing.paths.map((p) => flatten(p, span / 2000 || 1)));
  if (!fine) return null;
  return { width: (fine.maxX - fine.minX) * drawing.unitMm, height: (fine.maxY - fine.minY) * drawing.unitMm };
}

/**
 * The strokes of a drawing on the table: resized to `width`, turned, centred, in an order
 * with short moves between them. Each stroke is a list of points in robot millimetres.
 */
export function placeDrawing(drawing: Drawing, place: Placement): Pt[][] {
  const rough = boundsOf(drawing.paths.map((p) => flatten(p, Infinity)));
  if (!rough) return [];
  const roughSpan = Math.max(rough.maxX - rough.minX, rough.maxY - rough.minY) || 1;
  const fine = boundsOf(drawing.paths.map((p) => flatten(p, roughSpan / 2000)));
  if (!fine) return [];
  const sourceWidth = fine.maxX - fine.minX;
  const sourceHeight = fine.maxY - fine.minY;
  // A drawing without width (a vertical line) is sized by its height instead.
  const scale = place.width / (sourceWidth > 1e-9 ? sourceWidth : sourceHeight || 1);
  const midX = (fine.minX + fine.maxX) / 2;
  const midY = (fine.minY + fine.maxY) / 2;
  const turn = (place.rotation * Math.PI) / 180;
  const [cos, sin] = [Math.cos(turn), Math.sin(turn)];
  const flip = drawing.yDown ? -1 : 1;
  const detail = Math.max(place.detail, 0.005);
  const strokes: Pt[][] = [];
  for (const path of drawing.paths) {
    const points = flatten(path, detail / scale).map(([x, y]): Pt => {
      const px = (x - midX) * scale;
      const py = (y - midY) * scale * flip;
      return [round(place.centerX + px * cos - py * sin), round(place.centerY + px * sin + py * cos)];
    });
    const simple = dedupe(simplify(points, detail));
    if (simple.length >= 2) strokes.push(simple);
  }
  return orderStrokes(strokes, [place.centerX, place.centerY]);
}

/** 0.01 mm is finer than any Delta X robot repeats. */
function round(value: number): number {
  const rounded = Math.round(value * 100) / 100;
  return Object.is(rounded, -0) ? 0 : rounded;
}

function dedupe(points: Pt[]): Pt[] {
  return points.filter((p, i) => i === 0 || p[0] !== points[i - 1][0] || p[1] !== points[i - 1][1]);
}
