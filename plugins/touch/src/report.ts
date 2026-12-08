// What the phone felt, against what the robot did. The phone's touch log (the recorder page
// that comes with this plugin, any CSV with x and y, or `adb shell getevent -lt`) is read
// into strokes; the taps of a grid test and the strokes of a line test are matched with
// the plan and measured: how far each touch is from where the pen went, which were not felt
// and which were felt without a touch. Pure.

import type { Px } from "./screen";
import type { Line } from "./tests";

/** One touch from the pen going down to its coming up: where the phone saw it, in pixels. */
export interface Stroke {
  points: Px[];
}

export type LogFormat = "recorder" | "csv" | "getevent";

export interface Log {
  format: LogFormat;
  strokes: Stroke[];
}

const DOWN = /^(down|pointerdown|touchstart|press|d)$/i;
const MOVE = /^(move|pointermove|touchmove|m)$/i;
const UP = /^(up|pointerup|touchend|release|cancel|pointercancel|touchcancel|u)$/i;

function cells(line: string): string[] {
  return line.split(/[,;\t]/).map((c) => c.trim().replace(/^"|"$/g, ""));
}

/** `adb shell getevent -lt`: positions arrive one axis at a time, a report ends each sample. */
function getevent(text: string, scaleX: number, scaleY: number): Stroke[] {
  const strokes: Stroke[] = [];
  let [x, y] = [0, 0];
  let touching = false;
  let wants = false;
  let moved = false;
  let current: Stroke | null = null;
  for (const line of text.split(/\r?\n/)) {
    const m = line.match(/\b(ABS_MT_POSITION_X|ABS_MT_POSITION_Y|ABS_MT_TRACKING_ID|BTN_TOUCH|SYN_REPORT)\s+(\S+)/);
    if (!m) continue;
    const [, name, value] = m;
    if (name === "ABS_MT_POSITION_X") [x, moved] = [parseInt(value, 16) * scaleX, true];
    else if (name === "ABS_MT_POSITION_Y") [y, moved] = [parseInt(value, 16) * scaleY, true];
    else if (name === "ABS_MT_TRACKING_ID") wants = value.toLowerCase() !== "ffffffff";
    else if (name === "BTN_TOUCH") wants = value.toUpperCase() === "DOWN";
    else {
      if (wants && !touching) {
        current = { points: [[x, y]] };
        strokes.push(current);
      } else if (wants && touching && moved && current) current.points.push([x, y]);
      touching = wants;
      if (!touching) current = null;
      moved = false;
    }
  }
  return strokes;
}

/**
 * Read a touch log. `scaleX` and `scaleY` turn the log's units into the screen's pixels
 * (1 when they are pixels already). Null when the text is not a log this reads.
 */
export function parseLog(text: string, scaleX = 1, scaleY = 1): Log | null {
  if (/ABS_MT_POSITION_X/.test(text)) return { format: "getevent", strokes: getevent(text, scaleX, scaleY) };
  const lines = text.split(/\r?\n/).map((l) => l.trim()).filter((l) => l !== "" && !l.startsWith("#"));
  if (lines.length === 0) return null;
  const head = cells(lines[0]).map((c) => c.toLowerCase());
  const named = head.includes("x") && head.includes("y");
  const col = (names: string[]) => head.findIndex((c) => names.includes(c));
  const [xi, yi] = named ? [col(["x"]), col(["y"])] : [0, 1];
  const ti = named ? col(["type", "event", "action", "kind"]) : -1;
  const strokes: Stroke[] = [];
  let current: Stroke | null = null;
  let rows = 0;
  for (const line of named ? lines.slice(1) : lines) {
    const c = cells(line);
    const [x, y] = [Number(c[xi]) * scaleX, Number(c[yi]) * scaleY];
    if (c[xi] === "" || c[yi] === undefined || !Number.isFinite(x) || !Number.isFinite(y)) continue;
    rows++;
    const type = ti >= 0 ? (c[ti] ?? "") : "";
    if (ti < 0 || DOWN.test(type)) {
      current = { points: [[x, y]] };
      strokes.push(current);
      if (ti < 0) current = null;
    } else if (MOVE.test(type)) {
      if (current) current.points.push([x, y]);
    } else if (UP.test(type)) {
      if (current) current.points.push([x, y]);
      current = null;
    }
  }
  if (rows === 0) return null;
  return { format: ti >= 0 ? "recorder" : "csv", strokes };
}

