// A touch script: the steps a finger would make on the screen, in the screen's pixels, with
// waits, typed text, camera checks and repeated blocks. Pure.

import type { Px } from "./screen";

export type Step =
  | { kind: "tap"; x: number; y: number }
  | { kind: "doubleTap"; x: number; y: number }
  | { kind: "longPress"; x: number; y: number; ms: number }
  | { kind: "swipe"; x: number; y: number; x2: number; y2: number; ms: number }
  | { kind: "drag"; x: number; y: number; x2: number; y2: number; hold: number; ms: number }
  | { kind: "wait"; ms: number }
  | { kind: "type"; text: string }
  | { kind: "check"; job: string; expect: "found" | "pass" | "text"; text: string; onFail: "stop" | "count"; log: boolean }
  | { kind: "repeat"; times: number }
  | { kind: "end" };

export type StepKind = Step["kind"];

export const POINT_KINDS = ["tap", "doubleTap", "longPress", "swipe", "drag"] as const;
export type PointKind = (typeof POINT_KINDS)[number];

/** The keys of an on-screen keyboard the pen was shown: `q`, `p` and the space bar, and Enter when wanted. */
export interface Keyboard {
  q: Px | null;
  p: Px | null;
  space: Px | null;
  enter: Px | null;
}

export const NO_KEYBOARD: Keyboard = { q: null, p: null, space: null, enter: null };

const ROWS = ["qwertyuiop", "asdfghjkl", "zxcvbnm"];
/** How far each row of letters starts to the right of `q`, in keys. */
const OFFSET = [0, 0.5, 1.5];

/**
 * The middle of a key in pixels, on a QWERTY keyboard laid out from `q`, `p` and the space
 * bar: ten keys from `q` to `p`, three rows of letters, the space bar in the fourth row.
 * Capitals are typed as small letters. Null for a key the keyboard does not have.
 */
export function keyAt(keyboard: Keyboard, char: string): Px | null {
  if (char === "\n") return keyboard.enter;
  const { q, p, space } = keyboard;
  if (!q || !p || !space) return null;
  if (char === " ") return space;
  const key = char.toLowerCase();
  const row = ROWS.findIndex((r) => r.includes(key));
  if (row < 0 || key.length !== 1) return null;
  const col = ROWS[row].indexOf(key) + OFFSET[row];
  const pitch: Px = [(p[0] - q[0]) / 9, (p[1] - q[1]) / 9];
  // The space bar sits under the middle of the first row, three rows down.
  const middle: Px = [q[0] + pitch[0] * 4.5, q[1] + pitch[1] * 4.5];
  const down: Px = [(space[0] - middle[0]) / 3, (space[1] - middle[1]) / 3];
  return [Math.round(q[0] + pitch[0] * col + down[0] * row), Math.round(q[1] + pitch[1] * col + down[1] * row)];
}

/** The characters of `text` the keyboard cannot type, each once. */
export function untypable(keyboard: Keyboard, text: string): string[] {
  return [...new Set([...text].filter((c) => keyAt(keyboard, c) === null))];
}

/** The pixels a step touches, in order. */
export function stepPixels(step: Step, keyboard: Keyboard): Px[] {
  switch (step.kind) {
    case "tap":
    case "doubleTap":
    case "longPress":
      return [[step.x, step.y]];
    case "swipe":
    case "drag":
      return [
        [step.x, step.y],
        [step.x2, step.y2],
      ];
    case "type":
      return [...step.text].map((c) => keyAt(keyboard, c)).filter((p): p is Px => p !== null);
    default:
      return [];
  }
}

export type StepProblem = "offScreen" | "time" | "noKeyboard" | "untypable" | "empty" | "noJob" | "noText" | "times" | "unclosed" | "strayEnd";

/** Longest time one step may take: a touch held longer is a test of its own. */
export const MAX_MS = 600_000;
export const MAX_TIMES = 100_000;

/** What is wrong with each step (by its index); an empty list when the script can be written. */
export function stepProblems(steps: Step[], keyboard: Keyboard, width: number, height: number): { index: number; problem: StepProblem }[] {
  const found: { index: number; problem: StepProblem }[] = [];
  const open: number[] = [];
  const time = (ms: number) => Number.isFinite(ms) && ms >= 0 && ms <= MAX_MS;
  steps.forEach((step, index) => {
    const add = (problem: StepProblem) => found.push({ index, problem });
    if (stepPixels(step, keyboard).some(([x, y]) => !(x >= 0 && x <= width && y >= 0 && y <= height))) add("offScreen");
    switch (step.kind) {
      case "longPress":
      case "wait":
        if (!time(step.ms)) add("time");
        break;
      case "swipe":
        if (!time(step.ms) || step.ms < 1) add("time");
        break;
      case "drag":
        if (!time(step.ms) || step.ms < 1 || !time(step.hold)) add("time");
        break;
      case "type":
        if (step.text === "") add("empty");
        else if (!keyboard.q || !keyboard.p || !keyboard.space) add("noKeyboard");
        else if (untypable(keyboard, step.text).length > 0) add("untypable");
        break;
      case "check":
        if (!/^[^"\r\n]{1,80}$/.test(step.job.trim())) add("noJob");
        if (step.expect === "text" && !/^[^"\r\n]{1,200}$/.test(step.text)) add("noText");
        break;
      case "repeat":
        if (!Number.isInteger(step.times) || step.times < 1 || step.times > MAX_TIMES) add("times");
        open.push(index);
        break;
      case "end":
        if (open.pop() === undefined) add("strayEnd");
        break;
    }
  });
  for (const index of open) found.push({ index, problem: "unclosed" });
  return found.sort((a, b) => a.index - b.index);
}

/** How many times the pen goes down in one run of the script. */
export function touchCount(steps: Step[], keyboard: Keyboard): number {
  const stack = [{ times: 1, count: 0 }];
  for (const step of steps) {
    const top = stack[stack.length - 1];
    if (step.kind === "repeat") stack.push({ times: Math.max(1, step.times), count: 0 });
    else if (step.kind === "end") {
      if (stack.length > 1) {
        const block = stack.pop()!;
        stack[stack.length - 1].count += block.count * block.times;
      }
    } else if (step.kind === "doubleTap") top.count += 2;
    else if (step.kind === "type") top.count += stepPixels(step, keyboard).length;
    else if (step.kind !== "wait" && step.kind !== "check") top.count += 1;
  }
  while (stack.length > 1) {
    const block = stack.pop()!;
    stack[stack.length - 1].count += block.count * block.times;
  }
  return stack[0].count;
}
