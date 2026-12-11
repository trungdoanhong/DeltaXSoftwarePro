// A dry run played back: one robot's path from a dry-run report, where its tool is at a given
// time, and which collisions have happened by then. Pure; the timeline and the 3D view use it.
// OWNER: ui-dryview.
import type { DeviceId, DryRunCollision, DryRunPoint, DryRunReport } from "../../api/types";

export interface Playback {
  device: DeviceId;
  durationMs: number;
  /** The path, each point with a time that never goes back. */
  points: DryRunPoint[];
  /** This robot's collisions, in the order they happened. */
  collisions: DryRunCollision[];
}

const hitTime = (c: DryRunCollision) => c.at.tMs ?? 0;

/** The path of one robot of a report, or null when the report has no path for it (fewer than 2 points). */
export function playbackOf(report: DryRunReport, device: DeviceId): Playback | null {
  const path = report.devices.find((d) => d.id === device)?.robot?.path;
  if (!path || path.length < 2) return null;
  // A point without a time stands where the one before it stood in time.
  let last = 0;
  const points = path.map((p) => {
    last = Math.max(last, p.tMs ?? last);
    return p.tMs === last ? p : { ...p, tMs: last };
  });
  const collisions = (report.collisions ?? [])
    .filter((c) => c.device === device)
    .sort((a, b) => hitTime(a) - hitTime(b));
  return { device, durationMs: Math.max(last, report.simulatedMs), points, collisions };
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
  pb: Playback,
  tMs: number,
): { x: number; y: number; z: number; tool: boolean; line: number | null; joints: number[] | null } {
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
  };
}

/** The collisions of this robot that have happened by tMs (by at.tMs; one without a time counts from the start). */
export function hitsUntil(pb: Playback, tMs: number): DryRunCollision[] {
  // The collisions are in time order: find how many have happened.
  let lo = 0;
  let hi = pb.collisions.length;
  while (lo < hi) {
    const mid = (lo + hi) >> 1;
    if (hitTime(pb.collisions[mid]) <= tMs) lo = mid + 1;
    else hi = mid;
  }
  return pb.collisions.slice(0, lo);
}
