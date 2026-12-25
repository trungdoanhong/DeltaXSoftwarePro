import type { CameraSettings, VisionJob } from "../../api/types";
import type { TraySpec } from "../paths/tray";
import { FEEDER_MODEL, FEEDER_PROFILE, FEEDER_TABLE_Z } from "./feeder";

// Only these XS fixtures have a four-axis packing setup. The D800
// practice surface sits inside its own workspace, below Z = -728 mm.
export function packingRig(profile: string) {
  if (profile === FEEDER_PROFILE) return { model: FEEDER_MODEL, tableZ: FEEDER_TABLE_Z };
  if (profile === "delta-x-s-d800") return { model: `${profile}?axes=4`, tableZ: -825 };
  return null;
}

// The dimensions are internal dimensions. At the rising edge the front
// wall crosses X = -50 mm. Pocket offsets travel with this edge.
export interface Packing {
  bag: number;
  length: number;
  width: number;
  rows: number;
  columns: number;
  infeed: number;
  outfeed: number;
}
export const standardPack: Packing = { bag: 40, length: 112, width: 72, rows: 1, columns: 2, infeed: 30, outfeed: 28 };
export const cartonY = -150;
export const sensorX = -50;
export const supplyPitch = 75;
export const boxPitch = 250;
export const packingZ = FEEDER_TABLE_Z + 3;
export const packFields = {
  bag: [32, 40, 48], length: [96, 112, 144, 168], width: [60, 72, 88],
  rows: [1, 2], columns: [1, 2, 3], infeed: [20, 30, 40], outfeed: [12, 20, 28, 40],
};

export function packingProblem(p: Packing) {
  if ((Object.keys(packFields) as (keyof Packing)[]).some(k => !packFields[k].includes(p[k]))) return "range";
  if (p.bag + 8 > p.length / p.columns || p.bag / 2 + 8 > p.width / p.rows) return "fit";
  return null;
}

export function packingGrid(p: Packing, z = packingZ): TraySpec {
  const dx = p.length / p.columns, dy = p.width / p.rows;
  const first = { x: sensorX - dx / 2, y: cartonY + (p.width - dy) / 2, z };
  return { first, rowEnd: { ...first, x: first.x - dx * (p.columns - 1) },
    lastRow: { ...first, y: first.y - dy * (p.rows - 1) }, rows: p.rows, columns: p.columns, order: "rows" };
}

export function pouchCamera(camera: string, p: Packing): CameraSettings {
  return { camera, exposureUs: null, gain: null,
    simParts: { parts: [{ part: "pouch:" + p.bag, share: 1 }], spacingMm: supplyPitch, count: 1, turned: true },
    simSpeed: p.infeed };
}

/** `marked`: read the direction from the white mark. Otherwise only the edges count. */
export function pouchJob(job: VisionJob, p: Packing, marked = true): VisionJob {
  const blue = job.parts.find(part => part.name === "Blue bar");
  if (!blue || !job.belt || packingProblem(p)) throw new Error("Invalid practice belt");
  return { ...job, belt: { ...job.belt, velocity: [p.infeed, 0] },
    parts: [{ ...blue, name: marked ? "Marked pouch" : "Pouch", shape: marked ? "marked" : "any", tolerance: 0.12,
      length: p.bag * 4, width: p.bag * 2, sizeMm: [p.bag / 2, p.bag] }] };
}
