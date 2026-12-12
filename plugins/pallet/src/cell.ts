// Where the pallet stands and how the robot talks to its tool and its signals. The pallet's
// own coordinates (pattern.ts) become the robot's here: through a work frame the user taught
// on the pallet by three points (a six-joint arm), or through a corner and a turn given as
// numbers (any robot). The lines that grip, let go and read an input differ from robot to
// robot: this file is the one place that knows them.

import type { Robot, WorkFrame } from "../../sdk";

export type V3 = [number, number, number];

/** How the pallet is placed: a taught work frame of an arm, or a corner and a turn. */
export interface Placement {
  /** The name of a work frame of the robot; null: by the numbers below. */
  frame: string | null;
  /** Robot X, Y, Z of the pallet's corner (X 0, Y 0 of the pallet), on its boards, mm. */
  x: number;
  y: number;
  z: number;
  /** How far the pallet's X is turned from the robot's X, counter-clockwise from above, degrees. */
  turn: number;
}

export const PLACEMENT: Placement = { frame: null, x: -600, y: 400, z: 100, turn: 0 };

/** A signal the program waits for or sets: none, an input of the robot, a bit of the PLC door, a variable. */
export type SignalKind = "none" | "robot" | "plc" | "variable";
export interface Signal {
  kind: SignalKind;
  /** Input or bit number, for "robot" and "plc". */
  index: number;
  /** Variable name without `#`, for "variable". */
  name: string;
}

export const NO_SIGNAL: Signal = { kind: "none", index: 0, name: "" };

export type Family = "arm" | "x2" | "x3" | "xs" | "other";

export function familyOf(robot: Pick<Robot, "model" | "arm"> | null): Family {
  if (!robot) return "other";
  if (robot.arm || robot.model === "elbot") return "arm";
  if (robot.model === "delta-x-2" || robot.model === "delta-x-1") return "x2";
  if (robot.model === "delta-x-3") return "x3";
  if (robot.model.startsWith("delta-x-s")) return "xs";
  return "other";
}

/** The tool's lines: select it once, grip, let go. From the app's End effectors table (vacuum). */
export interface ToolLines {
  select: string;
  on: string;
  off: string;
}

export const TOOL_LINES: Record<Family, ToolLines> = {
  arm: { select: "", on: "M03 D0 W1", off: "M05 D0" },
  x2: { select: "M360 E0", on: "M03", off: "M05" },
  x3: { select: "M360 E0", on: "M03 D4", off: "M05" },
  xs: { select: "", on: "M03 D0 W1", off: "M05 D0" },
  other: { select: "", on: "", off: "" },
};

/**
 * The joint move to the arm's Ready pose (the Control panel's, from its profile): the tool
 * straight down above the table. From Home the tool points out sideways, and a straight
 * move that turns it down from there passes a pose the arm cannot hold.
 */
export function readyLine(robot: Pick<Robot, "model"> | null): string {
  return robot?.model === "elbot" ? "G07 X0 Y0 Z0 W0 U-90 R0" : "";
}

/** The line that reads the robot's inputs before `#<robot>.I<n>` is looked at. */
export function readInputLine(family: Family, index: number): string {
  if (family === "arm") return "M07";
  if (family === "x3" || family === "xs") return `M07 I${index}`;
  return "";
}

/** A robot can read its own inputs from a program. */
export const canReadInputs = (family: Family) => family === "arm" || family === "x3" || family === "xs";

/** A plain name a program can put after `#`: the robot's id. */
export const plainId = (id: string) => /^[A-Za-z_][A-Za-z0-9_]*$/.test(id);

/** The condition that is true while the signal is on, or "" for none. */
export function signalOn(s: Signal, robotId: string): string {
  switch (s.kind) {
    case "robot":
      return `#${robotId}.I${s.index} == 1`;
    case "plc":
      return `#PLC.In${s.index} == 1`;
    case "variable":
      return `#${s.name} == 1`;
    default:
      return "";
  }
}

