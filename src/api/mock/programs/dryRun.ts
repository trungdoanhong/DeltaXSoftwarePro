// Mock dry run: a rough stand-in for the core's twin, enough to show the report in the UI.
// OWNER: ui-program.
//
// It walks the text line by line: G01/G1/G00/G0 moves (X Y Z, F in mm/s), M03/M04/M05 for the
// tool, G28 (home: 0.5 s, then at X0 Y0 Z-300), G04 P<ms> and delay(ms) for a wait, `#Name = number` assignments and `[#Name]` in a move.
// Moves are straight lines at F (default 200 mm/s) and are checked against the robot's table
// height and keep-out boxes. Everything else takes 10 ms. With `path`, each robot's path has a
// point where each move, wait or tool change starts and where each move ends, with its line.
import type {
  DeviceInfo,
  DryRunCollision,
  DryRunObstacle,
  DryRunPoint,
  DryRunReport,
  DryRunRequest,
  KeepOut,
} from "../../types";
import type { MotionLine } from "./motionTrace";
import { validateGScript } from "./checker";

const DEFAULT_SPEED = 200;
/** Where G28 leaves the robot, and how long it takes. */
const HOME: Xyz = [0, 0, -300];
const HOMING_MS = 500;
const PATH_POINTS = 300;
const MAX_PATH_POINTS = 3000;
const STEP_MM = 1;
const TOLERANCE_MM = 1;

type Xyz = [number, number, number];

const round = (v: number, places = 2) => Math.round(v * 10 ** places) / 10 ** places;
const point = (at: Xyz, tMs?: number): DryRunPoint => ({
  ...(tMs === undefined ? {} : { tMs: Math.round(tMs) }),
  x: round(at[0]),
  y: round(at[1]),
  z: round(at[2]),
});

function hit(at: Xyz, tableZ: number | null | undefined, box: KeepOut | null): [DryRunObstacle, number] | null {
  if (box === null) {
    if (tableZ == null) return null;
    const depth = tableZ - at[2];
    return depth > TOLERANCE_MM ? ["table", depth] : null;
  }
  const inside = at[0] >= box.xMin && at[0] <= box.xMax && at[1] >= box.yMin && at[1] <= box.yMax;
  return inside && at[2] < box.topZ ? ["keepOut", box.topZ - at[2]] : null;
}

const samePlace = (a: DryRunPoint, b: DryRunPoint) => a.x === b.x && a.y === b.y && a.z === b.z;

/**
 * At most `max` points: the ends, the points where the robot stopped or started (so that a
 * playback waits where it waited) and where the tool switched are kept first, then others
 * evenly.
 */
export function thinPath(points: DryRunPoint[], max: number): DryRunPoint[] {
  if (points.length <= max) return points;
  const last = points.length - 1;
  const anchor = points.map(
    (p, i) =>
      i === 0 ||
      i === last ||
      samePlace(p, points[i - 1]) ||
      samePlace(p, points[i + 1]) ||
      (p.tool ?? false) !== (points[i - 1].tool ?? false),
  );
  const pick = (from: number[], n: number) =>
    n <= 0 ? [] : n >= from.length ? from : Array.from({ length: n }, (_, k) => from[Math.round((k * (from.length - 1)) / Math.max(n - 1, 1))]);
  const anchors = points.map((_, i) => i).filter((i) => anchor[i]);
  const others = points.map((_, i) => i).filter((i) => !anchor[i]);
  const kept = new Set(anchors.length >= max ? pick(anchors, max) : [...anchors, ...pick(others, max - anchors.length)]);
  return points.filter((_, i) => kept.has(i));
}

