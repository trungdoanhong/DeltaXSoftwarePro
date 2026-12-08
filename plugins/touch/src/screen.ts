// Where the screen is on the robot. The pen is taken to three spots of the screen whose
// pixel coordinates are known (its corners, or three touches the phone reports); the map
// from pixels to robot millimetres, with the screen's height at every pixel, goes through
// them. A screen that is turned or tilted is followed as it lies. Pure.

export interface P3 {
  x: number;
  y: number;
  z: number;
}

export type Px = [number, number];

/** A spot of the screen the pen was taken to. */
export interface Mark {
  px: Px;
  at: P3 | null;
}

/** The screen on the robot: its top left pixel, top right and bottom left, in robot mm. */
export interface Screen {
  width: number;
  height: number;
  a: P3;
  b: P3;
  c: P3;
}

export type ScreenProblem = "missing" | "line" | "small" | "mirrored" | "skew" | "stretch";

const sub = (p: P3, q: P3): P3 => ({ x: p.x - q.x, y: p.y - q.y, z: p.z - q.z });
const mix = (o: P3, u: P3, s: number, v: P3, t: number): P3 => ({
  x: o.x + u.x * s + v.x * t,
  y: o.y + u.y * s + v.y * t,
  z: o.z + u.z * s + v.z * t,
});

/** Two decimals, never -0: how positions are written in a program. */
export function mm(value: number): number {
  const r = Math.round(value * 100) / 100;
  return Object.is(r, -0) ? 0 : r;
}

/**
 * The screen through three marks, or null when a mark is not taught or their pixels lie on
 * one line. `width` and `height` are the screen's size in pixels.
 */
export function screenFrom(marks: Mark[], width: number, height: number): Screen | null {
  if (marks.length < 3 || !(width > 0) || !(height > 0)) return null;
  const [m0, m1, m2] = marks;
  if (!m0.at || !m1.at || !m2.at) return null;
  const [d1x, d1y] = [m1.px[0] - m0.px[0], m1.px[1] - m0.px[1]];
  const [d2x, d2y] = [m2.px[0] - m0.px[0], m2.px[1] - m0.px[1]];
  const det = d1x * d2y - d1y * d2x;
  if (Math.abs(det) < 1) return null;
  const [r1, r2] = [sub(m1.at, m0.at), sub(m2.at, m0.at)];
  // One pixel to the right (u) and one pixel down (v), in robot mm.
  const u = mix({ x: 0, y: 0, z: 0 }, r1, d2y / det, r2, -d1y / det);
  const v = mix({ x: 0, y: 0, z: 0 }, r1, -d2x / det, r2, d1x / det);
  const a = mix(m0.at, u, -m0.px[0], v, -m0.px[1]);
  const round = (p: P3): P3 => ({ x: mm(p.x), y: mm(p.y), z: mm(p.z) });
  return { width, height, a: round(a), b: round(mix(a, u, width, v, 0)), c: round(mix(a, u, 0, v, height)) };
}

/** A pixel of the screen in robot mm (its surface). */
export function toRobot(s: Screen, [px, py]: Px): P3 {
  return mix(s.a, sub(s.b, s.a), px / s.width, sub(s.c, s.a), py / s.height);
}

export interface ScreenShape {
  /** The screen's size on the robot, mm. */
  widthMm: number;
  heightMm: number;
  /** mm for one pixel, along the width and the height. */
  pitchX: number;
  pitchY: number;
  /** How far the two edges are from square, degrees. */
  skew: number;
  /** Highest and lowest point of the surface, robot mm. */
  top: number;
  bottom: number;
  /** Seen from above, the pixels run the wrong way round. */
  mirrored: boolean;
}

export function shape(s: Screen): ScreenShape {
  const [u, v] = [sub(s.b, s.a), sub(s.c, s.a)];
  const [w, h] = [Math.hypot(u.x, u.y), Math.hypot(v.x, v.y)];
  const cos = w > 0 && h > 0 ? (u.x * v.x + u.y * v.y) / (w * h) : 1;
  const d = mix(s.a, u, 1, v, 1);
  const z = [s.a.z, s.b.z, s.c.z, d.z];
  return {
    widthMm: w,
    heightMm: h,
    pitchX: w / s.width,
    pitchY: h / s.height,
    skew: Math.abs(90 - (Math.acos(Math.max(-1, Math.min(1, cos))) * 180) / Math.PI),
    top: Math.max(...z),
    bottom: Math.min(...z),
    // Pixel X to the right and Y down: seen from above (Z up) that turn is clockwise.
    mirrored: u.x * v.y - u.y * v.x > 0,
  };
}

/** What is wrong with the marks: nothing to build on, or a screen that cannot be right. */
export function screenProblems(marks: Mark[], width: number, height: number): ScreenProblem[] {
  if (marks.length < 3 || marks.some((m) => !m.at)) return ["missing"];
  const s = screenFrom(marks, width, height);
  if (!s) return ["line"];
  const k = shape(s);
  const problems: ScreenProblem[] = [];
  if (k.widthMm < 10 || k.heightMm < 10) problems.push("small");
  if (k.mirrored) problems.push("mirrored");
  if (k.skew > 3) problems.push("skew");
  // Pixels are square: the two pitches agree.
  if (Math.abs(k.pitchX - k.pitchY) > 0.05 * Math.max(k.pitchX, k.pitchY)) problems.push("stretch");
  return problems;
}

/** The marks at three corners of a screen of this size: top left, top right, bottom left. */
export function cornerPixels(width: number, height: number): Px[] {
  return [
    [0, 0],
    [width, 0],
    [0, height],
  ];
}
