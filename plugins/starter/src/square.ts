// The square path and its program. Pure: no page, no app, so it is easy to test
// (`square.test.ts`). Keep the logic of your plugin in files like this one.

import { own, robotPrefix, type Workspace } from "../sdk";

export interface SquareSettings {
  /** Side of the square, mm. */
  size: number;
  /** Centre of the square, robot mm. */
  x: number;
  y: number;
  /** Height the tool traces the square at, robot mm (Z is negative below the robot). */
  z: number;
  /** How far above `z` the tool moves between places, mm. */
  lift: number;
  /** mm/s. */
  speed: number;
  /** How many times the square is traced. */
  laps: number;
}

export const DEFAULTS: SquareSettings = { size: 60, x: 0, y: 0, z: -400, lift: 30, speed: 100, laps: 1 };

export type Pt = [number, number];

/** The corners in the order they are visited, starting at the near left one. */
export function corners(s: SquareSettings): Pt[] {
  const h = s.size / 2;
  return [
    [s.x - h, s.y - h],
    [s.x + h, s.y - h],
    [s.x + h, s.y + h],
    [s.x - h, s.y + h],
  ];
}

/** What would take the robot out of its reach; empty when the path fits. */
export function reachProblems(s: SquareSettings, workspace: Workspace | null): ("outside" | "height")[] {
  if (!workspace) return [];
  const problems: ("outside" | "height")[] = [];
  if (corners(s).some(([x, y]) => Math.hypot(x, y) > workspace.radius)) problems.push("outside");
  const top = s.z + s.lift;
  if (s.z < workspace.zMin || s.z > workspace.zMax || top < workspace.zMin || top > workspace.zMax) problems.push("height");
  return problems;
}

/** A number as GScript writes it: at most 2 decimals, no `-0`. */
export function mm(value: number): string {
  const rounded = Math.round(value * 100) / 100;
  return String(Object.is(rounded, -0) ? 0 : rounded);
}

export interface ProgramTexts {
  title: string;
  check: string;
  workZ: string;
  safeZ: string;
  speed: string;
  assert: string;
  home: string;
}

/**
 * The GScript program that traces the square. Heights and speed are variables at the top,
 * so the user changes them in one place. Like every program the app writes, it stops at its
 * first lines until the user has checked them and ticked **Checked** next to Run,
 * except on a simulated robot (`#<robot>.Simulated`), where it runs as it is.
 */
export function squareProgram(s: SquareSettings, t: ProgramTexts, robotId: string | null): string {
  const [first, ...rest] = corners(s);
  // A robot's variables are `#<id>.<name>`; an id that is not a plain name has none.
  const simulated = robotId && /^[A-Za-z_][A-Za-z0-9_]*$/.test(robotId) ? `#${robotId}.Simulated == 1` : null;
  const lines = [
    `; ${t.title}`,
    `; ${t.check}`,
    "",
    `#WorkZ = ${mm(s.z)}          ; ${t.workZ}`,
    `#SafeZ = ${mm(s.z + s.lift)}          ; ${t.safeZ}`,
    `#Speed = ${mm(s.speed)}          ; ${t.speed}`,
    "",
    `assert(${simulated ? `#Checked == 1 OR ${simulated}` : "#Checked == 1"}, "${t.assert}")`,
    "",
    `G28          ; ${t.home}`,
    `G01 X${mm(first[0])} Y${mm(first[1])} Z[#SafeZ] F[#Speed]`,
    "G01 Z[#WorkZ]",
  ];
  for (let lap = 0; lap < Math.max(1, Math.round(s.laps)); lap++) {
    for (const [x, y] of [...rest, first]) lines.push(`G01 X${mm(x)} Y${mm(y)}`);
  }
  lines.push("G01 Z[#SafeZ]", "");
  return own(robotPrefix("Square", robotId), lines.join("\n"));
}
