// The ready-made tests: a grid of taps for the accuracy of the touch panel, lines across
// it for its linearity, and one spot tapped many times for endurance. Each is a touch
// script; the grid and the lines also give the plan a report is checked against. Pure.

import type { Px } from "./screen";
import type { Step } from "./steps";

export interface Line {
  from: Px;
  to: Px;
}

const clamp = (v: number, lo: number, hi: number) => Math.min(hi, Math.max(lo, v));

/** `count` values from `lo` to `hi`, both included (the middle when there is one). */
function spread(count: number, lo: number, hi: number): number[] {
  if (count <= 1) return [Math.round((lo + hi) / 2)];
  return Array.from({ length: count }, (_, i) => Math.round(lo + ((hi - lo) * i) / (count - 1)));
}

/**
 * A grid of `cols` by `rows` pixels, `margin` pixels inside the edges, row by row, each
 * second row backwards so the pen never crosses the screen for nothing.
 */
export function gridPoints(cols: number, rows: number, margin: number, width: number, height: number): Px[] {
  const m = clamp(margin, 0, Math.min(width, height) / 2 - 1);
  const xs = spread(cols, m, width - m);
  const ys = spread(rows, m, height - m);
  return ys.flatMap((y, row) => (row % 2 ? [...xs].reverse() : xs).map((x): Px => [x, y]));
}

/** `count` lines across the width, `count` down the height, and the two diagonals. */
export function testLines(count: number, margin: number, width: number, height: number): Line[] {
  const m = clamp(margin, 0, Math.min(width, height) / 2 - 1);
  const [l, r, t, b] = [m, width - m, m, height - m];
  const across = spread(count, t, b).map((y, i): Line => (i % 2 ? { from: [r, y], to: [l, y] } : { from: [l, y], to: [r, y] }));
  const down = spread(count, l, r).map((x, i): Line => (i % 2 ? { from: [x, b], to: [x, t] } : { from: [x, t], to: [x, b] }));
  return [...across, ...down, { from: [l, t], to: [r, b] }, { from: [r, t], to: [l, b] }];
}

export const gridSteps = (points: Px[]): Step[] => points.map(([x, y]) => ({ kind: "tap", x, y }));

export const lineSteps = (lines: Line[], ms: number): Step[] =>
  lines.map(({ from, to }) => ({ kind: "swipe", x: from[0], y: from[1], x2: to[0], y2: to[1], ms }));

/** One spot tapped `times` times, with `gap` ms between two taps. */
export function enduranceSteps(spot: Px, times: number, gap: number): Step[] {
  const steps: Step[] = [{ kind: "repeat", times }, { kind: "tap", x: spot[0], y: spot[1] }];
  if (gap > 0) steps.push({ kind: "wait", ms: gap });
  steps.push({ kind: "end" });
  return steps;
}