/** The condition that is true while the signal is off. */
export function signalOff(s: Signal, robotId: string): string {
  return signalOn(s, robotId).replace(/== 1$/, "== 0");
}

/** What a signal can be, for checking the page's values. */
export function signalProblem(s: Signal, family: Family, robotId: string): "robotInput" | "robotId" | "plcBit" | "variable" | null {
  if (s.kind === "robot") {
    if (!canReadInputs(family)) return "robotInput";
    if (!plainId(robotId)) return "robotId";
    if (!(Number.isInteger(s.index) && s.index >= 0 && s.index <= 15)) return "robotInput";
  }
  if (s.kind === "plc" && !(Number.isInteger(s.index) && s.index >= 0 && s.index <= 15)) return "plcBit";
  if (s.kind === "variable" && !/^[A-Za-z_][A-Za-z0-9_.]{0,39}$/.test(s.name)) return "variable";
  return null;
}

const sub = (a: V3, b: V3): V3 => [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
const cross = (a: V3, b: V3): V3 => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
const norm = (a: V3) => Math.hypot(a[0], a[1], a[2]);
const scale = (a: V3, k: number): V3 => [a[0] * k, a[1] * k, a[2] * k];

/** A frame's axes (X, Y, Z in robot coordinates) as the app works them out, or null when it cannot be used. */
export function frameAxes(f: WorkFrame): [V3, V3, V3] | null {
  const along = sub(f.xPoint, f.origin);
  const side = sub(f.planePoint, f.origin);
  if (![...f.origin, ...f.xPoint, ...f.planePoint].every(Number.isFinite) || norm(along) < 10) return null;
  const x = scale(along, 1 / norm(along));
  const up = cross(x, side);
  if (norm(up) < 10) return null;
  const z = scale(up, 1 / norm(up));
  return [x, cross(z, x), z];
}

/** A map from the pallet's mm to the robot's mm, for the preview and the reach check. */
export interface ToRobot {
  (p: V3): V3;
  /** The pallet's Z axis in robot coordinates (up from its boards). */
  up: V3;
  /** Degrees the pallet's X is turned from the robot's X, seen from above. */
  turn: number;
}

export function toRobot(place: Placement, frames: WorkFrame[]): ToRobot | null {
  if (place.frame) {
    const f = frames.find((x) => x.name.trim().toLowerCase() === place.frame!.trim().toLowerCase());
    const axes = f && frameAxes(f);
    if (!f || !axes) return null;
    const [ax, ay, az] = axes;
    const map = ((p: V3): V3 => [0, 1, 2].map((i) => f.origin[i] + ax[i] * p[0] + ay[i] * p[1] + az[i] * p[2]) as V3) as ToRobot;
    map.up = az;
    map.turn = (Math.atan2(ax[1], ax[0]) * 180) / Math.PI;
    return map;
  }
  const r = (place.turn * Math.PI) / 180;
  const [c, s] = [Math.cos(r), Math.sin(r)];
  const map = ((p: V3): V3 => [place.x + c * p[0] - s * p[1], place.y + s * p[0] + c * p[1], place.z + p[2]]) as ToRobot;
  map.up = [0, 0, 1];
  map.turn = place.turn;
  return map;
}

/** The points of `points` (robot mm) outside the robot's reach. */
export function outsideReach(robot: Robot | null, points: V3[]): number {
  const w = robot?.workspace;
  if (!w) return 0;
  return points.filter((p) => Math.hypot(p[0], p[1]) > w.radius + 0.01 || p[2] < w.zMin - 0.01 || p[2] > w.zMax + 0.01).length;
}

/** The pallet's frame is level enough for a box to be put straight down (the frame's Z within 5° of up). */
export function level(map: ToRobot): boolean {
  return map.up[2] >= Math.cos((5 * Math.PI) / 180);
}
