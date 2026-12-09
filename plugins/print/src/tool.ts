// The tool that lays the material: what starts and stops the flow and sets how much comes.
// A tool is four actions written as GScript lines (prepare, start, stop, finish), made from
// its kind for the robot's command set, or typed by the user (for a pump on a serial port,
// a welding power source, anything else). Placeholders in the lines:
//
//   {valve} {pwm}   the output numbers          {e}  where the extruder axis is now
//   {robot}         the robot's id              {temp}  the material's temperature
//
// Pure.

import { DIALECTS, type Dialect, type Family } from "./machine";

export type ToolKind = "valve" | "pwm" | "axis" | "custom";
export type Action = "prepare" | "start" | "stop" | "finish";
export const ACTIONS: Action[] = ["prepare", "start", "stop", "finish"];

export interface Tool {
  kind: ToolKind;
  /** Digital output that opens the flow (a valve, a pump, a trigger); null = none. */
  valve: number | null;
  /** PWM output that sets the flow (pressure, pump or auger speed); null = none. */
  pwm: number | null;
  /** Share of the PWM's full level at flow 1. */
  level: number;
  /** Extruder axis units per mm³ of bead (axis tools). */
  perMm3: number;
  /** Axis units pulled back when a stroke ends, and the speed it moves at alone, units/s. */
  retract: number;
  retractSpeed: number;
  /** The user's own lines for an action, in place of the ones made from the kind. */
  lines: Partial<Record<Action, string>>;
}

export const TOOL: Tool = { kind: "valve", valve: 0, pwm: null, level: 0.7, perMm3: 0.01, retract: 0, retractSpeed: 10, lines: {} };

/** Filament 1.75 mm: mm of filament per mm³. */
export const FILAMENT_175 = 1 / (Math.PI * 0.875 ** 2);

/** The lines a tool of this kind gets on this robot, before the user's own. */
export function toolLines(tool: Tool, d: Dialect, heated: boolean): Record<Action, string> {
  const valveOn = tool.valve !== null ? d.on(tool.valve) : "";
  const valveOff = tool.valve !== null ? d.off(tool.valve) : "";
  const lead = "G04 P[#LeadMs]";
  // A Delta X 2 drives its one tool output once a custom tool is selected.
  const select = d.family === "x2" && tool.kind !== "axis" ? "M360 E5" : "";
  const join = (...lines: string[]) => lines.filter(Boolean).join("\n");
  switch (tool.kind) {
    case "valve":
      return { prepare: join(select, valveOff), start: join(valveOn, lead), stop: valveOff, finish: valveOff };
    case "pwm": {
      const level = tool.pwm !== null ? d.level(tool.pwm, `#round(#Level * #Flow * ${d.pwmTop})`) : "";
      const off = tool.pwm !== null ? d.levelOff(tool.pwm) : "";
      // `M03 P… W0` once first: on the Delta X S it sets the output to PWM.
      const init = tool.pwm !== null && d.family !== "x2" ? d.level(tool.pwm, "0") : "";
      return { prepare: join(select, init, valveOff), start: join(level, valveOn, lead), stop: join(valveOff, off), finish: join(valveOff, off) };
    }
    case "axis": {
      const heat = heated && d.heater ? ["M104 S{temp}", "M109 S{temp}"] : [];
      const retract = tool.retract > 0 ? "G01 W[{e} - #Retract] F[#RetractSpeed]" : "";
      const back = tool.retract > 0 ? "G01 W[{e}] F[#RetractSpeed]" : "";
      // An axis tool may also open a valve (air to the auger's cartridge).
      return {
        prepare: join(...d.axisSetup, ...heat, valveOff),
        start: join(valveOn, back, tool.valve !== null ? lead : ""),
        stop: join(retract, valveOff),
        finish: join(valveOff, heated && d.heater ? "M104 S0" : ""),
      };
    }
    case "custom":
      return { prepare: "", start: "", stop: "", finish: "" };
  }
}

/** The tool's actions with the user's own lines in place, placeholders still in. */
export function actions(tool: Tool, d: Dialect, heated: boolean): Record<Action, string> {
  const made = toolLines(tool, d, heated);
  const out = { ...made };
  for (const a of ACTIONS) if (tool.lines[a] !== undefined) out[a] = tool.lines[a]!;
  return out;
}

export interface Fill {
  valve: number | null;
  pwm: number | null;
  robot: string;
  temp: number;
  /** The extruder axis position, an expression. */
  e: string;
}

/** An action's lines with the placeholders filled. */
export function fill(text: string, f: Fill): string[] {
  const value = (v: number | null) => (v === null ? "?" : String(v));
  return text
    .split("\n")
    .map((l) =>
      l
        .replace(/\{valve\}/g, value(f.valve))
        .replace(/\{pwm\}/g, value(f.pwm))
        .replace(/\{robot\}/g, f.robot)
        .replace(/\{temp\}/g, String(Math.round(f.temp)))
        .replace(/\{e\}/g, f.e)
        .trimEnd(),
    )
    .filter((l) => l.trim() !== "");
}

export type ToolProblem = "valveNumber" | "pwmNumber" | "noAxis" | "noOutputs" | "noFlow" | "perMm3" | "level" | "placeholder";

/** What is wrong with the tool on this robot. */
export function toolProblems(tool: Tool, family: Family): ToolProblem[] {
  const d = DIALECTS[family];
  const out: ToolProblem[] = [];
  const own = (a: Action) => tool.lines[a] !== undefined;
  if (tool.kind !== "custom" && tool.kind !== "axis" && family === "other") out.push("noOutputs");
  if (tool.valve !== null && !d.digital.includes(tool.valve) && family !== "other" && !(own("start") && own("stop"))) out.push("valveNumber");
  if (tool.pwm !== null && !d.pwm.includes(tool.pwm) && family !== "other" && !(own("start") && own("stop"))) out.push("pwmNumber");
  if (tool.kind === "valve" && tool.valve === null && !own("start")) out.push("noFlow");
  if (tool.kind === "pwm" && tool.pwm === null && !own("start")) out.push("noFlow");
  if (tool.kind === "pwm" && !(tool.level > 0 && tool.level <= 1)) out.push("level");
  if (tool.kind === "axis" && !d.axes.length) out.push("noAxis");
  if (tool.kind === "axis" && !(tool.perMm3 > 0 && tool.perMm3 < 1000)) out.push("perMm3");
  const placeholders = Object.values(tool.lines).join("\n").match(/\{[a-z]+\}/g) ?? [];
  if (placeholders.some((p) => !["{valve}", "{pwm}", "{robot}", "{temp}", "{e}"].includes(p))) out.push("placeholder");
  return out;
}
