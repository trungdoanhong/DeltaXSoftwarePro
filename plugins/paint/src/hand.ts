// Painting taught by hand (roadmap stage 39 (d), (e)): while the robot followed the phone, the
// tip's pose it was sent and whether Spray was held were kept about 30 times a second. Here a
// recording becomes a program: the strokes are where Spray was held; each is smoothed (the
// hand's tremble taken out), thinned to the points where it bends or turns, and played as one
// path with the gun on (`PATH BEGIN … OUT … PATH END`) at the hand's own speed; between
// strokes the gun backs off along its own axis.

import { own, robotPrefix, type Robot } from "../../sdk";
import { checkLine, comment, num, outWords, PATH_MOVES, PATH_SECONDS, readyLine, type Gun } from "./common";

export type V3 = [number, number, number];

/** One pose the robot was sent: ms since the recording began, recording frame mm and tool W U V (degrees). */
export interface Sample {
  t: number;
  p: V3;
  turn: V3 | null;
  spray: boolean;
}

export interface Recording {
  robot: string;
  /** The arm's tool in use while teaching (the poses are at its tip). */
  tool: string | null;
  /** The work frame in use while teaching (the poses are in it); null: the robot's own coordinates. */
  frame: string | null;
  /** When it was made, ms since the Unix epoch. */
  at: number;
  samples: Sample[];
}

/** About five minutes at 30 a second: a recording is kept with the page's settings (1 MB). */
export const MAX_SAMPLES = 9000;

export interface Hand {
  /** Samples averaged on each side of a point (0: none); 3 is a tenth of a second each way. */
  smooth: number;
  /** How far the program's path may stray from the smoothed one (mm). */
  tolerance: number;
  /** The program's speed, % of the hand's. */
  pace: number;
  /** How far the gun backs off along its axis between strokes (mm). */
  lift: number;
  /** Between strokes (mm/s). */
  travel: number;
  /** Shorter strokes are left out (a tap of Spray), mm. */
  minLength: number;
}

export const HAND: Hand = { smooth: 3, tolerance: 1, pace: 100, lift: 50, travel: 100, minLength: 5 };

/** The slowest and fastest a stroke is played at, mm/s, whatever the hand did. */
export const STROKE_SPEED = { min: 5, max: 500 } as const;

export interface Pose {
  p: V3;
  turn: V3 | null;
}

export interface Stroke {
  poses: Pose[];
  /** Along the smoothed stroke (mm). */
  length: number;
  /** How long the hand took (s). */
  seconds: number;
  /** The hand's speed, within STROKE_SPEED (mm/s). */
  speed: number;
}

const dist = (a: V3, b: V3) => Math.hypot(a[0] - b[0], a[1] - b[1], a[2] - b[2]);

/** An angle in (−180, 180]. */
export function wrap(a: number): number {
  const r = ((a % 360) + 360) % 360;
  return r > 180 ? r - 360 : r;
}

/** Angles made continuous along a run (181 after 179, not −179). */
function unwrap(values: number[]): number[] {
  const out: number[] = [];
  for (const v of values) {
    const last = out[out.length - 1];
    out.push(last === undefined ? v : last + wrap(v - last));
  }
  return out;
}

/** The runs of samples where Spray was held: [first, last] indices, at least two samples. */
export function sprayRuns(samples: Sample[]): [number, number][] {
  const runs: [number, number][] = [];
  let from = -1;
  samples.forEach((s, i) => {
    if (s.spray && from < 0) from = i;
    if ((!s.spray || i === samples.length - 1) && from >= 0) {
      const to = s.spray ? i : i - 1;
      if (to > from) runs.push([from, to]);
      from = -1;
    }
  });
  return runs;
}

/** Each value the mean of those within `k` of it (fewer at the ends: the ends stay put). */
function average(values: number[], k: number): number[] {
  if (k <= 0) return values.slice();
  return values.map((_, i) => {
    const r = Math.min(k, i, values.length - 1 - i);
    let sum = 0;
    for (let j = i - r; j <= i + r; j++) sum += values[j];
    return sum / (2 * r + 1);
  });
}

