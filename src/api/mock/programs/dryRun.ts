// Mock dry run: a rough stand-in for the core's twin, enough to show the report in the UI.
// OWNER: ui-program.
//
// It walks the text line by line: G01/G1/G00/G0 moves (X Y Z, F in mm/s), M03/M05 for the
// tool, `#Name = number` assignments and `[#Name]` in a move. Moves are straight lines at F (default 200 mm/s) and are
// checked against the robot's table height and keep-out boxes. Everything else takes 10 ms.
import type {
  DeviceInfo,
  DryRunCollision,
  DryRunObstacle,
  DryRunPoint,
  DryRunReport,
  DryRunRequest,
  KeepOut,
} from "../../types";
import { validateGScript } from "./checker";

const DEFAULT_SPEED = 200;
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

export function mockDryRun(request: DryRunRequest, source: string, robot: DeviceInfo | null): DryRunReport {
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
  const homed = request.homed ?? state?.homed === "homed";
  const startAt: Xyz =
    request.homed === true || !state?.position ? [0, 0, -300] : [state.position.x, state.position.y, state.position.z];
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
  const variables: DryRunReport["variables"] = [];
  const values = new Map<string, number>();
  const limit = (request.maxSeconds ?? 300) * 1000;

  const textLines = source.split("\n");
  for (let i = 0; i < textLines.length; i++) {
    const line = i + 1;
    const text = textLines[i]
      .replace(/;.*$/, "")
      .replace(/\[#([A-Za-z_][\w.]*)\]/g, (all, name: string) => String(values.get(name) ?? all))
      .trim();
    if (!text) continue;
    const assign = /^#([A-Za-z_][\w.]*)\s*=\s*(-?[\d.]+)\s*$/.exec(text);
    if (assign) {
      values.set(assign[1], Number(assign[2]));
      variables.push({ name: assign[1], after: { type: "number", value: Number(assign[2]) } });
      t += 10;
      continue;
    }
    const move = /^G0?[01]\b/i.test(text);
    const word = (letter: string) => {
      const m = new RegExp(`\\b${letter}(-?[\\d.]+)`, "i").exec(text);
      return m ? Number(m[1]) : null;
    };
    if (move) {
      if (!homed) {
        return {
          ...base,
          verdict: "faulted",
          error: { code: "notHomed", message: "The robot must be homed before it moves.", line },
          line,
          notes: ["robot0 starts not homed: run Home first, or try it homed."],
          realMs: Math.round(performance.now() - started),
        };
      }
      lines++;
      speed = word("F") ?? speed;
      const to: Xyz = [word("X") ?? at[0], word("Y") ?? at[1], word("Z") ?? at[2]];
      const length = Math.hypot(to[0] - at[0], to[1] - at[1], to[2] - at[2]);
      const steps = Math.max(1, Math.ceil(length / STEP_MM));
      const ms = (length / Math.max(speed, 1)) * 1000;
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
      if (request.path) path.push({ ...point(at, t), tool });
    } else if (/^M0?3\b/i.test(text)) {
      lines++;
      if (!tool) toolOn++;
      tool = true;
      t += 10;
    } else if (/^M0?5\b/i.test(text)) {
      lines++;
      tool = false;
      t += 10;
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
              homedAtStart: homed,
              ...(request.path ? { path } : {}),
            },
          },
        ]
      : [],
    collisions: [...found.values()].sort((a, b) => (a.at.tMs ?? 0) - (b.at.tMs ?? 0)),
    output: [],
    variables,
    diagnostics,
    notes,
  };
}
