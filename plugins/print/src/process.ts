// What happens around the layers: hooks at the start, before and after layers, at the end,
// each a list of steps. A step waits, waits for an input, sets a variable (a flow or a speed
// for the next layers, from a formula), shows a message, waits for the operator, lifts the
// robot on a slider, or is GScript of the user's. They become plain GScript in the program,
// so it still works without the page. Pure.

import type { Dialect } from "./machine";

export type HookAt = "start" | "layerStart" | "layerEnd" | "end";
export const HOOKS: HookAt[] = ["start", "layerStart", "layerEnd", "end"];

export type Step =
  | { kind: "wait"; seconds: number }
  | { kind: "input"; pin: number; value: 0 | 1; timeout: number }
  | { kind: "set"; name: string; value: string }
  | { kind: "message"; text: string }
  | { kind: "operator"; text: string }
  | { kind: "lift"; device: string; mm: number; start: number }
  | { kind: "gscript"; text: string };

export type StepKind = Step["kind"];
export const STEP_KINDS: StepKind[] = ["wait", "input", "set", "message", "operator", "lift", "gscript"];

export interface Hook {
  at: HookAt;
  /** Layer hooks: every this many layers, from layer `from` (1 = the first). */
  every: number;
  from: number;
  enabled: boolean;
  steps: Step[];
}

export function newStep(kind: StepKind): Step {
  switch (kind) {
    case "wait":
      return { kind, seconds: 30 };
    case "input":
      return { kind, pin: 0, value: 1, timeout: 60 };
    case "set":
      return { kind, name: "Flow", value: "#Flow" };
    case "message":
      return { kind, text: "" };
    case "operator":
      return { kind, text: "" };
    case "lift":
      return { kind, device: "slider0", mm: 50, start: 0 };
    case "gscript":
      return { kind, text: "" };
  }
}

/** Whether a layer hook runs after (or before) layer `n` (1-based). */
export function hookRuns(hook: Hook, n: number): boolean {
  if (!hook.enabled) return false;
  if (hook.at === "start" || hook.at === "end") return true;
  const every = Math.max(1, Math.round(hook.every));
  const from = Math.max(1, Math.round(hook.from));
  return n >= from && (n - from) % every === 0;
}

/** How far the robot has been lifted (mm) before layer `n` starts: lifts run after layers. */
export function liftBefore(hooks: Hook[], n: number): number {
  let total = 0;
  for (const h of hooks) {
    if (h.at !== "layerEnd") continue;
    const mm = h.steps.reduce((s, st) => (st.kind === "lift" ? s + st.mm : s), 0);
    if (!mm) continue;
    for (let k = 1; k < n; k++) if (hookRuns(h, k)) total += mm;
  }
  return total;
}

export interface StepTexts {
  waitInput: string;
  inputTimeout: string;
  operator: string;
  lift: string;
}

const NAME = /^[A-Za-z_][A-Za-z0-9_]*$/;
const quote = (s: string) => s.replace(/["\r\n]/g, " ");

export type StepProblem = "inputNumber" | "inputRobot" | "name" | "device" | "lift" | "seconds";

export function stepProblems(step: Step, d: Dialect): StepProblem[] {
  switch (step.kind) {
    case "wait":
      return step.seconds >= 0 && step.seconds <= 86400 ? [] : ["seconds"];
    case "input":
      return d.inputs.includes(step.pin) ? (step.timeout > 0 && step.timeout <= 86400 ? [] : ["seconds"]) : ["inputNumber"];
    case "set":
      return NAME.test(step.name) && step.value.trim() ? [] : ["name"];
    case "lift":
      return [...(NAME.test(step.device) ? [] : (["device"] as const)), ...(step.mm > 0 && step.mm <= 1000 ? [] : (["lift"] as const))];
    default:
      return [];
  }
}

/** The GScript of a step. `robot` is the robot's id (a plain name). */
export function stepLines(step: Step, d: Dialect, robot: string, t: StepTexts): string[] {
  switch (step.kind) {
    case "wait":
      return [`G04 P${Math.round(step.seconds * 1000)}`];
    case "input": {
      const read = d.readInput(step.pin);
      const v = `#${robot}.I${step.pin}`;
      return [
        `; ${t.waitInput} I${step.pin} = ${step.value}`,
        "#Waited = 0",
        read,
        `WHILE ${v} != ${step.value}`,
        `    assert(#Waited < ${Math.round(step.timeout * 1000)}, "${quote(t.inputTimeout)} I${step.pin}")`,
        "    G04 P200",
        "    #Waited = #Waited + 200",
        `    ${read}`,
        "ENDWHILE",
      ];
    }
    case "set":
      return [`#${step.name} = ${step.value.trim()}`];
    case "message":
      return step.text.trim() ? [`logMessage("${quote(step.text.trim())}")`] : [];
    case "operator":
      return ["#Ready = 0", `logMessage("${quote(step.text.trim() || t.operator)}")`, "WHILE #Ready == 0", "    G04 P200", "ENDWHILE"];
    case "lift":
      return [`; ${t.lift}`, `#LiftAt = #LiftAt + ${step.mm}`, `${step.device} M322 [#LiftAt]`, `SELECT ${robot}`, `#BedZ = #BedZ - ${step.mm}`];
    case "gscript":
      return step.text.split("\n").map((l) => l.trimEnd()).filter((l) => l.trim() !== "");
  }
}

/** The lifts' devices and where each starts, for the program's top. */
export function liftDevices(hooks: Hook[]): { device: string; start: number }[] {
  const seen = new Map<string, number>();
  for (const h of hooks) if (h.enabled) for (const s of h.steps) if (s.kind === "lift" && !seen.has(s.device)) seen.set(s.device, s.start);
  return [...seen].map(([device, start]) => ({ device, start }));
}
