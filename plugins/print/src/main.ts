// Delta X Print: any Delta X robot lays any paste, a bead at a time. The page takes a form
// (a vessel made from numbers, an STL file, a drawing), plans the path a nozzle takes
// (a spiral, or level layers with walls and a solid bottom), and writes the GScript that
// does it for the robot's own tool: an output that opens the flow, an output level that
// sets it, or an axis that turns with the path. Hooks add the process's own steps (wait,
// lift the robot on a slider, wait for the operator). The user reads the program and runs it.

import { AppError, bindTabs, numberField, tabList, tabPanel, usePluginStyles, connect, type Project, type Robot } from "../../sdk";
import type { Pt } from "./geom";
import { build, type JobResult, type Note, type RobotInfo } from "./job";
import { DIALECTS, familyOf, PLACEMENT, type Placement } from "./machine";
import { beadArea, MATERIALS, type Material, type MaterialId } from "./material";
import { newStep, STEP_KINDS, type Hook, type HookAt, type Step, type StepKind } from "./process";
import { preset, PRESETS, readRecipe, type PresetId, type Recipe } from "./recipe";
import { readStl, type Mesh } from "./stl";
import { programTexts, text, type Key, type Lang } from "./text";
import { ACTIONS, toolLines, type Action, type ToolKind } from "./tool";
import { ROUND, TEXTURE, type Modifier } from "./toolpath";

usePluginStyles("form");
const app = connect();

type Tab = "form" | "path" | "material" | "tool" | "machine" | "process" | "program";
const TABS: Tab[] = ["form", "path", "material", "tool", "machine", "process", "program"];
const HOOK_ATS: HookAt[] = ["start", "layerStart", "layerEnd", "end"];
const MATERIAL_IDS = Object.keys(MATERIALS) as MaterialId[];
const TOOL_KINDS: ToolKind[] = ["valve", "pwm", "axis", "custom"];

interface Kept {
  recipe: Recipe;
  placement: Placement;
  /** The user set where the part stands (until then the bed follows the robot's reach). */
  placed: boolean;
  robot: string | null;
  programName: string;
}

let kept: Kept = {
  recipe: preset("clay", ""),
  placement: { ...PLACEMENT },
  placed: false,
  robot: null,
  programName: "",
};

let project: Project = { name: "", robots: [], points: [] };
let lang: Lang = "en";
let tab: Tab = "form";
let note: { kind: "ok" | "error"; text: string } | null = null;
/** The files the form is made of: kept only while the page is open. */
let mesh: { name: string; mesh: Mesh } | null = null;
let drawing: { name: string; text: string; strokes: Pt[][]; width: number } | null = null;
let saved: { id: string; name: string } | null = null;
let recipeBox: "copy" | "read" | null = null;
let view = { yaw: -35, pitch: 30, layer: 0 };
let busy = false;

const t = (key: Key, vars?: Record<string, string | number>) => text(lang, key, vars);
const escape = (s: string) => s.replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]!);
const fix = (v: number, digits = 2) => String(Math.round(v * 10 ** digits) / 10 ** digits);
const r = () => kept.recipe;

function robot(): Robot | null {
  return project.robots.find((x) => x.id === kept.robot) ?? project.robots[0] ?? null;
}

/** The app keeps these for the open project; saved a moment after the last change. */
let saveTimer = 0;
function keep() {
  window.clearTimeout(saveTimer);
  saveTimer = window.setTimeout(() => void app.save(kept).catch(() => {}), 500);
}

/** A refusal for the user, in the page's words where it has them. */
function message(e: unknown): string {
  if (!(e instanceof AppError)) return String(e);
  const own = { conflict: "error.conflict", busy: "error.busy" } as const;
  const key = own[e.code as keyof typeof own];
  return key ? `${t(key)} (${e.message})` : e.message;
}

// ---- The print, worked out again only when something it depends on changed ----

let cache: { key: string; result: JobResult } | null = null;
let meshVersion = 0;
let drawingVersion = 0;

function current(): JobResult {
  const bot = robot();
  const info: RobotInfo | null = bot ? { id: bot.id, model: bot.model, simulated: bot.simulated, workspace: bot.workspace } : null;
  const key = JSON.stringify([kept.recipe, kept.placement, info, lang, meshVersion, drawingVersion]);
  if (cache?.key === key) return cache.result;
  const result = build({
    recipe: kept.recipe,
    placement: kept.placement,
    robot: info,
    mesh: mesh?.mesh ?? null,
    strokes: drawing?.strokes ?? null,
    texts: (vars) => programTexts(lang, { name: kept.recipe.name || t("recipe.name"), robot: bot?.name ?? "robot0", ...vars }),
  });
  cache = { key, result };
  return result;
}

/** A note's words; a variable that is itself a key (or keys joined by |) is put in words too. */
function words(n: Note): string {
  const vars: Record<string, string | number> = {};
  for (const [k, v] of Object.entries(n.vars ?? {})) {
    vars[k] =
      typeof v === "string" && /^[a-z]+\.[A-Za-z]+(\|[a-z]+\.[A-Za-z]+)*$/.test(v)
        ? v
            .split("|")
            .map((x) => t(x as Key))
            .join(", ")
        : v;
  }
  return t(n.key as Key, vars);
}