/** x' = a·x + b·y + c, y' = d·x + e·y + f. */
export type Affine = [number, number, number, number, number, number];

/** The affine map that takes `from` nearest to `to` (least squares), or null with too few points. */
export function fitAffine(from: Px[], to: Px[]): Affine | null {
  const n = from.length;
  if (n < 3) return null;
  let [sx, sy, sxx, sxy, syy] = [0, 0, 0, 0, 0];
  let [tx, ty, txx, txy, tyx, tyy] = [0, 0, 0, 0, 0, 0];
  for (let i = 0; i < n; i++) {
    const [x, y] = from[i];
    const [u, v] = to[i];
    sx += x; sy += y; sxx += x * x; sxy += x * y; syy += y * y;
    tx += u; ty += v; txx += u * x; txy += u * y; tyx += v * x; tyy += v * y;
  }
  // The normal equations, the same 3 × 3 matrix for both rows.
  const m = [
    [sxx, sxy, sx],
    [sxy, syy, sy],
    [sx, sy, n],
  ];
  const det = (a: number[][]) =>
    a[0][0] * (a[1][1] * a[2][2] - a[1][2] * a[2][1]) - a[0][1] * (a[1][0] * a[2][2] - a[1][2] * a[2][0]) + a[0][2] * (a[1][0] * a[2][1] - a[1][1] * a[2][0]);
  const d = det(m);
  if (Math.abs(d) < 1e-9) return null;
  const solve = (r: number[]) => [0, 1, 2].map((k) => det(m.map((row, i) => row.map((value, j) => (j === k ? r[i] : value)))) / d);
  const [a, b, c] = solve([txx, txy, tx]);
  const [e, f, g] = solve([tyx, tyy, ty]);
  return [a, b, c, e, f, g];
}

export const applyAffine = (t: Affine, [x, y]: Px): Px => [t[0] * x + t[1] * y + t[2], t[3] * x + t[4] * y + t[5]];

/** mm for one pixel along the width and the height. */
export interface Pitch {
  x: number;
  y: number;
}

export interface TapResult {
  want: Px;
  got: Px | null;
  /** How far the phone's touch is from where the pen went, mm; null when not felt. */
  error: number | null;
  /** The same once the best overall shift, turn and scale are taken out: the panel's own error. */
  residual: number | null;
}

export interface Stats {
  mean: number;
  max: number;
  rms: number;
}

export interface GridReport {
  taps: TapResult[];
  /** Touches the phone did not feel, and touches it felt that the pen did not make. */
  missed: number;
  extra: number;
  raw: Stats | null;
  residual: Stats | null;
  pass: boolean;
}

function stats(values: number[]): Stats | null {
  if (values.length === 0) return null;
  const sum = values.reduce((a, b) => a + b, 0);
  return { mean: sum / values.length, max: Math.max(...values), rms: Math.sqrt(values.reduce((a, b) => a + b * b, 0) / values.length) };
}

/**
 * The taps of a grid test against the log. A touch belongs to the planned tap nearest to
 * it, within `reachPx` pixels. `judgeFit` judges the panel's own error (after the best
 * fit) rather than the raw one, which also holds the error of teaching the screen.
 */
