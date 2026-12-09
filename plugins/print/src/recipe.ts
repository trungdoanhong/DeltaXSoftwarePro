// A recipe: everything a print needs except the robot and where the part stands. It is
// what the page keeps, what a preset fills in, and what the user copies out to share and
// reads back in. Pure.

import { VESSEL, type Section, type Vessel } from "./forms";
import { MATERIALS, type Material, type MaterialId } from "./material";
import type { Hook } from "./process";
import { FILAMENT_175, TOOL, type Tool } from "./tool";
import { STRATEGY, TEXTURE, type Modifier, type Strategy } from "./toolpath";

export type SourceKind = "vessel" | "stl" | "drawing";

export interface Recipe {
  format: "deltax-print/1";
  name: string;
  source: SourceKind;
  vessel: Vessel;
  /** STL: scale and turn about Z (degrees); the file itself is picked again. */
  stl: { scale: number; turn: number };
  /** Drawing: width the drawing is scaled to, and the wall height, mm. */
  drawing: { width: number; height: number };
  strategy: Strategy;
  modifiers: Modifier[];
  material: Material;
  materialId: MaterialId | "own";
  tool: Tool;
  hooks: Hook[];
  /** mm a run may stray from the true path to save points. */
  tolerance: number;
}

export type PresetId = "clay" | "cream" | "chocolate" | "mortar" | "pla" | "metal";
export const PRESETS: PresetId[] = ["clay", "cream", "chocolate", "mortar", "pla", "metal"];

const vessel = (v: Partial<Vessel> & { section?: Section }): Vessel => ({ ...VESSEL, ...v });

function base(name: string, materialId: MaterialId): Recipe {
  return {
    format: "deltax-print/1",
    name,
    source: "vessel",
    vessel: { ...VESSEL },
    stl: { scale: 1, turn: 0 },
    drawing: { width: 60, height: 10 },
    strategy: { ...STRATEGY },
    modifiers: [],
    material: { ...MATERIALS[materialId] },
    materialId,
    tool: structuredClone(TOOL),
    hooks: [],
    tolerance: 0.05,
  };
}

/** A preset recipe; `name` is the user's words for it. */
export function preset(id: PresetId, name: string): Recipe {
  switch (id) {
    // Clay on a Delta X S: an auger on axis W, a spiral with a textured wall.
    case "clay":
      return {
        ...base(name, "clay"),
        vessel: vessel({ height: 120, bottom: 40, top: 55, belly: 12, bellyAt: 0.45 }),
        strategy: { ...STRATEGY, kind: "spiral", bottom: 3 },
        modifiers: [{ ...TEXTURE, amplitude: 2, waves: 18, turn: 3, from: 6 } as Modifier],
        tool: { ...TOOL, kind: "axis", valve: null, pwm: null, perMm3: 0.01, retract: 0, retractSpeed: 10, lines: {} },
      };
    // Cream through a valve: a five-pointed star, a few layers high.
    case "cream":
      return {
        ...base(name, "cream"),
        vessel: vessel({ height: 10, bottom: 40, top: 40, belly: 0, section: "star", sides: 5, depth: 0.35 }),
        strategy: { ...STRATEGY, kind: "layers", walls: 1, bottom: 0 },
        tool: { ...TOOL, kind: "valve", valve: 0, pwm: null },
      };
    // Chocolate from a heated syringe: pressure by PWM, a valve, time for each layer to set.
    case "chocolate":
      return {
        ...base(name, "chocolate"),
        vessel: vessel({ height: 15, bottom: 25, top: 25, belly: 0, section: "polygon", sides: 6 }),
        strategy: { ...STRATEGY, kind: "layers", walls: 2, bottom: 2 },
        tool: { ...TOOL, kind: "pwm", valve: 0, pwm: 0, level: 0.6 },
      };
    // Mortar from a pump: pump on and its speed, a spiral cylinder, a minute a layer, a lift
    // on a slider every 20 layers (off until the slider is there).
    case "mortar":
      return {
        ...base(name, "mortar"),
        vessel: vessel({ height: 200, bottom: 100, top: 100, belly: 0 }),
        strategy: { ...STRATEGY, kind: "spiral", bottom: 0 },
        tool: { ...TOOL, kind: "pwm", valve: 0, pwm: 1, level: 0.8 },
        hooks: [{ at: "layerEnd", every: 20, from: 20, enabled: false, steps: [{ kind: "lift", device: "slider0", mm: 80, start: 0 }] }],
      };
    // Plastic on a Delta X 2: its printer head (W) and hot end, two walls, a solid bottom.
    case "pla":
      return {
        ...base(name, "pla"),
        vessel: vessel({ height: 20, bottom: 15, top: 15, belly: 0, section: "square", squareness: 8 }),
        strategy: { ...STRATEGY, kind: "layers", walls: 2, bottom: 3, wallOn: "inside", resolution: 0.5 },
        tool: { ...TOOL, kind: "axis", valve: null, pwm: null, perMm3: FILAMENT_175, retract: 1, retractSpeed: 30 },
        tolerance: 0.02,
      };
    // Welding wire, layer on layer (experimental): the torch's trigger on an output, the
    // direction turned each layer, a minute to cool, the operator checks before the arc.
    case "metal":
      return {
        ...base(name, "metal"),
        vessel: vessel({ height: 40, bottom: 30, top: 30, belly: 0 }),
        strategy: { ...STRATEGY, kind: "layers", walls: 1, bottom: 0, alternate: true, seamTurn: 90 },
        tool: { ...TOOL, kind: "valve", valve: 1, pwm: null },
        hooks: [
          { at: "start", every: 1, from: 1, enabled: true, steps: [{ kind: "operator", text: "" }] },
          { at: "layerEnd", every: 1, from: 1, enabled: true, steps: [{ kind: "wait", seconds: 60 }] },
        ],
      };
  }
}

/** A recipe read back from text, with anything missing taken from the defaults. Throws when it is not one. */
export function readRecipe(text: string, fallbackName: string): Recipe {
  const v = JSON.parse(text) as Partial<Recipe>;
  if (!v || typeof v !== "object" || v.format !== "deltax-print/1") throw new Error("not a Delta X Print recipe");
  const d = base(fallbackName, "clay");
  return {
    ...d,
    ...v,
    format: "deltax-print/1",
    name: typeof v.name === "string" && v.name.trim() ? v.name : fallbackName,
    vessel: { ...d.vessel, ...v.vessel },
    stl: { ...d.stl, ...v.stl },
    drawing: { ...d.drawing, ...v.drawing },
    strategy: { ...d.strategy, ...v.strategy },
    modifiers: Array.isArray(v.modifiers) ? v.modifiers : [],
    material: { ...d.material, ...v.material },
    tool: { ...d.tool, ...v.tool, lines: { ...(v.tool?.lines ?? {}) } },
    hooks: Array.isArray(v.hooks) ? v.hooks : [],
  };
}