function duration(seconds: number): string {
  const s = Math.round(seconds);
  if (s < 90) return `${s} s`;
  const m = Math.round(s / 60);
  return m < 90 ? `${m} min` : `${Math.floor(m / 60)} h ${m % 60} min`;
}

// ---- Fields ----

function num(label: Key, path: string, value: number, step = "any") {
  return numberField({
    label:t(label), value:Number(fix(value,3)), step:step === "any" ? step : Number(step),
    data:{set:path,num:"1"},
  });
}

function select<T extends string | number>(label: Key | null, path: string, value: T, options: [T, string][], numeric = false) {
  const opts = options.map(([v, l]) => `<option value="${escape(String(v))}" ${v === value ? "selected" : ""}>${escape(l)}</option>`).join("");
  const box = `<select data-set="${path}" ${numeric ? 'data-num="1"' : ""}>${opts}</select>`;
  return label ? `<label class="field">${t(label)}${box}</label>` : box;
}

function check(label: Key, path: string, value: boolean) {
  return `<label class="tick"><input type="checkbox" data-check="${path}" ${value ? "checked" : ""}>${t(label)}</label>`;
}

const row = (...cells: string[]) => `<div class="row">${cells.join("")}</div>`;

// ---- Tabs ----

function formTab(): string {
  const v = r().vessel;
  const source = select("form.source", "recipe.source", r().source, [
    ["vessel", t("source.vessel")],
    ["stl", t("source.stl")],
    ["drawing", t("source.drawing")],
  ]);
  let body = "";
  if (r().source === "vessel") {
    const section = select("vessel.section", "recipe.vessel.section", v.section, [
      ["circle", t("section.circle")],
      ["polygon", t("section.polygon")],
      ["star", t("section.star")],
      ["square", t("section.square")],
    ]);
    const shape =
      v.section === "polygon" || v.section === "star"
        ? row(num("vessel.sides", "recipe.vessel.sides", v.sides, "1"), v.section === "star" ? num("vessel.depth", "recipe.vessel.depth", v.depth, "0.05") : "")
        : v.section === "square"
          ? row(num("vessel.squareness", "recipe.vessel.squareness", v.squareness, "1"))
          : "";
    body = `
      ${row(num("vessel.height", "recipe.vessel.height", v.height), num("vessel.twist", "recipe.vessel.twist", v.twist))}
      ${row(num("vessel.bottom", "recipe.vessel.bottom", v.bottom), num("vessel.top", "recipe.vessel.top", v.top))}
      ${row(num("vessel.belly", "recipe.vessel.belly", v.belly), num("vessel.bellyAt", "recipe.vessel.bellyAt", v.bellyAt, "0.05"))}
      ${section}${shape}`;
  } else if (r().source === "stl") {
    const b = mesh?.mesh.bounds;
    const k = r().stl.scale;
    body = `
      <label class="field">${t("stl.file")}<input type="file" id="stl" accept=".stl"></label>
      ${mesh && b ? `<small>${escape(mesh.name)}: ${t("stl.size", { x: fix((b[1][0] - b[0][0]) * k, 1), y: fix((b[1][1] - b[0][1]) * k, 1), z: fix((b[1][2] - b[0][2]) * k, 1) })}</small>` : `<small>${t("stl.again")}</small>`}
      ${row(num("stl.scale", "recipe.stl.scale", k, "0.1"), num("stl.turn", "recipe.stl.turn", r().stl.turn, "15"))}`;
  } else {
    body = `
      <label class="field">${t("drawing.file")}<input type="file" id="drawing" accept=".svg,.dxf"></label>
      <small>${drawing ? `${escape(drawing.name)}: ${t("drawing.count", { n: drawing.strokes.length })}` : t("drawing.again")}</small>
      ${row(num("drawing.width", "recipe.drawing.width", r().drawing.width), num("drawing.height", "recipe.drawing.height", r().drawing.height))}`;
  }
  const s = r().material.shrink;
  const shrink = s > 0 ? `<small>${t("form.shrink", { k: fix(100 / (1 - s / 100) - 100, 1), s })}</small>` : "";
  return `<section>${source}${body}${shrink}</section>`;
}

function modifierRow(m: Modifier, i: number): string {
  const p = `recipe.modifiers.${i}`;
  const head = `<div class="step-head"><b>${t(m.kind === "texture" ? "mod.texture" : "mod.round")}</b><span class="grow"></span>${check("mod.enabled", `${p}.enabled`, m.enabled)}<button class="icon" data-act="mod-del" data-i="${i}" title="${t("mod.remove")}">×</button></div>`;
  if (m.kind === "round") return `<div class="step-row">${head}${row(num("mod.radius", `${p}.radius`, m.radius))}</div>`;
  const shape = select("mod.shape", `${p}.shape`, m.shape, [
    ["sine", t("shape.sine")],
    ["triangle", t("shape.triangle")],
    ["square", t("shape.square")],
  ]);
  return `<div class="step-row">${head}
    ${row(num("mod.amplitude", `${p}.amplitude`, m.amplitude, "0.1"), num("mod.waves", `${p}.waves`, m.waves, "1"))}
    ${row(shape, num("mod.turn", `${p}.turn`, m.turn))}
    ${row(num("mod.period", `${p}.period`, m.period), num("mod.swell", `${p}.swell`, m.swell))}
    ${row(num("mod.from", `${p}.from`, m.from), num("mod.to", `${p}.to`, m.to))}
  </div>`;
}

