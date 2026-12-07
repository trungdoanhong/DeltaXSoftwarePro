// Pure geometry for the workspace view: the reach the app checks moves against (the
// profile's cylinder, narrowed by the device's own limits) and where things land on the
// drawing. OWNER: ui-core.
import type { Workspace } from "../../api/types";

/** The reach moves are checked against: the profile's, narrowed by the device options. */
export function effectiveWorkspace(profile: Workspace | null, device: Workspace | null): Workspace | null {
  if (!profile) return device;
  if (!device) return profile;
  return {
    ...profile,
    radius: Math.min(profile.radius, device.radius),
    zMin: Math.max(profile.zMin, device.zMin),
    zMax: Math.min(profile.zMax, device.zMax),
  };
}

export interface Box {
  /** Drawing units per millimetre. */
  scale: number;
  width: number;
  height: number;
  /** Turn robot millimetres into drawing coordinates (y grows downwards on screen). */
  at(h: number, v: number): [number, number];
  /** The inverse: a point of the drawing back to robot millimetres. */
  from(px: number, py: number): [number, number];
}

const PAD = 14;

/** Top view: X to the right, Y up, the reach circle centred. */
export function topBox(ws: Workspace, size: number): Box {
  const scale = (size - 2 * PAD) / (2 * ws.radius);
  const c = size / 2;
  return {
    scale,
    width: size,
    height: size,
    at: (x, y) => [c + x * scale, c - y * scale],
    from: (px, py) => [(px - c) / scale, (c - py) / scale],
  };
}

/** Side view: X to the right, Z up, the reach band between zMin and zMax. */
export function sideBox(ws: Workspace, width: number): Box {
  const scale = (width - 2 * PAD) / (2 * ws.radius);
  const height = Math.round((ws.zMax - ws.zMin) * scale + 2 * PAD);
  return {
    scale,
    width,
    height,
    at: (x, z) => [width / 2 + x * scale, PAD + (ws.zMax - z) * scale],
    from: (px, py) => [(px - width / 2) / scale, ws.zMax - (py - PAD) / scale],
  };
}

/** Whether a point is inside the reach the app checks (to 0.01 mm). */
export function inside(ws: Workspace, x: number, y: number, z: number): boolean {
  const eps = 0.01;
  return Math.hypot(x, y) <= ws.radius + eps && z >= ws.zMin - eps && z <= ws.zMax + eps;
}

/** Grid rings every `step` mm inside the radius (50 mm, or 100 mm for big robots). */
export function rings(ws: Workspace): number[] {
  const step = ws.radius > 400 ? 100 : 50;
  const out: number[] = [];
  for (let r = step; r < ws.radius - 1; r += step) out.push(r);
  return out;
}

/** Width of one character of a point's name (10 px monospace) and the height of a name. */
const CHAR_W = 6.1;
const LABEL_H = 11;

export interface PlacedLabel {
  at: [number, number];
  /** Where the name goes; null when every place would cover another name (the tooltip still has it). */
  label: { x: number; y: number; anchor: "start" | "end" } | null;
}

/**
 * Puts each point's name next to its diamond where it covers no name placed before it: above
 * right, below right, above left, below left. A name with no free place is left out.
 */
export function placeLabels(marks: { name: string; at: [number, number] }[]): PlacedLabel[] {
  const boxes: [number, number, number, number][] = [];
  return marks.map(({ name, at: [cx, cy] }) => {
    const w = name.length * CHAR_W;
    const tries: { x: number; y: number; anchor: "start" | "end"; box: [number, number, number, number] }[] = [
      { x: cx + 6, y: cy - 5, anchor: "start", box: [cx + 6, cy - 5 - LABEL_H + 2, cx + 6 + w, cy - 5 + 2] },
      { x: cx + 6, y: cy + 13, anchor: "start", box: [cx + 6, cy + 13 - LABEL_H + 2, cx + 6 + w, cy + 13 + 2] },
      { x: cx - 6, y: cy - 5, anchor: "end", box: [cx - 6 - w, cy - 5 - LABEL_H + 2, cx - 6, cy - 5 + 2] },
      { x: cx - 6, y: cy + 13, anchor: "end", box: [cx - 6 - w, cy + 13 - LABEL_H + 2, cx - 6, cy + 13 + 2] },
    ];
    const free = tries.find((t) => boxes.every((b) => t.box[2] <= b[0] || t.box[0] >= b[2] || t.box[3] <= b[1] || t.box[1] >= b[3]));
    if (!free) return { at: [cx, cy], label: null };
    boxes.push(free.box);
    return { at: [cx, cy], label: { x: free.x, y: free.y, anchor: free.anchor } };
  });
}
