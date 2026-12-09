// What comes out of the nozzle, as numbers: the bead, the speeds, how the flow lags behind
// its switch, how long a layer needs, how much the part shrinks afterwards. Presets for the
// materials people print with a Delta X; every number is the user's to change. Pure.

export interface Material {
  /** Nozzle opening, mm (for the user; the bead width is what counts). */
  nozzle: number;
  /** Width and height of the bead, mm, and the first layer's height. */
  width: number;
  layer: number;
  first: number;
  /** Share of the flow in the first layer (more, to stick). */
  firstFlow: number;
  /** mm/s printing, printing the first layer, travelling. */
  speed: number;
  firstSpeed: number;
  travel: number;
  /** mm the nozzle lifts to travel between strokes of a layer. */
  hop: number;
  /** ms to wait after the flow starts, before moving (pressure building up). */
  leadMs: number;
  /** mm before the end of a stroke the flow is stopped (the material keeps coming). */
  earlyOff: number;
  /** Shortest time a layer may take, s: the program waits for a layer to set. */
  minLayer: number;
  /** °C of a hot end the robot heats itself (Delta X 2); 0 = none. */
  temperature: number;
  /** % the part shrinks after printing (drying, firing): the form is printed that much larger. */
  shrink: number;
}

export type MaterialId = "clay" | "porcelain" | "cream" | "chocolate" | "mortar" | "pla" | "metal";

export const MATERIALS: Record<MaterialId, Material> = {
  clay: { nozzle: 3, width: 3.6, layer: 1.8, first: 1.5, firstFlow: 1.2, speed: 20, firstSpeed: 12, travel: 60, hop: 3, leadMs: 300, earlyOff: 3, minLayer: 0, temperature: 0, shrink: 12 },
  porcelain: { nozzle: 2, width: 2.4, layer: 1.2, first: 1, firstFlow: 1.15, speed: 18, firstSpeed: 10, travel: 60, hop: 3, leadMs: 250, earlyOff: 2, minLayer: 0, temperature: 0, shrink: 15 },
  cream: { nozzle: 4, width: 4.5, layer: 2.5, first: 2, firstFlow: 1, speed: 25, firstSpeed: 20, travel: 80, hop: 5, leadMs: 150, earlyOff: 2, minLayer: 0, temperature: 0, shrink: 0 },
  chocolate: { nozzle: 1.5, width: 2, layer: 1.2, first: 1, firstFlow: 1, speed: 15, firstSpeed: 10, travel: 60, hop: 3, leadMs: 100, earlyOff: 1.5, minLayer: 10, temperature: 0, shrink: 0 },
  mortar: { nozzle: 6, width: 8, layer: 4, first: 4, firstFlow: 1, speed: 30, firstSpeed: 25, travel: 60, hop: 8, leadMs: 1500, earlyOff: 15, minLayer: 60, temperature: 0, shrink: 0 },
  pla: { nozzle: 0.4, width: 0.45, layer: 0.2, first: 0.25, firstFlow: 1.05, speed: 30, firstSpeed: 15, travel: 120, hop: 0.6, leadMs: 0, earlyOff: 0, minLayer: 5, temperature: 205, shrink: 0 },
  metal: { nozzle: 1, width: 5, layer: 1.8, first: 1.8, firstFlow: 1, speed: 6, firstSpeed: 5, travel: 40, hop: 10, leadMs: 300, earlyOff: 0, minLayer: 0, temperature: 0, shrink: 0 },
};

/** Cross-section of the bead, mm²: a rectangle with round sides. */
export function beadArea(width: number, height: number): number {
  const w = Math.max(width, height);
  return (w - height) * height + Math.PI * (height / 2) ** 2;
}

/** What each value may be. */
export const MATERIAL_LIMITS: Record<keyof Material, [number, number]> = {
  nozzle: [0.1, 60],
  width: [0.1, 80],
  layer: [0.05, 40],
  first: [0.05, 40],
  firstFlow: [0.2, 3],
  speed: [0.5, 500],
  firstSpeed: [0.5, 500],
  travel: [1, 1000],
  hop: [0, 100],
  leadMs: [0, 60000],
  earlyOff: [0, 200],
  minLayer: [0, 3600],
  temperature: [0, 300],
  shrink: [0, 40],
};

export function materialProblems(m: Material): (keyof Material)[] {
  const out = (Object.keys(MATERIAL_LIMITS) as (keyof Material)[]).filter((k) => {
    const [lo, hi] = MATERIAL_LIMITS[k];
    return !(m[k] >= lo && m[k] <= hi);
  });
  // A layer higher than its bead is wide does not lie on the one below.
  if (m.layer > m.width && !out.includes("layer")) out.push("layer");
  return out;
}