function pathTab(): string {
  const s = r().strategy;
  const kind = select("path.strategy", "recipe.strategy.kind", s.kind, [
    ["spiral", t("strategy.spiral")],
    ["layers", t("strategy.layers")],
  ]);
  const layers =
    s.kind === "layers"
      ? `${row(num("path.walls", "recipe.strategy.walls", s.walls, "1"), select("path.wallOn", "recipe.strategy.wallOn", s.wallOn, [
          ["centre", t("wallOn.centre")],
          ["inside", t("wallOn.inside")],
        ]))}
        ${check("path.innerFirst", "recipe.strategy.innerFirst", s.innerFirst)}
        ${check("path.alternate", "recipe.strategy.alternate", s.alternate)}`
      : "";
  return `<section>
      ${kind}${layers}
      ${row(num("path.bottom", "recipe.strategy.bottom", s.bottom, "1"), num("path.fillAngle", "recipe.strategy.fillAngle", s.fillAngle, "15"))}
      ${row(num("path.seam", "recipe.strategy.seam", s.seam, "15"), num("path.seamTurn", "recipe.strategy.seamTurn", s.seamTurn, "15"))}
      ${row(num("path.resolution", "recipe.strategy.resolution", s.resolution, "0.1"), num("path.tolerance", "recipe.tolerance", r().tolerance, "0.01"))}
    </section>
    <section>
      <h2>${t("path.modifiers")}</h2>
      ${r().modifiers.map(modifierRow).join("")}
      <div class="tools"><button class="btn" data-act="mod-add" data-i="texture">${t("path.addTexture")}</button><button class="btn" data-act="mod-add" data-i="round">${t("path.addRound")}</button></div>
    </section>`;
}

const MATERIAL_FIELDS: [keyof Material, Key, string][] = [
  ["nozzle", "m.nozzle", "0.1"],
  ["width", "m.width", "0.1"],
  ["layer", "m.layer", "0.05"],
  ["first", "m.first", "0.05"],
  ["firstFlow", "m.firstFlow", "0.05"],
  ["speed", "m.speed", "1"],
  ["firstSpeed", "m.firstSpeed", "1"],
  ["travel", "m.travel", "1"],
  ["hop", "m.hop", "0.5"],
  ["leadMs", "m.leadMs", "10"],
  ["earlyOff", "m.earlyOff", "0.5"],
  ["minLayer", "m.minLayer", "1"],
  ["temperature", "m.temperature", "1"],
  ["shrink", "m.shrink", "0.5"],
];

function materialTab(): string {
  const m = r().material;
  const choice = select("material.preset", "recipe.materialId", r().materialId, [...MATERIAL_IDS.map((id): [string, string] => [id, t(`material.${id}` as Key)]), ["own", t("material.own")]]);
  const fields = MATERIAL_FIELDS.map(([k, label, step]) => num(label, `recipe.material.${k}`, m[k], step));
  const pairs: string[] = [];
  for (let i = 0; i < fields.length; i += 2) pairs.push(row(fields[i], fields[i + 1] ?? ""));
  return `<section>${choice}${pairs.join("")}<small>${fix(beadArea(m.width, m.layer), 2)} mm²</small></section>`;
}

function toolTab(): string {
  const tool = r().tool;
  const family = familyOf(robot()?.model ?? "");
  const d = DIALECTS[family];
  const kind = select("tool.kind", "recipe.tool.kind", tool.kind, TOOL_KINDS.map((k): [ToolKind, string] => [k, t(`kind.${k}` as Key)]));
  const none: [number, string] = [-1, t("tool.none")];
  const valve = select("tool.valve", "recipe.tool.valve", tool.valve ?? -1, [none, ...d.digital.map((n): [number, string] => [n, `D${n}`])], true);
  const pwm = select("tool.pwm", "recipe.tool.pwm", tool.pwm ?? -1, [none, ...d.pwm.map((n): [number, string] => [n, `P${n}`])], true);
  let body = "";
  if (tool.kind === "valve") body = row(valve);
  else if (tool.kind === "pwm") body = row(pwm, valve) + row(num("tool.level", "recipe.tool.level", tool.level, "0.05"));
  else if (tool.kind === "axis") {
    const m = r().material;
    const perMm = beadArea(m.width, m.layer) * tool.perMm3;
    body = `${row(num("tool.perMm3", "recipe.tool.perMm3", tool.perMm3, "0.001"), valve)}
      <small>${t("tool.perMm3Hint", { perMm: fix(perMm, 4) })}</small>
      ${row(num("tool.retract", "recipe.tool.retract", tool.retract, "0.1"), num("tool.retractSpeed", "recipe.tool.retractSpeed", tool.retractSpeed, "1"))}
      ${family === "xs" ? `<small>${t("tool.xsAxis")}</small>` : family === "x2" ? `<small>${t("tool.x2Axis")}</small>` : ""}`;
  } else body = row(valve, pwm);
  const lines = ACTIONS.map((a: Action) => {
    const own = tool.kind === "custom" || tool.lines[a] !== undefined;
    const box = own ? `<textarea rows="3" data-set="recipe.tool.lines.${a}" spellcheck="false">${escape(tool.lines[a] ?? "")}</textarea>` : "";
    const tick = tool.kind === "custom" ? "" : `<input type="checkbox" data-act="own-lines" data-i="${a}" ${own ? "checked" : ""}>`;
    return `<div class="step-row"><label class="tick">${tick}${t(`action.${a}` as Key)}</label>${box}</div>`;
  }).join("");
  return `<section>${kind}${body}</section>
    <section><h2>${t("tool.lines")}</h2><small>${escape(t("tool.linesHint"))}</small>${lines}</section>`;
}

