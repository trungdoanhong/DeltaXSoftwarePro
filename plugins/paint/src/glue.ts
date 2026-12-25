// Glue along a drawing: the strokes of a DXF or SVG file (read by the app, in mm), placed on a
// work frame (a jig) or on the robot's own table, each laid as one path with the gun on
// (`PATH BEGIN F20 OUT D2 … PATH END`): the arm goes round it without stopping at its points.

import { own, robotPrefix, type Robot } from "../../sdk";
import { checkLine, comment, num, outWords, readyLine, PATH_MOVES, PATH_SECONDS, type Gun } from "./common";

export type Pt = [number, number];

export interface Bead {
  /** The work frame of the jig; null: the robot's own coordinates. */
  frame: string | null;
  /** The drawing: its file, its strokes as read (mm, centred on 0, Y up), its width. */
  file: string;
  strokes: Pt[][];
  width: number;
  /** Where its centre goes (mm in the frame) and its turn about the frame's Z (degrees). */
  x: number;
  y: number;
  turn: number;
  /** The part's top in the frame (or the robot's Z), and the nozzle over it (mm). */
  top: number;
  gap: number;
  /** Over the part between strokes (mm above the nozzle's height). */
  clear: number;
  /** Along the bead and between strokes (mm/s). */
  speed: number;
  travel: number;
}

export const BEAD: Bead = {
  frame: null,
  file: "",
  strokes: [],
  width: 100,
  x: 0,
  y: 0,
  turn: 0,
  top: 0,
  gap: 2,
  clear: 30,
  speed: 20,
  travel: 150,
};

/** Points closer than this are one point (mm). */
const SAME_MM = 0.05;

/** The strokes where they go, in the frame: turned, moved, short steps dropped. */
export function placed(bead: Bead): Pt[][] {
  const a = (bead.turn * Math.PI) / 180;
  const [c, s] = [Math.cos(a), Math.sin(a)];
  const out: Pt[][] = [];
  for (const stroke of bead.strokes) {
    const pts: Pt[] = [];
    for (const [x, y] of stroke) {
      const p: Pt = [bead.x + c * x - s * y, bead.y + s * x + c * y];
      const last = pts[pts.length - 1];
      if (!last || Math.hypot(p[0] - last[0], p[1] - last[1]) >= SAME_MM) pts.push(p);
    }
    if (pts.length >= 2) out.push(pts);
  }
  return out;
}

export const strokeLength = (s: readonly Pt[]) => s.slice(1).reduce((n, p, i) => n + Math.hypot(p[0] - s[i][0], p[1] - s[i][1]), 0);

/** Strokes in the order the gun lays them: from (0, 0), always the nearest start or end next (a stroke may be laid backwards). */
export function ordered(strokes: Pt[][]): Pt[][] {
  const left = strokes.map((s) => s.slice());
  const out: Pt[][] = [];
  let at: Pt = [0, 0];
  while (left.length) {
    let best = 0;
    let flip = false;
    let d = Infinity;
    left.forEach((s, i) => {
      const a = Math.hypot(s[0][0] - at[0], s[0][1] - at[1]);
      const b = Math.hypot(s[s.length - 1][0] - at[0], s[s.length - 1][1] - at[1]);
      if (a < d) [d, best, flip] = [a, i, false];
      if (b < d) [d, best, flip] = [b, i, true];
    });
    const s = left.splice(best, 1)[0];
    if (flip) s.reverse();
    out.push(s);
    at = s[s.length - 1];
  }
  return out;
}

/** A stroke cut where the arm's joint buffer would run out: at most PATH_MOVES moves and about PATH_SECONDS at the bead's speed. */
export function pieces(stroke: Pt[], speed: number): Pt[][] {
  const maxLength = speed * PATH_SECONDS;
  const out: Pt[][] = [];
  let piece: Pt[] = [stroke[0]];
  let length = 0;
  for (let i = 1; i < stroke.length; i++) {
    const step = Math.hypot(stroke[i][0] - stroke[i - 1][0], stroke[i][1] - stroke[i - 1][1]);
    if (piece.length > 1 && (piece.length > PATH_MOVES || length + step > maxLength)) {
      out.push(piece);
      piece = [stroke[i - 1]];
      length = 0;
    }
    piece.push(stroke[i]);
    length += step;
  }
  out.push(piece);
  return out;
}