export function gridReport(plan: Px[], strokes: Stroke[], pitch: Pitch, limitMm: number, reachPx: number, judgeFit: boolean): GridReport {
  const got = strokes.map((s) => s.points[0]);
  const pairs: { i: number; j: number; d: number }[] = [];
  plan.forEach((p, i) =>
    got.forEach((g, j) => {
      const d = Math.hypot(g[0] - p[0], g[1] - p[1]);
      if (d <= reachPx) pairs.push({ i, j, d });
    }),
  );
  pairs.sort((a, b) => a.d - b.d);
  const match = new Map<number, number>();
  const used = new Set<number>();
  for (const { i, j } of pairs) {
    if (match.has(i) || used.has(j)) continue;
    match.set(i, j);
    used.add(j);
  }
  const matched = [...match.entries()];
  const fit = fitAffine(matched.map(([i]) => plan[i]), matched.map(([, j]) => got[j]));
  const dist = (a: Px, b: Px) => Math.hypot((a[0] - b[0]) * pitch.x, (a[1] - b[1]) * pitch.y);
  const taps = plan.map((want, i): TapResult => {
    const j = match.get(i);
    if (j === undefined) return { want, got: null, error: null, residual: null };
    return { want, got: got[j], error: dist(got[j], want), residual: fit ? dist(got[j], applyAffine(fit, want)) : null };
  });
  const raw = stats(taps.flatMap((t) => (t.error === null ? [] : [t.error])));
  const residual = stats(taps.flatMap((t) => (t.residual === null ? [] : [t.residual])));
  const missed = plan.length - match.size;
  const extra = got.length - used.size;
  const judged = judgeFit ? residual : raw;
  return { taps, missed, extra, raw, residual, pass: missed === 0 && extra === 0 && judged !== null && judged.max <= limitMm };
}

export interface LineResult {
  line: Line;
  /** The strokes the phone saw along this line: one when the touch held all the way. */
  pieces: number;
  /** Farthest the phone's stroke strays from the line, mm; null when it saw nothing. */
  deviation: number | null;
  /** The part of the line's length the stroke covers, 0 to 1. */
  covered: number;
}

export interface LineReport {
  lines: LineResult[];
  extra: number;
  worst: number | null;
  pass: boolean;
}

/** The strokes of a line test against the log; a stroke belongs to the line it lies along. */
export function lineReport(plan: Line[], strokes: Stroke[], pitch: Pitch, limitMm: number, reachPx: number): LineReport {
  const toMm = ([x, y]: Px): Px => [x * pitch.x, y * pitch.y];
  const measure = (line: Line, p: Px) => {
    const [a, b, q] = [toMm(line.from), toMm(line.to), toMm(p)];
    const [dx, dy] = [b[0] - a[0], b[1] - a[1]];
    const length = Math.hypot(dx, dy) || 1;
    return { off: Math.abs((q[0] - a[0]) * dy - (q[1] - a[1]) * dx) / length, along: ((q[0] - a[0]) * dx + (q[1] - a[1]) * dy) / (length * length) };
  };
  const reachMm = reachPx * Math.max(pitch.x, pitch.y);
  const found = plan.map(() => ({ pieces: 0, deviation: 0, lo: Infinity, hi: -Infinity }));
  let extra = 0;
  for (const stroke of strokes) {
    let best = -1;
    let bestOff = Infinity;
    plan.forEach((line, i) => {
      const m = stroke.points.map((p) => measure(line, p));
      const off = Math.max(...m.map((x) => x.off));
      // Along the line and between its ends (with the reach as slack).
      const slack = reachMm / (Math.hypot(...(toMm(line.to).map((v, k) => v - toMm(line.from)[k]) as [number, number])) || 1);
      if (off < bestOff && m.every((x) => x.along >= -slack && x.along <= 1 + slack)) [best, bestOff] = [i, off];
    });
    if (best < 0 || bestOff > reachMm) {
      extra++;
      continue;
    }
    const f = found[best];
    f.pieces++;
    f.deviation = Math.max(f.deviation, bestOff);
    for (const p of stroke.points) {
      const { along } = measure(plan[best], p);
      f.lo = Math.min(f.lo, along);
      f.hi = Math.max(f.hi, along);
    }
  }
  const lines = plan.map((line, i): LineResult => {
    const f = found[i];
    return { line, pieces: f.pieces, deviation: f.pieces ? f.deviation : null, covered: f.pieces ? Math.max(0, Math.min(1, f.hi) - Math.max(0, f.lo)) : 0 };
  });
  const seen = lines.flatMap((l) => (l.deviation === null ? [] : [l.deviation]));
  const worst = seen.length ? Math.max(...seen) : null;
  const pass = extra === 0 && lines.every((l) => l.pieces === 1 && l.covered >= 0.9 && l.deviation !== null && l.deviation <= limitMm);
  return { lines, extra, worst, pass };
}