function machineTab(): string {
  const p = kept.placement;
  const bot = robot();
  const ws = bot?.workspace;
  const res = current();
  const reach = ws ? t("machine.reach", { r: ws.radius, zMin: ws.zMin, zMax: ws.zMax }) : t("machine.noReach");
  const fits = res.printed && ws && !res.problems.some((n) => n.key.startsWith("problem.outside") || n.key === "problem.low" || n.key === "problem.high") ? `<p class="ok">${t("machine.fits", { top: fix(res.printed.reach.top, 1) })}</p>` : "";
  return `<section>
      <h2>${t("machine.place")}</h2>
      ${row(num("machine.x", "placement.x", p.x), num("machine.y", "placement.y", p.y))}
      ${row(num("machine.bedZ", "placement.bedZ", p.bedZ), num("machine.clearance", "placement.clearance", p.clearance))}
      <button class="btn" data-act="here" ${bot?.position ? "" : "disabled"}>${t("machine.here")}</button>
      <small>${bot?.position ? t("machine.hereHint") : t("machine.noPosition")}</small>
      <small>${reach}</small>${fits}
    </section>`;
}

function stepFields(s: Step, p: string): string {
  const mini = (label: Key, key: string, value: number | string, type = "number") =>
    `<label class="mini">${t(label)}<input type="${type}" ${type === "number" ? 'step="any" data-num="1"' : ""} data-set="${p}.${key}" value="${escape(String(value))}"></label>`;
  const wide = (key: string, value: string, rows = 0) =>
    rows ? `<textarea class="wide" rows="${rows}" data-set="${p}.${key}" spellcheck="false">${escape(value)}</textarea>` : `<input class="wide" data-set="${p}.${key}" value="${escape(value)}" placeholder="${t("step.text")}">`;
  switch (s.kind) {
    case "wait":
      return mini("step.seconds", "seconds", s.seconds);
    case "input": {
      const inputs = DIALECTS[familyOf(robot()?.model ?? "")].inputs;
      const pins = select(null, `${p}.pin`, s.pin, (inputs.length ? inputs : [s.pin]).map((n): [number, string] => [n, `I${n}`]), true);
      const value = select(null, `${p}.value`, s.value, [
        [1, "1"],
        [0, "0"],
      ], true);
      return `${pins}${value}${mini("step.timeout", "timeout", s.timeout)}`;
    }
    case "set":
      return `${mini("step.name", "name", s.name, "text")}<label class="mini grow">${t("step.formula")}<input data-set="${p}.value" value="${escape(s.value)}"></label>`;
    case "message":
    case "operator":
      return wide("text", s.text);
    case "lift":
      return `${mini("step.device", "device", s.device, "text")}${mini("step.mm", "mm", s.mm)}${mini("step.start", "start", s.start)}<small>${t("step.liftHint")}</small>`;
    case "gscript":
      return wide("text", s.text, 3);
  }
}

function hookRow(h: Hook, i: number): string {
  const p = `recipe.hooks.${i}`;
  const at = select(null, `${p}.at`, h.at, HOOK_ATS.map((a): [HookAt, string] => [a, t(`hook.${a}` as Key)]));
  const layered = h.at === "layerStart" || h.at === "layerEnd";
  const steps = h.steps
    .map(
      (s, j) => `<div class="step-row block"><div class="step-head"><b>${t(`step.${s.kind}` as Key)}</b><span class="grow"></span><button class="icon" data-act="step-del" data-i="${i}.${j}">×</button></div>
        <div class="step-fields">${stepFields(s, `${p}.steps.${j}`)}</div></div>`,
    )
    .join("");
  const add = `<select data-act-change="step-add" data-i="${i}"><option value="">${t("hook.addStep")}</option>${STEP_KINDS.map((k) => `<option value="${k}">${t(`step.${k}` as Key)}</option>`).join("")}</select>`;
  return `<div class="step-row">
      <div class="step-head">${at}<span class="grow"></span>${check("mod.enabled", `${p}.enabled`, h.enabled)}<button class="icon" data-act="hook-del" data-i="${i}">×</button></div>
      ${layered ? `<div class="step-fields"><label class="mini">${t("hook.every")}<input type="number" step="1" data-num="1" data-set="${p}.every" value="${h.every}"></label><label class="mini">${t("hook.from")}<input type="number" step="1" data-num="1" data-set="${p}.from" value="${h.from}"></label></div>` : ""}
      ${steps}${add}
    </div>`;
}