function smoothed(run: Sample[], k: number): Pose[] {
  const axis = (f: (s: Sample) => number) => average(run.map(f), k);
  const [x, y, z] = [axis((s) => s.p[0]), axis((s) => s.p[1]), axis((s) => s.p[2])];
  const turns = run.every((s) => s.turn) ? ([0, 1, 2] as const).map((i) => average(unwrap(run.map((s) => s.turn![i])), k)) : null;
  return run.map((_, i) => ({ p: [x[i], y[i], z[i]] as V3, turn: turns ? ([turns[0][i], turns[1][i], turns[2][i]] as V3) : null }));
}

/** How far `p` lies from the segment a–b (mm). */
function offSegment(p: V3, a: V3, b: V3): number {
  const ab: V3 = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
  const len2 = ab[0] ** 2 + ab[1] ** 2 + ab[2] ** 2;
  const u = len2 < 1e-12 ? 0 : Math.max(0, Math.min(1, ((p[0] - a[0]) * ab[0] + (p[1] - a[1]) * ab[1] + (p[2] - a[2]) * ab[2]) / len2));
  return dist(p, [a[0] + ab[0] * u, a[1] + ab[1] * u, a[2] + ab[2] * u]);
}

/** One degree of the tool's turn weighs as much as this many mm of the tip's path. */
const MM_PER_DEG = 0.5;

/**
 * The poses kept (Douglas–Peucker): the first, the last, and those the path between its
 * neighbours would miss by more than `tolerance` (mm, or the turn by tolerance / MM_PER_DEG °).
 * Turns are continuous here (unwrapped).
 */
export function thin(poses: Pose[], tolerance: number): Pose[] {
  if (poses.length <= 2) return poses.slice();
  const keep = new Array<boolean>(poses.length).fill(false);
  keep[0] = keep[poses.length - 1] = true;
  const stack: [number, number][] = [[0, poses.length - 1]];
  while (stack.length) {
    const [a, b] = stack.pop()!;
    let worst = -1;
    let at = -1;
    for (let i = a + 1; i < b; i++) {
      let off = offSegment(poses[i].p, poses[a].p, poses[b].p);
      const ta = poses[a].turn;
      const tb = poses[b].turn;
      const ti = poses[i].turn;
      if (ta && tb && ti) {
        const u = (i - a) / (b - a);
        for (let j = 0; j < 3; j++) off = Math.max(off, Math.abs(ti[j] - (ta[j] + (tb[j] - ta[j]) * u)) * MM_PER_DEG);
      }
      if (off > worst) {
        worst = off;
        at = i;
      }
    }
    if (worst > tolerance && at > 0) {
      keep[at] = true;
      stack.push([a, at], [at, b]);
    }
  }
  return poses.filter((_, i) => keep[i]);
}

const lengthOf = (poses: Pose[]) => poses.slice(1).reduce((n, q, i) => n + dist(poses[i].p, q.p), 0);

/** A stroke cut so that each piece is a path the arm plays: at most PATH_MOVES moves and about PATH_SECONDS. */
export function pieces(stroke: Stroke): Stroke[] {
  const maxLength = stroke.speed * PATH_SECONDS * 0.9;
  const out: Stroke[] = [];
  let piece: Pose[] = [stroke.poses[0]];
  let length = 0;
  const close = () => {
    out.push({ poses: piece, length, seconds: length / stroke.speed, speed: stroke.speed });
  };
  for (let i = 1; i < stroke.poses.length; i++) {
    const step = dist(stroke.poses[i - 1].p, stroke.poses[i].p);
    if (piece.length > 1 && (length + step > maxLength || piece.length >= PATH_MOVES)) {
      close();
      piece = [stroke.poses[i - 1]];
      length = 0;
    }
    piece.push(stroke.poses[i]);
    length += step;
  }
  close();
  return out;
}

