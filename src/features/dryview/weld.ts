// A pass is visible only where the replayed tip actually follows the seam.
// All effects are functions of the timeline, including when seeking backwards.
import type { DryRunPoint } from "../../api/types";
import type { WeldPass } from "./load";

type Tip = Pick<DryRunPoint, "x" | "y" | "z">;

export function weldTrack(pass: WeldPass, path: readonly DryRunPoint[]) {
  const { start: a, end: b } = pass;
  const d = b.map((n, i) => n - a[i]);
  const length = Math.hypot(...d);
  // The core keeps samples about 1 mm apart and can round the corner
  // between travel and the seam. Find the closest sample, not an exact XYZ.
  const tolerance = Math.min(1.5, length / 4);
  const distance = (p: Tip, v: number[]) => Math.hypot(p.x - v[0], p.y - v[1], p.z - v[2]);
  // The last visit to A before the pass excludes the trip from home and any dwell at A.
  let from = -1;
  let to = -1;
  let nearestA = tolerance;
  let nearestB = tolerance;
  for (const p of path) {
    const da = distance(p, a);
    const db = distance(p, b);
    if (to < 0 && da <= nearestA) {
      from = p.tMs ?? 0;
      nearestA = da;
    }
    if (from >= 0 && db <= nearestB && (to < 0 || db < nearestB)) {
      to = p.tMs ?? 0;
      nearestB = db;
    }
  }
  if (from < 0 || to <= from) return null;
  return {
    from, to, length,
    at(t: number, p: Tip) {
      if (t < from) return { mm: 0, arc: false };
      if (t >= to) return { mm: length, arc: false };
      const k = ((p.x - a[0]) * d[0] + (p.y - a[1]) * d[1] + (p.z - a[2]) * d[2]) / (length * length);
      const onLine = k >= 0 && k < 1 && distance(p, a.map((v, i) => v + k * d[i])) <= tolerance;
      return { mm: length * Math.max(0, Math.min(1, k)), arc: onLine };
    },
  };
}