function processTab(): string {
  return `<section>
      <small>${t("process.hint")}</small>
      ${r().hooks.map(hookRow).join("")}
      <div class="tools"><button class="btn" data-act="hook-add">${t("process.add")}</button></div>
    </section>`;
}

function programTab(): string {
  const res = current();
  const p = res.printed;
  const layers = res.toolpath?.layers.filter((l) => l.runs.length) ?? [];
  const height = layers.length ? Math.max(...layers.map((l) => l.z)) : 0;
  const stats = p
    ? `<ul class="stats">
        <li>${t("program.layers", { n: p.stats.layers, h: fix(height, 1) })}</li>
        <li>${t("program.time", { t: duration(p.stats.seconds) })}</li>
        <li>${t("program.volume", { v: fix(p.stats.volume / 1000, 1) })}</li>
        <li>${t("program.size", { lines: p.stats.lines, kb: Math.ceil(p.stats.bytes / 1024) })}</li>
      </ul>`
    : "";
  const head = p ? p.source.split("\n").slice(0, 60).join("\n") : "";
  return `<section>
      <label class="field">${t("program.name")}<input data-set="programName" value="${escape(kept.programName)}" placeholder="${escape(r().name)}"></label>
      ${stats}
      <div class="dx-actions">
        <button class="btn primary" data-act="save" ${res.problems.length || !p || busy ? "disabled" : ""}>${t("program.save")}</button>
        ${saved ? `<button class="btn" data-act="open">${t("program.open")}</button>` : ""}
      </div>
      ${note ? `<p class="${note.kind}">${escape(note.text)}</p>` : ""}
    </section>
    ${p ? `<section><h2>${t("program.preview")}</h2><textarea rows="16" readonly spellcheck="false">${escape(head)}</textarea></section>` : ""}`;
}

function notes(): string {
  const res = current();
  const list = [...res.problems.map((n) => `<p class="error">${escape(words(n))}</p>`), ...res.warnings.map((n) => `<p class="warn">${escape(words(n))}</p>`)];
  const told = note && tab !== "program" ? `<p class="${note.kind}">${escape(note.text)}</p>` : "";
  return list.length || told ? `<section>${told}${list.join("")}</section>` : "";
}

function recipeSection(): string {
  const presets = `<select data-act-change="preset"><option value="">${t("recipe.choose")}</option>${PRESETS.map((id) => `<option value="${id}">${t(`preset.${id}` as Key)}</option>`).join("")}</select>`;
  const box =
    recipeBox === "copy"
      ? `<small>${t("recipe.copyHint")}</small><textarea id="recipe-out" rows="8" readonly spellcheck="false">${escape(JSON.stringify(r(), null, 1))}</textarea>`
      : recipeBox === "read"
        ? `<small>${t("recipe.readHint")}</small><textarea id="recipe-in" rows="6" spellcheck="false"></textarea>
           <div class="row"><input type="file" id="recipe-file" accept=".json,.txt"><button class="btn" data-act="recipe-apply">${t("recipe.apply")}</button></div>`
        : "";
  return `<section>
      <label class="field">${t("recipe.preset")}${presets}</label>
      <label class="field">${t("recipe.name")}<input data-set="recipe.name" value="${escape(r().name)}"></label>
      <div class="tools">
        <button class="btn ${recipeBox === "copy" ? "on" : ""}" data-act="recipe-box" data-i="copy">${t("recipe.copy")}</button>
        <button class="btn ${recipeBox === "read" ? "on" : ""}" data-act="recipe-box" data-i="read">${t("recipe.read")}</button>
      </div>
      ${box}
    </section>`;
}

function render() {
  const tabFocused = document.activeElement?.matches(".dx-tabs [role=tab]");
  const bot = robot();
  const scrolled = { page: window.scrollY, side: document.querySelector("aside")?.scrollTop ?? 0 };
  const robots = project.robots
    .map((x) => `<option value="${escape(x.id)}" ${x.id === bot?.id ? "selected" : ""}>${escape(x.name)}${x.modelName ? ` · ${escape(x.modelName)}` : ""}${x.simulated ? ` (${t("simulated")})` : ""}</option>`)
    .join("");
  const res = current();
  const tabs = tabList("Delta X Print", TABS.map(key => ({
    key, label:t(`tab.${key}` as Key), invalid:key === "program" && !!res.problems.length,
  })),tab);
  const body = { form: formTab, path: pathTab, material: materialTab, tool: toolTab, machine: machineTab, process: processTab, program: programTab }[tab]();
  const layers = res.toolpath?.layers.length ?? 0;
  document.body.innerHTML = `
  <main class="dx-workspace">
    <aside>
      <section>
        ${bot ? `<label class="field">${t("robot.label")}<select data-set="robot">${robots}</select></label>
          <small class="dx-status" role="status">${t(bot.connected ? "connected" : "offline")} · ${t(bot.homed ? "homed" : "notHomed")}</small>` : `<p class="hint">${t("robot.none")}</p>`}
      </section>
      ${recipeSection()}
      ${tabs}
      ${TABS.map(key=>tabPanel(key,key===tab?body:"",key!==tab)).join("")}
      ${notes()}
    </aside>
    <div class="preview">
      <canvas id="view"></canvas>
      <div class="slider">
        <label class="field"><span>${t("preview.layer")} <b id="layer-n">${view.layer || layers}</b> / ${layers}</span>
          <input type="range" id="layer" min="1" max="${Math.max(1, layers)}" value="${view.layer || layers}"></label>
        <small>${t("preview.hint")}</small>
      </div>
    </div>
  </main>`;
  if (tabFocused) document.querySelector<HTMLButtonElement>('.dx-tabs [aria-selected=true]')?.focus({preventScroll:true});
  document.querySelector("aside")?.scrollTo(0, scrolled.side);
  window.scrollTo(0, scrolled.page);
  draw();
}