/** The strokes of a recording, smoothed and thinned, in the order they were painted. */
export function strokesOf(rec: Recording, hand: Hand): Stroke[] {
  const out: Stroke[] = [];
  for (const [from, to] of sprayRuns(rec.samples)) {
    const run = rec.samples.slice(from, to + 1);
    const poses = smoothed(run, Math.max(0, Math.round(hand.smooth)));
    const length = lengthOf(poses);
    if (length < hand.minLength) continue;
    const seconds = Math.max(0, (run[run.length - 1].t - run[0].t) / 1000);
    const speed = Math.min(STROKE_SPEED.max, Math.max(STROKE_SPEED.min, seconds > 0 ? length / seconds : STROKE_SPEED.max));
    out.push({ poses: thin(poses, Math.max(0.01, hand.tolerance)), length, seconds, speed });
  }
  return out;
}

export interface HandStats {
  strokes: number;
  points: number;
  length: number;
  /** Along the strokes at their speed and the pace (s); the moves between not counted. */
  seconds: number;
  /** How long the recording lasted, and the samples in it. */
  recorded: number;
  samples: number;
}

export function handStats(rec: Recording | null, hand: Hand): HandStats {
  const samples = rec?.samples ?? [];
  const strokes = rec ? strokesOf(rec, hand) : [];
  const pace = hand.pace > 0 ? hand.pace / 100 : 1;
  return {
    strokes: strokes.length,
    points: strokes.reduce((n, s) => n + s.poses.length, 0),
    length: strokes.reduce((n, s) => n + s.length, 0),
    seconds: strokes.reduce((n, s) => n + s.length / (s.speed * pace), 0),
    recorded: samples.length > 1 ? (samples[samples.length - 1].t - samples[0].t) / 1000 : 0,
    samples: samples.length,
  };
}

export type HandProblem = "hand.none" | "hand.frame" | "hand.robot" | "hand.numbers";

export function handProblem(rec: Recording | null, hand: Hand, robot: Robot): HandProblem | null {
  if (!rec || strokesOf(rec, hand).length === 0) return "hand.none";
  if (rec.robot !== robot.id) return "hand.robot";
  if (rec.frame && !robot.frames?.some((f) => f.name === rec.frame)) return "hand.frame";
  const ok = (v: number, min: number, max: number) => Number.isFinite(v) && v >= min && v <= max;
  if (!ok(hand.smooth, 0, 30) || !ok(hand.tolerance, 0.01, 50) || !ok(hand.pace, 1, 300) || !ok(hand.lift, 0, 500) || !ok(hand.travel, 1, 1000) || !ok(hand.minLength, 0, 1000))
    return "hand.numbers";
  return null;
}

/** Where the tool points (its Z axis) for W U V, Elbot's convention R = Rz(V)·Ry(U)·Rx(W). */
export function toolAxis(turn: V3 | null): V3 {
  if (!turn) return [0, 0, -1];
  const [w, u, v] = turn.map((d) => (d * Math.PI) / 180);
  const a: V3 = [Math.sin(u) * Math.cos(w), -Math.sin(w), Math.cos(u) * Math.cos(w)];
  return [Math.cos(v) * a[0] - Math.sin(v) * a[1], Math.sin(v) * a[0] + Math.cos(v) * a[1], a[2]];
}

export interface HandWords {
  title: (strokes: number, length: string, when: string) => string;
  check: string;
  checkFail: string;
  trial: string;
  ready: string;
  pace: string;
  lift: string;
  liftUp: string;
  travel: string;
  stroke: (n: number, points: number, length: string, speed: string) => string;
  cut: (n: number) => string;
  away: string;
}

/** `X12.5 Y600 Z300 W180 U0 V0`, the turn in (−180, 180]. */
function poseWords(q: Pose): string {
  const xyz = `X${num(q.p[0])} Y${num(q.p[1])} Z${num(q.p[2])}`;
  return q.turn ? `${xyz} W${num(wrap(q.turn[0]))} U${num(wrap(q.turn[1]))} V${num(wrap(q.turn[2]))}` : xyz;
}

/** The pose backed off by #Lift along the tool's axis, the coordinates written with #Lift. */
function backedOff(q: Pose): string {
  const a = toolAxis(q.turn);
  const word = (letter: string, v: number, d: number) => {
    // Backing off is against the way the tool points.
    const k = -d;
    if (Math.abs(k) < 5e-4) return `${letter}${num(v)}`;
    return `${letter}[${num(v)} ${k < 0 ? "-" : "+"} #Lift${Math.abs(Math.abs(k) - 1) < 5e-4 ? "" : ` * ${num(Math.abs(k))}`}]`;
  };
  const xyz = `${word("X", q.p[0], a[0])} ${word("Y", q.p[1], a[1])} ${word("Z", q.p[2], a[2])}`;
  return q.turn ? `${xyz} W${num(wrap(q.turn[0]))} U${num(wrap(q.turn[1]))} V${num(wrap(q.turn[2]))}` : xyz;
}

