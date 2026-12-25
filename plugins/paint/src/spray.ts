// Painting a face: zig-zag passes over a rectangle of a work frame, the gun square to it at its
// stand-off, each pass a move with the gun on (`G01 … OUT D2 S50 E0`): it starts and ends past
// the edges, so the gun is at its speed over the face and goes on and off off it.

import { own, robotPrefix, type Robot } from "../../sdk";
import { checkLine, comment, num, outWords, readyLine, type Gun } from "./common";

export interface Face {
  /** The work frame of the face: its origin a corner, X along a side, the face in its XY plane. */
  frame: string | null;
  /** The face along the frame's X and Y (mm). */
  length: number;
  width: number;
  /** The width the spray covers at its stand-off, and how much passes overlap (%). */
  spray: number;
  overlap: number;
  /** The gun's distance from the face (mm). */
  standoff: number;
  /** How far each pass goes past the edges (mm): over-spray, and room to reach the speed. */
  past: number;
  along: "x" | "y";
  coats: number;
  /** Every other coat across the one before. */
  cross: boolean;
  /** Along a pass (mm/s) and how fast it gets there (mm/s²); between passes and to the face. */
  speed: number;
  accel: number;
  travel: number;
  /** Over the face before and after (mm above it). */
  clear: number;
}

export const FACE: Face = {
  frame: null,
  length: 300,
  width: 200,
  spray: 50,
  overlap: 30,
  standoff: 150,
  past: 40,
  along: "x",
  coats: 1,
  cross: false,
  speed: 150,
  accel: 1000,
  travel: 150,
  clear: 100,
};

/** A pass of the gun, in the frame (mm), in the coat it belongs to. */
export interface Pass {
  from: [number, number];
  to: [number, number];
  coat: number;
}

/** How far the gun goes before it is at its speed (the arm's half-cosine start), mm. */
export function runUp(speed: number, accel: number): number {
  return (Math.PI * speed * speed) / (4 * accel);
}

/** Passes across the face: as many as the spray needs, evenly spaced, the first and last on its edges. */
export function passCount(across: number, spray: number, overlap: number): number {
  const step = spray * (1 - overlap / 100);
  if (across <= 1e-9) return 1;
  return Math.max(2, Math.ceil(across / step - 1e-9) + 1);
}

/** The passes, coat after coat, each starting where the one before ended. */
export function passes(face: Face): Pass[] {
  const out: Pass[] = [];
  let forward = true;
  for (let coat = 0; coat < face.coats; coat++) {
    const alongX = (face.along === "x") !== (face.cross && coat % 2 === 1);
    const [along, across] = alongX ? [face.length, face.width] : [face.width, face.length];
    const n = passCount(across, face.spray, face.overlap);
    const spacing = n > 1 ? across / (n - 1) : 0;
    for (let i = 0; i < n; i++) {
      const c = n > 1 ? i * spacing : across / 2;
      const [a, b] = forward ? [-face.past, along + face.past] : [along + face.past, -face.past];
      const p = (u: number): [number, number] => (alongX ? [u, c] : [c, u]);
      out.push({ from: p(a), to: p(b), coat });
      forward = !forward;
    }
  }
  return out;
}

export type FaceProblem = "face.frame" | "face.size" | "face.spray" | "face.overlap" | "face.standoff" | "face.speed" | "face.coats" | "face.past";

export function faceProblem(face: Face, frames: string[]): FaceProblem | null {
  if (!face.frame || !frames.includes(face.frame)) return "face.frame";
  const pos = (v: number) => Number.isFinite(v) && v > 0;
  if (!(Number.isFinite(face.length) && Number.isFinite(face.width)) || face.length <= 0 || face.width < 0 || face.length > 5000 || face.width > 5000) return "face.size";
  if (!pos(face.spray) || face.spray > 1000) return "face.spray";
  if (!(face.overlap >= 0 && face.overlap < 90)) return "face.overlap";
  if (!pos(face.standoff) || !(face.clear >= 0)) return "face.standoff";
  if (!(face.past >= 0)) return "face.past";
  if (!pos(face.speed) || !pos(face.accel) || !pos(face.travel)) return "face.speed";
  if (!(Number.isInteger(face.coats) && face.coats >= 1 && face.coats <= 10)) return "face.coats";
  return null;
}

/** The comments of the program, in the user's language. */
export interface SprayWords {
  title: (length: string, width: string, passes: number, coats: number) => string;
  check: string;
  checkFail: string;
  trial: string;
  ready: string;
  standoff: string;
  clear: string;
  speed: string;
  travel: string;
  past: (runUp: string) => string;
  coat: (n: number) => string;
  pass: (n: number) => string;
  away: string;
}

/** The program that paints `face` with `gun`, the tool `tool` (by name) in use. */
export function sprayProgram(face: Face, gun: Gun, tool: string | null, robot: Robot, words: SprayWords, trial = false): string {
  const all = passes(face);
  const lines: string[] = [];
  const push = (...l: string[]) => lines.push(...l);
  push(comment(words.title(num(face.length), num(face.width), all.length, face.coats)));
  if (trial) push(comment(words.trial));
  push(comment(words.check), "");
  push(`#Standoff = ${num(face.standoff)} ${comment(words.standoff)}`);
  push(`#Clear = ${num(face.clear)} ${comment(words.clear)}`);
  push(`#Speed = ${num(face.speed)} ${comment(words.speed)}`);
  push(`#Travel = ${num(face.travel)} ${comment(words.travel)}`);
  push(comment(words.past(num(runUp(face.speed, face.accel)))));
  push("", checkLine(robot, words.checkFail));
  if (tool) push(`useTool("${tool}")`);
  if (readyLine(robot)) push(`${readyLine(robot)} ${comment(words.ready)}`);
  push(`useFrame("${face.frame}")`);
  const first = all[0];
  push(`G01 X${num(first.from[0])} Y${num(first.from[1])} Z[#Standoff + #Clear] W180 U0 V0 F[#Travel]`);
  push(`G01 Z[#Standoff]`);
  let coat = -1;
  all.forEach((p, i) => {
    if (p.coat !== coat) {
      coat = p.coat;
      if (face.coats > 1) push(comment(words.coat(coat + 1)));
    }
    if (i > 0) push(`G01 X${num(p.from[0])} Y${num(p.from[1])} F[#Travel]`);
    push(`G01 X${num(p.to[0])} Y${num(p.to[1])} F[#Speed] A${num(face.accel)} ${outWords(gun)} ${comment(words.pass(i + 1))}`);
  });
  push(`G01 Z[#Standoff + #Clear] F[#Travel] ${comment(words.away)}`, "useFrame()");
  return own(robotPrefix("Paint", robot.id), lines.join("\n") + "\n");
}
