// A recipe on a robot, end to end: the form, its toolpath, the program, and what is wrong
// (problems stop the program from being saved; warnings are worth reading). Pure: the page
// gives it the file it read and the robot it chose.

import type { Pt } from "./geom";
import { drawingForm, meshForm, scaleForm, vesselForm, type Form } from "./forms";
import { DIALECTS, familyOf, type Placement } from "./machine";
import { materialProblems } from "./material";
import { printProgram, MAX_PROGRAM, type Printed, type ProgramTexts, type Workspace } from "./post";
import { stepProblems } from "./process";
import type { Recipe } from "./recipe";
import type { Mesh } from "./stl";
import { toolProblems } from "./tool";
import { plan, thin, type Toolpath } from "./toolpath";

export interface RobotInfo {
  id: string;
  model: string;
  simulated: boolean;
  workspace: Workspace | null;
}

export interface JobInput {
  recipe: Recipe;
  placement: Placement;
  robot: RobotInfo | null;
  mesh: Mesh | null;
  strokes: Pt[][] | null;
  texts: (vars: { n: number; h: string }) => ProgramTexts;
}

export interface Note {
  key: string;
  vars?: Record<string, string | number>;
}

export interface JobResult {
  form: Form | null;
  toolpath: Toolpath | null;
  printed: Printed | null;
  problems: Note[];
  warnings: Note[];
}

const PLAIN = /^[A-Za-z_][A-Za-z0-9_]*$/;

/** The form a recipe prints, larger by the material's shrinkage; null when its file is missing. */
export function formOf(recipe: Recipe, mesh: Mesh | null, strokes: Pt[][] | null): Form | null {
  let form: Form | null = null;
  if (recipe.source === "vessel") form = vesselForm(recipe.vessel, recipe.strategy.resolution);
  else if (recipe.source === "stl") form = mesh ? meshForm(mesh, recipe.stl.scale, recipe.stl.turn) : null;
  else form = strokes ? drawingForm(strokes, recipe.drawing.height) : null;
  const shrink = Math.min(40, Math.max(0, recipe.material.shrink));
  return form && shrink > 0 ? scaleForm(form, 1 / (1 - shrink / 100)) : form;
}

export function build(input: JobInput): JobResult {
  const { recipe, robot } = input;
  const problems: Note[] = [];
  const warnings: Note[] = [];
  const family = robot ? familyOf(robot.model) : "other";
  const d = DIALECTS[family];

  if (!robot) problems.push({ key: "problem.noRobot" });
  else if (!PLAIN.test(robot.id)) problems.push({ key: "problem.plainId" });
  const form = formOf(recipe, input.mesh, input.strokes);
  if (!form) problems.push({ key: recipe.source === "stl" ? "stl.again" : "drawing.again" });
  const bad = materialProblems(recipe.material);
  if (bad.length) problems.push({ key: "m.bad", vars: { list: bad.map((k) => `m.${k}`).join("|") } });
  for (const p of toolProblems(recipe.tool, family)) {
    const vars = p === "valveNumber" ? { n: recipe.tool.valve ?? "?", list: d.digital.join(", ") } : p === "pwmNumber" ? { n: recipe.tool.pwm ?? "?", list: d.pwm.join(", ") } : undefined;
    problems.push({ key: `problem.${p}`, vars });
  }
  for (const h of recipe.hooks) {
    if (!h.enabled) continue;
    for (const s of h.steps) for (const what of stepProblems(s, d)) problems.push({ key: "problem.step", vars: { what: `what.${what}` } });
  }
  if (family === "x2" && recipe.tool.kind === "pwm" && recipe.tool.valve !== null) warnings.push({ key: "warn.x2Pins" });
  if (family === "xs" && recipe.tool.kind === "pwm" && recipe.tool.pwm !== null && recipe.tool.pwm >= 5) warnings.push({ key: "warn.xsV4" });
  if (!form) return { form, toolpath: null, printed: null, problems, warnings };

  const m = recipe.material;
  const toolpath = thin(plan(form, recipe.strategy, { width: m.width, layer: m.layer, first: m.first, firstFlow: m.firstFlow }, recipe.modifiers), recipe.tolerance);
  if (toolpath.dropped) warnings.push({ key: "warn.dropped", vars: { n: toolpath.dropped } });
  if (toolpath.empty) warnings.push({ key: "warn.emptyLayers", vars: { n: toolpath.empty } });
  const layers = toolpath.layers.filter((l) => l.runs.some((r) => r.points.length > 1));
  if (!layers.length) {
    problems.push({ key: "problem.empty" });
    return { form, toolpath, printed: null, problems, warnings };
  }
  const height = Math.max(...layers.map((l) => l.z));
  const printed = printProgram({
    texts: input.texts({ n: layers.length, h: String(Math.round(height * 10) / 10) }),
    toolpath,
    material: m,
    tool: recipe.tool,
    family,
    robot: robot && PLAIN.test(robot.id) ? robot.id : "robot0",
    simulated: !!robot?.simulated,
    placement: input.placement,
    hooks: recipe.hooks,
    workspace: robot?.workspace ?? null,
  });
  if (!robot?.workspace) warnings.push({ key: "warn.notChecked" });
  if (printed.reach.outside) problems.push({ key: "problem.outside", vars: { n: printed.reach.outside } });
  if (printed.reach.low) problems.push({ key: "problem.low" });
  if (printed.reach.high) problems.push({ key: "problem.high" });
  if (printed.stats.bytes > MAX_PROGRAM) problems.push({ key: "problem.tooBig", vars: { mb: (printed.stats.bytes / 1024 / 1024).toFixed(1) } });
  return { form, toolpath, printed, problems, warnings };
}