/** The program that paints the strokes of `rec` again with `gun`, as the hand did. */
export function handProgram(rec: Recording, hand: Hand, gun: Gun, robot: Robot, words: HandWords, when: string, trial = false): string {
  const strokes = strokesOf(rec, hand);
  const total = strokes.reduce((n, s) => n + s.length, 0);
  const lines: string[] = [];
  const push = (...l: string[]) => lines.push(...l);
  push(comment(words.title(strokes.length, num(Math.round(total)), when)));
  if (trial) push(comment(words.trial));
  push(comment(words.check), "");
  push(`#Pace = ${num(hand.pace)} ${comment(words.pace)}`);
  push(`#Lift = ${num(hand.lift)} ${comment(strokes.some((s) => s.poses[0].turn) ? words.lift : words.liftUp)}`);
  push(`#Travel = ${num(hand.travel)} ${comment(words.travel)}`);
  push("", checkLine(robot, words.checkFail));
  if (rec.tool) push(`useTool("${rec.tool}")`);
  push(rec.frame ? `useFrame("${rec.frame}")` : "useFrame()");
  if (readyLine(robot)) push(`${readyLine(robot)} ${comment(words.ready)}`);
  strokes.forEach((stroke, i) => {
    push("", comment(words.stroke(i + 1, stroke.poses.length, num(Math.round(stroke.length)), num(Math.round(stroke.speed)))));
    const parts = pieces(stroke);
    if (parts.length > 1) push(comment(words.cut(parts.length)));
    const first = stroke.poses[0];
    const last = stroke.poses[stroke.poses.length - 1];
    push(`G01 ${backedOff(first)} F[#Travel]`);
    push(`G01 ${poseWords(first)}`);
    for (const part of parts) {
      push(`PATH BEGIN F[${num(stroke.speed)} * #Pace / 100] ${outWords(gun)}`);
      for (const q of part.poses.slice(1)) push(`G01 ${poseWords(q)}`);
      push("PATH END");
    }
    push(`G01 ${backedOff(last)} F[#Travel]`);
  });
  if (rec.frame) push("useFrame()");
  push("", comment(words.away));
  return own(robotPrefix("Paint", robot.id), lines.join("\n") + "\n");
}

/** A recording as kept with the page's settings: each sample `[t, x, y, z, s]` or `[t, x, y, z, s, w, u, v]`, s 1 while Spray was held. */
export interface Packed {
  /** Earlier recordings stored robot coordinates even when they named an active frame. */
  local?: boolean;
  robot: string;
  tool: string | null;
  frame: string | null;
  at: number;
  samples: number[][];
}

const r2 = (v: number) => Math.round(v * 100) / 100;

export function pack(rec: Recording): Packed {
  return {
    local: true,
    robot: rec.robot,
    tool: rec.tool,
    frame: rec.frame,
    at: rec.at,
    samples: rec.samples.map((s) => [Math.round(s.t), r2(s.p[0]), r2(s.p[1]), r2(s.p[2]), s.spray ? 1 : 0, ...(s.turn ? s.turn.map(r2) : [])]),
  };
}

export function unpack(k: Packed | null | undefined): Recording | null {
  if (!k || !Array.isArray(k.samples)) return null;
  const samples: Sample[] = [];
  for (const a of k.samples) {
    if (!Array.isArray(a) || a.length < 5 || !a.every(Number.isFinite)) continue;
    samples.push({ t: a[0], p: [a[1], a[2], a[3]], spray: a[4] === 1, turn: a.length >= 8 ? [a[5], a[6], a[7]] : null });
  }
  return { robot: String(k.robot ?? ""), tool: k.tool ?? null, frame: k.local ? k.frame ?? null : null, at: Number(k.at) || 0, samples };
}
