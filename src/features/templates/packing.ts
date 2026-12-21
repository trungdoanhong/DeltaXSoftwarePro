import type { CameraSettings, VisionJob } from "../../api/types";
import type { TraySpec } from "../paths/tray";
import { FEEDER_TABLE_Z } from "./feeder";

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

export function packingGrid(p: Packing): TraySpec {
  const dx = p.length / p.columns, dy = p.width / p.rows;
  const first = { x: sensorX - dx / 2, y: cartonY + (p.width - dy) / 2, z: packingZ };
  return { first, rowEnd: { ...first, x: first.x - dx * (p.columns - 1) },
    lastRow: { ...first, y: first.y - dy * (p.rows - 1) }, rows: p.rows, columns: p.columns, order: "rows" };
}

export function pouchCamera(camera: string, p: Packing): CameraSettings {
  return { camera, exposureUs: null, gain: null,
    simParts: { parts: [{ part: "pouch:" + p.bag, share: 1 }], spacingMm: supplyPitch, count: 1, turned: true } };
}

export function pouchJob(job: VisionJob, p: Packing): VisionJob {
  const blue = job.parts.find(part => part.name === "Blue bar");
  if (!blue || !job.belt || packingProblem(p)) throw new Error("Invalid practice belt");
  return { ...job, belt: { ...job.belt, velocity: [p.infeed, 0] },
    parts: [{ ...blue, name: "Marked pouch", shape: "marked", tolerance: 0.12,
      length: p.bag * 4, width: p.bag * 2, sizeMm: [p.bag / 2, p.bag] }] };
}
