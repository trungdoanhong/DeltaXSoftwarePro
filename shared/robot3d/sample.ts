import type { DryRunPoint } from "./types";

export interface Timeline {
  durationMs: number;
  points: DryRunPoint[];
}

/** The index of the last point at or before tMs (0 when tMs is before the first one). */
function pointBefore(points: DryRunPoint[], tMs: number): number {
  let lo = 0;
  let hi = points.length - 1;
  while (lo < hi) {
    const mid = (lo + hi + 1) >> 1;
    if ((points[mid].tMs ?? 0) <= tMs) lo = mid;
    else hi = mid - 1;
  }
  return lo;
}

/** Where the tool is at tMs (clamped to 0…durationMs), linearly between the two points around it; tool and line of the earlier point. */
export function sampleAt(
  pb: Timeline,
  tMs: number,
): { x: number; y: number; z: number; tool: boolean; line: number | null; joints: number[] | null; w: number | null } {
  const t = Math.min(Math.max(Number.isFinite(tMs) ? tMs : 0, 0), pb.durationMs);
  const i = pointBefore(pb.points, t);
  const a = pb.points[i];
  const b = pb.points[i + 1];
  const ta = a.tMs ?? 0;
  const span = b ? (b.tMs ?? 0) - ta : 0;
  const k = b && span > 0 && t > ta ? Math.min((t - ta) / span, 1) : 0;
  return {
    x: b ? a.x + (b.x - a.x) * k : a.x,
    y: b ? a.y + (b.y - a.y) * k : a.y,
    z: b ? a.z + (b.z - a.z) * k : a.z,
    tool: a.tool ?? false,
    line: a.line ?? null,
    // A six-joint arm's joints, turned evenly between the two points.
    joints: a.joints ? (b?.joints ? a.joints.map((q, j) => q + (b.joints![j] - q) * k) : [...a.joints]) : null,
    // A Delta X robot's W, turned evenly too.
    w: a.w != null ? (b?.w != null ? a.w + (b.w - a.w) * k : a.w) : null,
  };
}
