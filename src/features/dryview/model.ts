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

/** How fast a planned path is played back, mm/s: it has no times of its own. */
export const PLANNED_SPEED_MM_S = 100;

/**
 * A path a plugin planned (`view.show`), as a dry run with only that path, timed at
 * `PLANNED_SPEED_MM_S`, so the view and the timeline play it like a dry run. It ran nowhere:
 * no collisions are known, and an arm's joints are not worked out.
 */
export function plannedReport(
  device: DeviceId,
  name: string,
  profile: string,
  points: { x: number; y: number; z: number; tool?: boolean }[],
): DryRunReport {
  let t = 0;
  const path: DryRunPoint[] = points.map((p, i) => {
    if (i > 0) {
      const q = points[i - 1];
      t += (Math.hypot(p.x - q.x, p.y - q.y, p.z - q.z) / PLANNED_SPEED_MM_S) * 1000;
    }
    return { tMs: Math.round(t), x: p.x, y: p.y, z: p.z, tool: p.tool ?? false };
  });
  const axis = (k: "x" | "y" | "z", pick: (...v: number[]) => number) => pick(...points.map((p) => p[k]));
  const min = { x: axis("x", Math.min), y: axis("y", Math.min), z: axis("z", Math.min) };
  const max = { x: axis("x", Math.max), y: axis("y", Math.max), z: axis("z", Math.max) };
  const travel = path.slice(1).reduce((sum, p, i) => sum + Math.hypot(p.x - path[i].x, p.y - path[i].y, p.z - path[i].z), 0);
  return {
    verdict: "completed",
    simulatedMs: Math.round(t),
    realMs: 0,
    devices: [
      {
        id: device,
        name,
        profile,
        simulated: true,
        linesSent: 0,
        robot: {
          start: path[0],
          end: path[path.length - 1],
          min,
          max,
          travelMm: Math.round(travel * 10) / 10,
          movingMs: Math.round(t),
          homedAtStart: true,
          path,
        },
      },
    ],
    collisions: [],
    output: [],
    variables: [],
  };
}