// ---- The picture: the toolpath on the robot's bed, turned by dragging ----

function color(name: string, fallback: string): string {
  return getComputedStyle(document.documentElement).getPropertyValue(name).trim() || fallback;
}

function draw() {
  const canvas = document.querySelector<HTMLCanvasElement>("#view");
  if (!canvas) return;
  const box = canvas.getBoundingClientRect();
  const dpr = window.devicePixelRatio || 1;
  canvas.width = Math.max(1, Math.round(box.width * dpr));
  canvas.height = Math.max(1, Math.round(box.height * dpr));
  const g = canvas.getContext("2d");
  if (!g) return;
  g.scale(dpr, dpr);
  g.clearRect(0, 0, box.width, box.height);
  const res = current();
  const layers = res.toolpath?.layers ?? [];
  const p = kept.placement;
  const ws = robot()?.workspace;
  const yaw = (view.yaw * Math.PI) / 180;
  const pitch = (view.pitch * Math.PI) / 180;
  const project3 = (x: number, y: number, z: number): [number, number] => {
    const xr = x * Math.cos(yaw) - y * Math.sin(yaw);
    const yr = x * Math.sin(yaw) + y * Math.cos(yaw);
    return [xr, -yr * Math.sin(pitch) - z * Math.cos(pitch)];
  };
  // Fit the part (and the reach, when it is not much larger) in the picture.
  let extent = 20;
  let top = 0;
  for (const l of layers) {
    top = Math.max(top, l.z);
    for (const run of l.runs) for (const q of run.points) extent = Math.max(extent, Math.hypot(q[0], q[1]));
  }
  const span = Math.max(extent * 1.25, top * 0.8);
  const scale = Math.min(box.width, box.height) / (2.4 * span);
  const cx = box.width / 2;
  const cy = box.height / 2 + (top * Math.cos(pitch) * scale) / 2;
  const at = (x: number, y: number, z: number): [number, number] => {
    const [sx, sy] = project3(x, y, z);
    return [cx + sx * scale, cy + sy * scale];
  };
  // The bed: a grid round the part, and the reach as a circle when it is in view.
  g.lineWidth = 1;
  g.strokeStyle = color("--dx-border", "rgba(0,0,0,.12)");
  const step = span > 150 ? 50 : span > 60 ? 20 : 10;
  const n = Math.ceil(span / step);
  for (let i = -n; i <= n; i++) {
    g.beginPath();
    g.moveTo(...at(i * step, -n * step, 0));
    g.lineTo(...at(i * step, n * step, 0));
    g.moveTo(...at(-n * step, i * step, 0));
    g.lineTo(...at(n * step, i * step, 0));
    g.stroke();
  }
  if (ws && ws.radius < span * 3) {
    g.setLineDash([4, 4]);
    g.strokeStyle = color("--dx-border-strong", "rgba(0,0,0,.3)");
    g.beginPath();
    for (let a = 0; a <= 64; a++) {
      const th = (a / 64) * 2 * Math.PI;
      const q = at(ws.radius * Math.cos(th) - p.x, ws.radius * Math.sin(th) - p.y, 0);
      if (a) g.lineTo(...q);
      else g.moveTo(...q);
    }
    g.stroke();
    g.setLineDash([]);
  }
  // The layers, older ones lighter; the layer the slider is on darkest.
  const upTo = Math.min(layers.length, view.layer || layers.length);
  const accent = color("--dx-accent", "#2563eb");
  const fill = color("--dx-text-3", "#8b8a84");
  g.lineCap = "round";
  g.lineJoin = "round";
  for (let i = 0; i < upTo; i++) {
    const l = layers[i];
    g.globalAlpha = i === upTo - 1 ? 1 : 0.25 + (0.5 * (i + 1)) / upTo;
    g.lineWidth = i === upTo - 1 ? 2 : 1;
    for (const run of l.runs) {
      if (run.points.length < 2) continue;
      g.strokeStyle = run.kind === "fill" ? fill : accent;
      g.beginPath();
      run.points.forEach((q, k) => (k ? g.lineTo(...at(q[0], q[1], q[2])) : g.moveTo(...at(q[0], q[1], q[2]))));
      g.stroke();
    }
  }
  g.globalAlpha = 1;
}