export interface BeadStats {
  strokes: number;
  points: number;
  length: number;
  /** Strokes cut in more than one path (the gun goes off and on where they are cut). */
  cut: number;
  /** Seconds along the beads at their speed (corners and moves between them not counted). */
  seconds: number;
}

export function beadStats(bead: Bead): BeadStats {
  const strokes = placed(bead);
  const length = strokes.reduce((n, s) => n + strokeLength(s), 0);
  return {
    strokes: strokes.length,
    points: strokes.reduce((n, s) => n + s.length, 0),
    length,
    cut: strokes.filter((s) => pieces(s, bead.speed).length > 1).length,
    seconds: bead.speed > 0 ? length / bead.speed : 0,
  };
}

export type BeadProblem = "bead.file" | "bead.frame" | "bead.size" | "bead.height" | "bead.speed";

export function beadProblem(bead: Bead, frames: string[]): BeadProblem | null {
  if (placed(bead).length === 0) return "bead.file";
  if (bead.frame && !frames.includes(bead.frame)) return "bead.frame";
  const fin = (v: number) => Number.isFinite(v);
  if (!(fin(bead.width) && bead.width > 0 && bead.width <= 5000) || ![bead.x, bead.y, bead.turn].every(fin)) return "bead.size";
  if (!fin(bead.top) || !(bead.gap >= 0) || !(bead.clear > 0)) return "bead.height";
  if (!(bead.speed > 0) || !(bead.travel > 0)) return "bead.speed";
  return null;
}

export interface GlueWords {
  title: (file: string, strokes: number, length: string) => string;
  check: string;
  checkFail: string;
  trial: string;
  ready: string;
  top: string;
  gap: string;
  clear: string;
  speed: string;
  travel: string;
  stroke: (n: number, points: number, length: string) => string;
  cut: (n: number) => string;
  away: string;
}

/** The program that lays the beads of `bead` with `gun`, the tool `tool` (by name) in use. */
export function glueProgram(bead: Bead, gun: Gun, tool: string | null, robot: Robot, words: GlueWords, trial = false): string {
  const strokes = ordered(placed(bead));
  const total = strokes.reduce((n, s) => n + strokeLength(s), 0);
  const lines: string[] = [];
  const push = (...l: string[]) => lines.push(...l);
  push(comment(words.title(bead.file || "?", strokes.length, num(Math.round(total)))));
  if (trial) push(comment(words.trial));
  push(comment(words.check), "");
  push(`#Top = ${num(bead.top)} ${comment(words.top)}`);
  push(`#Gap = ${num(bead.gap)} ${comment(words.gap)}`);
  push(`#Clear = ${num(bead.clear)} ${comment(words.clear)}`);
  push(`#Speed = ${num(bead.speed)} ${comment(words.speed)}`);
  push(`#Travel = ${num(bead.travel)} ${comment(words.travel)}`);
  push("", checkLine(robot, words.checkFail));
  if (tool) push(`useTool("${tool}")`);
  if (readyLine(robot)) push(`${readyLine(robot)} ${comment(words.ready)}`);
  if (bead.frame) push(`useFrame("${bead.frame}")`);
  const xy = (p: Pt) => `X${num(p[0])} Y${num(p[1])}`;
  strokes.forEach((stroke, i) => {
    push("", comment(words.stroke(i + 1, stroke.length, num(Math.round(strokeLength(stroke))))));
    const parts = pieces(stroke, bead.speed);
    if (parts.length > 1) push(comment(words.cut(parts.length)));
    const turn = i === 0 ? " W180 U0 V0" : "";
    push(`G01 ${xy(stroke[0])} Z[#Top + #Gap + #Clear]${turn} F[#Travel]`);
    push(`G01 Z[#Top + #Gap]`);
    for (const part of parts) {
      push(`PATH BEGIN F[#Speed] ${outWords(gun)}`);
      for (const p of part.slice(1)) push(`G01 ${xy(p)}`);
      push("PATH END");
    }
    push(`G01 Z[#Top + #Gap + #Clear] F[#Travel]`);
  });
  push("", comment(words.away));
  if (bead.frame) push("useFrame()");
  return own(robotPrefix("Paint", robot.id), lines.join("\n") + "\n");
}
