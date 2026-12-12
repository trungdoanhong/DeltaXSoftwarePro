// What the glue and the paint programs share: the gun on an output, the tool square to the
// work frame, numbers as GScript writes them, the check line every program starts with.

import type { Robot, WorkFrame } from "../../sdk";

/** The gun: an output of the arm (or of its tool flange) switched along a move. D0, the arm's tool output, is the one the 3D view draws the trail of. */
export interface Gun {
  output: number;
  /** On the tool flange (`T1`) rather than the controller. */
  onTool: boolean;
  /** On this long before the arm starts, off this long after it stops (ms). */
  before: number;
  after: number;
}

export const GUN: Gun = { output: 0, onTool: false, before: 50, after: 0 };

/** The longest delay the robot takes before or after a move (ms). */
export const MAX_DELAY_MS = 60_000;
/** The most moves in one path, and about the longest one the arm's joint buffer plays (s). */
export const PATH_MOVES = 5000;
export const PATH_SECONDS = 50;

/** A number as a program writes it: at most 3 decimals, no trailing zeros. */
export function num(v: number): string {
  const r = Math.round(v * 1000) / 1000;
  return String(Object.is(r, -0) ? 0 : r);
}

/** `OUT D2 [T1] S50 E0`: the gun on along a move. */
export function outWords(gun: Gun): string {
  return `OUT D${Math.round(gun.output)}${gun.onTool ? " T1" : ""} S${Math.round(gun.before)} E${Math.round(gun.after)}`;
}

export function gunProblem(gun: Gun): "gun.output" | "gun.delay" | null {
  if (!(Number.isInteger(gun.output) && gun.output >= 0 && gun.output <= 255)) return "gun.output";
  const ok = (v: number) => Number.isFinite(v) && v >= 0 && v <= MAX_DELAY_MS;
  if (!ok(gun.before) || !ok(gun.after)) return "gun.delay";
  return null;
}

/** A robot this page writes for: a six-joint arm (only an arm plays a path with its gun on). */
export const isArm = (robot: Robot | null): boolean => !!robot?.arm;

/** `#robot0.Simulated == 1` lets the simulated twin run before the program was checked. */
export function checkLine(robot: Robot, fail: string): string {
  const sim = /^[A-Za-z_][A-Za-z0-9_]*$/.test(robot.id) ? ` OR #${robot.id}.Simulated == 1` : "";
  return `assert(#Checked == 1${sim}, "${fail}")`;
}

/** A comment line: words that cannot break the program. */
export const comment = (text: string) => `; ${text.replace(/[\r\n]+/g, " ")}`;

/** A frame's axes (unit X, Y, Z) and origin, robot mm; null when its points are on a line. */
export function frameAxes(f: WorkFrame): { o: number[]; x: number[]; y: number[]; z: number[] } | null {
  const sub = (a: number[], b: number[]) => a.map((v, i) => v - b[i]);
  const dot = (a: number[], b: number[]) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
  const cross = (a: number[], b: number[]) => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
  const unit = (a: number[]) => {
    const n = Math.hypot(a[0], a[1], a[2]);
    return n < 1e-6 ? null : a.map((v) => v / n);
  };
  const x = unit(sub(f.xPoint, f.origin));
  if (!x) return null;
  const p = sub(f.planePoint, f.origin);
  const y = unit(sub(p, x.map((v) => v * dot(p, x))));
  if (!y) return null;
  return { o: [...f.origin], x, y, z: cross(x, y) };
}

/** A point of the frame in robot mm. */
export function toRobot(f: WorkFrame, p: [number, number, number]): [number, number, number] | null {
  const a = frameAxes(f);
  if (!a) return null;
  return [0, 1, 2].map((i) => a.o[i] + a.x[i] * p[0] + a.y[i] * p[1] + a.z[i] * p[2]) as [number, number, number];
}

/** How far the frame's Z leans from the robot's (degrees): 0 for a level jig. */
export function tilt(f: WorkFrame): number | null {
  const a = frameAxes(f);
  return a ? (Math.acos(Math.max(-1, Math.min(1, a.z[2]))) * 180) / Math.PI : null;
}

/**
 * The Elbot's Ready pose by joint angles (`G07`): the tool straight down above the table. From
 * Home the tool points out sideways, and a straight move that turns it from there passes a
 * pose the arm cannot hold.
 */
export function readyLine(robot: Pick<Robot, "model">): string {
  return robot.model === "elbot" ? "G07 X0 Y0 Z0 W0 U-90 R0" : "";
}