// ---- What the user does ----

function setPath(path: string, value: unknown) {
  const keys = path.split(".");
  let o = kept as unknown as Record<string, unknown>;
  for (const k of keys.slice(0, -1)) o = o[k] as Record<string, unknown>;
  o[keys[keys.length - 1]] = value;
}

function changed(path: string) {
  if (path.startsWith("recipe.material.")) kept.recipe.materialId = "own";
  if (path === "recipe.materialId" && kept.recipe.materialId !== "own") kept.recipe.material = { ...MATERIALS[kept.recipe.materialId as MaterialId] };
  if (path.startsWith("placement.")) kept.placed = true;
  if (path === "recipe.tool.valve" || path === "recipe.tool.pwm") {
    const v = kept.recipe.tool[path.endsWith("valve") ? "valve" : "pwm"];
    if (v === -1) kept.recipe.tool[path.endsWith("valve") ? "valve" : "pwm"] = null;
  }
  if (path === "recipe.drawing.width" && drawing) void readDrawing(drawing.name, drawing.text);
  if (path === "robot") fitBed();
  saved = null;
}

function act(name: string, arg: string) {
  const i = Number(arg);
  const recipe = kept.recipe;
  switch (name) {
    case "tab":
      tab = arg as Tab;
      note = null;
      break;
    case "mod-add":
      recipe.modifiers.push(structuredClone(arg === "round" ? ROUND : TEXTURE));
      break;
    case "mod-del":
      recipe.modifiers.splice(i, 1);
      break;
    case "hook-add":
      recipe.hooks.push({ at: "layerEnd", every: 1, from: 1, enabled: true, steps: [newStep("wait")] });
      break;
    case "hook-del":
      recipe.hooks.splice(i, 1);
      break;
    case "step-del": {
      const [h, s] = arg.split(".").map(Number);
      recipe.hooks[h]?.steps.splice(s, 1);
      break;
    }
    case "own-lines": {
      const a = arg as Action;
      if (recipe.tool.lines[a] !== undefined) delete recipe.tool.lines[a];
      // Start from the lines the page writes for it now.
      else recipe.tool.lines[a] = toolLines(recipe.tool, DIALECTS[familyOf(robot()?.model ?? "")], recipe.material.temperature > 0)[a];
      break;
    }
    case "here": {
      const pos = robot()?.position;
      if (!pos) return;
      kept.placement = { ...kept.placement, x: Math.round(pos.x * 100) / 100, y: Math.round(pos.y * 100) / 100, bedZ: Math.round(pos.z * 100) / 100 };
      kept.placed = true;
      break;
    }
    case "recipe-box":
      recipeBox = recipeBox === arg ? null : (arg as "copy" | "read");
      render();
      return document.querySelector<HTMLTextAreaElement>("#recipe-out")?.select();
    case "recipe-apply":
      return applyRecipe(document.querySelector<HTMLTextAreaElement>("#recipe-in")?.value ?? "");
    case "save":
      return void saveProgram();
    case "open":
      if (saved) void app.openProgram(saved.id).catch((e) => ((note = { kind: "error", text: message(e) }), render()));
      return;
  }
  saved = null;
  keep();
  render();
}

function applyRecipe(source: string) {
  try {
    kept.recipe = readRecipe(source, t("recipe.name"));
    note = { kind: "ok", text: t("recipe.done") };
    recipeBox = null;
    saved = null;
    keep();
  } catch {
    note = { kind: "error", text: t("recipe.bad") };
  }
  render();
}

/** The robot a preset was made for. */
const MADE_FOR: Partial<Record<PresetId, string>> = { clay: "xs", mortar: "xs", pla: "x2", cream: "x3", chocolate: "x3" };

/** A preset fills in the whole recipe, and picks the robot it was made for when there is one. */
function usePreset(id: PresetId) {
  kept.recipe = preset(id, t(`preset.${id}` as Key));
  const wanted = MADE_FOR[id] ?? null;
  const bot = robot();
  if (wanted && bot && familyOf(bot.model) !== wanted) {
    const other = project.robots.find((x) => familyOf(x.model) === wanted);
    if (other) {
      kept.robot = other.id;
      fitBed();
    }
  }
  note = null;
  saved = null;
  keep();
  render();
}

/** Until the user places the part, the bed sits just above the bottom of the robot's reach. */
function fitBed() {
  const ws = robot()?.workspace;
  if (kept.placed || !ws) return;
  const z = ws.zMin + 10;
  if (kept.placement.bedZ < ws.zMin || kept.placement.bedZ > ws.zMax) kept.placement = { ...kept.placement, bedZ: z };
}

async function saveProgram() {
  const res = current();
  const bot = robot();
  if (!res.printed || res.problems.length || !bot) return;
  const name = kept.programName.trim() || r().name.trim() || t("recipe.name");
  busy = true;
  render();
  try {
    const made = await app.saveProgram({ name, source: res.printed.source, device: bot.id });
    saved = { id: made.id, name: made.name };
    note = { kind: "ok", text: t("program.saved", { name: made.name }) };
  } catch (e) {
    note = { kind: "error", text: message(e) };
  }
  busy = false;
  render();
}