export function mockDryRun(request: DryRunRequest, source: string, robot: {
  config: Pick<DeviceInfo["config"], "id" | "name" | "profile"> & { options?: DeviceInfo["config"]["options"] };
  state: { robot?: { homed: string; position: { x: number; y: number; z: number } | null } | null };
} | null, trace?: MotionLine[]): DryRunReport {
  const started = performance.now();
  const checked = validateGScript(source);
  const diagnostics = checked.diagnostics;
  const firstError = diagnostics.find((d) => d.severity === "error");
  const base = {
    simulatedMs: 0,
    devices: [],
    output: [],
    variables: [],
    diagnostics,
  };
  if (firstError) {
    return {
      ...base,
      verdict: "invalid",
      error: { code: firstError.code, message: firstError.message, line: firstError.line },
      realMs: Math.round(performance.now() - started),
    };
  }

  const state = robot?.state.robot ?? null;
  const homedAtStart = request.homed ?? state?.homed === "homed";
  let homed = homedAtStart;
  const startAt: Xyz =
    request.homed === true || !state?.position ? [...HOME] : [state.position.x, state.position.y, state.position.z];
  const notes: string[] = [];
  if (!robot) notes.push("No robot in the project: moves were walked without one.");

  const options = robot?.config.options;
  const obstacles: (KeepOut | null)[] = [
    ...(options?.tableZ == null ? [] : [null]),
    ...(options?.keepOut ?? []),
  ];
  const found = new Map<number, DryRunCollision>();
  const inside = new Set<number>();

  let at: Xyz = [...startAt];
  let min: Xyz = [...at];
  let max: Xyz = [...at];
  let t = 0;
  let moving = 0;
  let travel = 0;
  let speed = DEFAULT_SPEED;
  let tool = false;
  let toolOn = 0;
  let lines = 0;
  const path: DryRunPoint[] = request.path ? [{ ...point(at, 0), tool }] : [];
  /** A path point here and now, with the line running from now on. */
  const mark = (line: number) => {
    if (!request.path) return;
    const p: DryRunPoint = { ...point(at, t), tool, line };
    const prev = path[path.length - 1];
    // Nothing happened in between: the line that starts now replaces the one that ended.
    if (prev.tMs === p.tMs && samePlace(prev, p) && path.length > 1) path[path.length - 1] = p;
    else path.push(p);
  };
  const variables = new Map<string, DryRunReport["variables"][number]>();
  const values = new Map<string, number>();
  const limit = (request.maxSeconds ?? 300) * 1000;

  const commands = trace ?? source.split("\n").map((text, i) => ({ text, line: i + 1 }));
  for (const { line, text: raw } of commands) {
    const text = raw
      .replace(/;.*$/, "")
      .replace(/\[#([A-Za-z_][\w.]*)\]/g, (all, name: string) => String(values.get(name) ?? all))
      .trim();
    if (!text) continue;
    const assign = /^#([A-Za-z_][\w.]*)\s*=\s*(-?[\d.]+)\s*$/.exec(text);
    if (assign) {
      values.set(assign[1], Number(assign[2]));
      variables.set(assign[1], { name: assign[1], after: { type: "number", value: Number(assign[2]) } });
      t += 10;
      continue;
    }
    const move = /^G0?[01]\b/i.test(text);
    const word = (letter: string) => {
      const m = new RegExp(`\\b${letter}(-?[\\d.]+)`, "i").exec(text);
      return m ? Number(m[1]) : null;
    };
    const wait = /^G0?4\b/i.test(text) ? (word("P") ?? 0) : /^delay\s*\(\s*([\d.]+)\s*\)/i.exec(text)?.[1];
    if (move) {
      if (!homed) {
        return {
          ...base,
          verdict: "faulted",
          error: { code: "notHomed", message: "The robot must be homed before it moves.", line },
          line,
          notes: [`${robot?.config.name ?? "The robot"} starts not homed: run Home first, or try it homed.`],
          realMs: Math.round(performance.now() - started),
        };
      }
      lines++;
      speed = word("F") ?? speed;
      const to: Xyz = [word("X") ?? at[0], word("Y") ?? at[1], word("Z") ?? at[2]];
      const length = Math.hypot(to[0] - at[0], to[1] - at[1], to[2] - at[2]);
      const steps = Math.max(1, Math.ceil(length / STEP_MM));
      const ms = (length / Math.max(speed, 1)) * 1000;
      mark(line);
      for (let s = 1; s <= steps; s++) {
        const k = s / steps;
        const p: Xyz = [at[0] + (to[0] - at[0]) * k, at[1] + (to[1] - at[1]) * k, at[2] + (to[2] - at[2]) * k];
        obstacles.forEach((box, n) => {
          const got = hit(p, options?.tableZ, box);
          if (!got) {
            inside.delete(n);
            return;
          }
          const [kind, depth] = got;
          const known = found.get(n);
          if (known) {
            known.depthMm = Math.max(known.depthMm, round(depth));
            if (!inside.has(n)) known.times++;
          } else {
            found.set(n, {
              device: robot?.config.id ?? "robot0",
              with: kind,
              ...(box ? { name: box.name } : {}),
              line,
              at: point(p, t + ms * k),
              depthMm: round(depth),
              times: 1,
            });
          }
          inside.add(n);
        });
        for (let a = 0; a < 3; a++) {
          min[a] = Math.min(min[a], p[a]);
          max[a] = Math.max(max[a], p[a]);
        }
      }
      travel += length;
      moving += ms;
      t += ms;
      at = to;
      if (request.path) path.push({ ...point(at, t), tool, line });
    } else if (/^G28\b/i.test(text)) {
      lines++;
      homed = true;
      mark(line);
      t += HOMING_MS;
      at = [...HOME];
      for (let a = 0; a < 3; a++) {
        min[a] = Math.min(min[a], at[a]);
        max[a] = Math.max(max[a], at[a]);
      }
      if (request.path) path.push({ ...point(at, t), tool, line });
    } else if (/^M0?[34]\b/i.test(text)) {
      lines++;
      if (!tool) toolOn++;
      tool = true;
      mark(line);
      t += 10;
    } else if (/^M0?5\b/i.test(text)) {
      lines++;
      tool = false;
      mark(line);
      t += 10;
    } else if (wait != null) {
      if (/^G/i.test(text)) lines++;
      mark(line);
      t += Math.max(Number(wait), 0);
    } else {
      t += 10;
    }
    if (t > limit) {
      return {
        ...base,
        verdict: "timeLimit",
        line,
        simulatedMs: limit,
        realMs: Math.round(performance.now() - started),
      };
    }
  }

  min = min.map((v) => round(v)) as Xyz;
  max = max.map((v) => round(v)) as Xyz;
  return {
    verdict: "completed",
    simulatedMs: Math.round(t),
    realMs: Math.round(performance.now() - started) + 120,
    devices: robot
      ? [
          {
            id: robot.config.id,
            name: robot.config.name,
            profile: robot.config.profile,
            simulated: true,
            linesSent: lines,
            robot: {
              start: point(startAt),
              end: point(at),
              min: point(min),
              max: point(max),
              travelMm: round(travel, 1),
              toolOn,
              movingMs: Math.round(moving),
              homedAtStart,
              ...(request.path
                ? { path: thinPath(path, Math.min(Math.max(request.pathPoints ?? PATH_POINTS, 2), MAX_PATH_POINTS)) }
                : {}),
            },
          },
        ]
      : [],
    collisions: [...found.values()].sort((a, b) => (a.at.tMs ?? 0) - (b.at.tMs ?? 0)),
    output: [],
    variables: [...variables.values()],
    diagnostics,
    notes,
  };
}
