// Where the paper is: from its size and middle on the robot, or from three corners the pen
// was taken to. A drawing is made on the paper (mm, middle 0, Y up) and turned into robot
// millimetres here; the paper's height at any point comes from the plane through the
// corners. Pure.

import type { Pt } from "./patterns";

export interface P3 {
  x: number;
  y: number;
  z: number;
}

export interface Paper {
  /** mm. */
  width: number;
  height: number;
  /** The middle of the paper on the robot, robot mm. */
  center: Pt;
  /** Direction of the paper's width on the robot, radians counter-clockwise from +X. */
  angle: number;
  /** The height of the paper's surface: z(x, y) = z0 + sx·(x − cx) + sy·(y − cy). */
  z0: number;
  sx: number;
  sy: number;
}

export const SIZES = {
  A6: [105, 148],
  A5: [148, 210],
  A4: [210, 297],
  A3: [297, 420],
  Letter: [216, 279],
} as const;
export type SizeName = keyof typeof SIZES;

/** A level sheet laid with its width along X (or turned by `degrees`). */
export function placedPaper(width: number, height: number, center: Pt, degrees: number, z: number): Paper {
  return { width, height, center, angle: (degrees * Math.PI) / 180, z0: z, sx: 0, sy: 0 };
}

/**
 * The sheet through three corners: `a` the near left, `b` the near right (along the width),
 * `c` the far left (along the height). `c` need not be square to `a`→`b`: the height is its
 * distance from that edge. Null when the three points do not make a sheet.
 */
export function cornersPaper(a: P3, b: P3, c: P3): Paper | null {
  const ux = b.x - a.x, uy = b.y - a.y;
  const width = Math.hypot(ux, uy);
  if (width < 10) return null;
  const [ex, ey] = [ux / width, uy / width];
  // The height runs to the left of a→b; C must be on that side.
  const height = -ey * (c.x - a.x) + ex * (c.y - a.y);
  if (height < 10) return null;
  const center: Pt = [a.x + (ex * width) / 2 - (ey * height) / 2, a.y + (ey * width) / 2 + (ex * height) / 2];
  // The plane through the three points.
  const [v1, v2] = [[b.x - a.x, b.y - a.y, b.z - a.z], [c.x - a.x, c.y - a.y, c.z - a.z]];
  const n = [v1[1] * v2[2] - v1[2] * v2[1], v1[2] * v2[0] - v1[0] * v2[2], v1[0] * v2[1] - v1[1] * v2[0]];
  if (Math.abs(n[2]) < 1e-9) return null;
  const sx = -n[0] / n[2];
  const sy = -n[1] / n[2];
  const z0 = a.z + sx * (center[0] - a.x) + sy * (center[1] - a.y);
  return { width, height, center, angle: Math.atan2(ey, ex), z0, sx, sy };
}

/** A point of the paper (mm from its middle, Y towards the far edge) in robot mm. */
export function toRobot(paper: Paper, [x, y]: Pt): Pt {
  const [c, s] = [Math.cos(paper.angle), Math.sin(paper.angle)];
  return [round(paper.center[0] + x * c - y * s), round(paper.center[1] + x * s + y * c)];
}

/** The paper's surface height at a robot point. */
export function surfaceZ(paper: Paper, [x, y]: Pt): number {
  return paper.z0 + paper.sx * (x - paper.center[0]) + paper.sy * (y - paper.center[1]);
}

/** The four corners in robot mm, near left first, counter-clockwise. */
export function paperCorners(paper: Paper): Pt[] {
  const [w, h] = [paper.width / 2, paper.height / 2];
  return [toRobot(paper, [-w, -h]), toRobot(paper, [w, -h]), toRobot(paper, [w, h]), toRobot(paper, [-w, h])];
}

/** The highest point of the surface: the travel height must clear it. */
export function highestZ(paper: Paper): number {
  return Math.max(...paperCorners(paper).map((p) => surfaceZ(paper, p)));
}

/** How far the paper leans, in mm of height across its width and height. */
export function tilt(paper: Paper): number {
  const z = paperCorners(paper).map((p) => surfaceZ(paper, p));
  return Math.max(...z) - Math.min(...z);
}

function round(value: number): number {
  const r = Math.round(value * 100) / 100;
  return Object.is(r, -0) ? 0 : r;
}