function readFile(file: File, as: "text" | "buffer"): Promise<string | ArrayBuffer> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(reader.result as string | ArrayBuffer);
    reader.onerror = () => reject(reader.error);
    if (as === "text") reader.readAsText(file);
    else reader.readAsArrayBuffer(file);
  });
}

async function loadStl(file: File) {
  try {
    mesh = { name: file.name, mesh: readStl((await readFile(file, "buffer")) as ArrayBuffer) };
    meshVersion++;
    note = null;
  } catch (e) {
    note = { kind: "error", text: t("stl.bad", { why: e instanceof Error ? e.message : String(e) }) };
  }
  render();
}

async function readDrawing(name: string, source: string) {
  const width = r().drawing.width;
  try {
    const { strokes } = await app.readDrawing(name, source, width);
    drawing = { name, text: source, strokes, width };
    drawingVersion++;
    note = null;
  } catch (e) {
    note = { kind: "error", text: t("drawing.bad", { why: message(e) }) };
  }
  render();
}

function bind() {
  bindTabs(key => act("tab",key));
  document.body.addEventListener("click", (event) => {
    const target = event.target as HTMLElement;
    const button = target.closest<HTMLElement>("[data-act]");
    if (button && button.tagName !== "SELECT") {
      if (button instanceof HTMLInputElement && button.type === "checkbox") event.preventDefault();
      act(button.dataset.act!, button.dataset.i ?? "");
    }
  });
  document.body.addEventListener("change", (event) => {
    const input = event.target as HTMLInputElement;
    if (input.id === "stl" && input.files?.[0]) return void loadStl(input.files[0]);
    if (input.id === "drawing" && input.files?.[0]) {
      const file = input.files[0];
      return void readFile(file, "text").then((s) => readDrawing(file.name, s as string));
    }
    if (input.id === "recipe-file" && input.files?.[0]) return void readFile(input.files[0], "text").then((s) => applyRecipe(s as string));
    if (input.id === "layer") return;
    const what = input.dataset.actChange;
    if (what === "preset") return input.value ? usePreset(input.value as PresetId) : undefined;
    if (what === "step-add") {
      const hook = kept.recipe.hooks[Number(input.dataset.i)];
      if (hook && input.value) hook.steps.push(newStep(input.value as StepKind));
    } else if (input.dataset.check) setPath(input.dataset.check, input.checked);
    else if (input.dataset.set) {
      if (input.dataset.num) {
        const value = Number(input.value);
        if (input.value.trim() === "" || !Number.isFinite(value)) return render();
        setPath(input.dataset.set, value);
      } else setPath(input.dataset.set, input.value);
      changed(input.dataset.set);
    } else return;
    saved = null;
    keep();
    render();
  });
  document.body.addEventListener("input", (event) => {
    const input = event.target as HTMLInputElement;
    if (input.id !== "layer") return;
    const layers = current().toolpath?.layers.length ?? 0;
    view.layer = Number(input.value) >= layers ? 0 : Number(input.value);
    const label = document.querySelector("#layer-n");
    if (label) label.textContent = String(view.layer || layers);
    draw();
  });
  let drag: { x: number; y: number; yaw: number; pitch: number } | null = null;
  document.body.addEventListener("pointerdown", (event) => {
    if ((event.target as Element).id !== "view") return;
    drag = { x: event.clientX, y: event.clientY, yaw: view.yaw, pitch: view.pitch };
    (event.target as Element).setPointerCapture(event.pointerId);
  });
  document.body.addEventListener("pointermove", (event) => {
    if (!drag) return;
    view.yaw = drag.yaw - (event.clientX - drag.x) * 0.5;
    view.pitch = Math.max(0, Math.min(90, drag.pitch + (event.clientY - drag.y) * 0.3));
    draw();
  });
  document.body.addEventListener("pointerup", () => (drag = null));
  window.addEventListener("resize", () => draw());
}

async function reread() {
  try {
    project = await app.project();
    fitBed();
  } catch (e) {
    note = { kind: "error", text: message(e) };
  }
  render();
}

async function start() {
  lang = app.context().language;
  kept.recipe = preset("clay", t("preset.clay"));
  app.onContext((c) => {
    lang = c.language;
    render();
  });
  app.onProjectChange(() => void reread());
  bind();
  const stored = await app.load<Partial<Kept>>().catch(() => null);
  let restored = false;
  if (stored?.recipe) {
    try {
      kept = { ...kept, ...stored, recipe: readRecipe(JSON.stringify(stored.recipe), t("recipe.name")), placement: { ...PLACEMENT, ...stored.placement } };
      restored = true;
    } catch {
      // A recipe this page cannot read any more: start from a preset.
    }
  }
  await reread();
  if (!restored) {
    // The first time: a preset this robot can print.
    const family = familyOf(robot()?.model ?? "");
    const id = PRESETS.find((p) => MADE_FOR[p] === family) ?? "cream";
    kept.recipe = preset(id, t(`preset.${id}` as Key));
    render();
  }
}

void start();
