// What a drag in the 3D view changes, the pure part: the variable write that moves a taught
// point, whether the point stays in reach, keep-out boxes moved or added, and the device
// config that saves them. Nothing here is sent to a robot. OWNER: ui-core.
import type { DeviceConfig, DeviceInfo, KeepOut, VarEntry, VarValue, Workspace } from "../../api/types";
import { reachable } from "./pointer";

/** The most keep-out boxes a robot has (the core's MAX_KEEP_OUT; CellSection.tsx has its own copy). */
export const MAX_BOXES = 20;
/** A box added in the 3D view: its side (mm) and how far its top stands above the table. */
export const NEW_BOX_SIDE = 100;
export const NEW_BOX_HEIGHT = 50;

/** Round to what the robot reports (0.001 mm), no "-0". */
function round3(value: number): number {
  const rounded = Math.round(value * 1000) / 1000;
  return Object.is(rounded, -0) ? 0 : rounded;
}

/** Round to 0.1 mm, no "-0". */
function round1(value: number): number {
  const rounded = Math.round(value * 10) / 10;
  return Object.is(rounded, -0) ? 0 : rounded;
}

/** The variable named `name` (case ignored: the variables are). */
function findVar(vars: Record<string, VarEntry>, name: string): VarEntry | null {
  if (vars[name]) return vars[name];
  const lower = name.toLowerCase();
  return Object.values(vars).find((entry) => entry.name.toLowerCase() === lower) ?? null;
}

/**
 * The variable write that moves taught point `name` to X, Y, its Z kept; null when it is not a
 * point. Send it with `api.setVar(write.name, write.value, write.persistent)`.
 */
export function pointWrite(
  vars: Record<string, VarEntry>,
  name: string,
  xy: [number, number],
): { name: string; value: VarValue; persistent: boolean } | null {
  const entry = findVar(vars, name);
  if (!entry || entry.value.type !== "point3") return null;
  const value: VarValue = { type: "point3", value: { ...entry.value.value, x: round3(xy[0]), y: round3(xy[1]) } };
  return { name: entry.name, value, persistent: entry.persistent };
}

/** Whether a point may be put there: inside the reach moves are checked against (no reach known: yes). */
export function pointAllowed(ws: Workspace | null, p: { x: number; y: number; z: number }): boolean {
  if (![p.x, p.y, p.z].every(Number.isFinite)) return false;
  return ws == null || reachable(ws, p);
}

/** The boxes with box `index` moved by xy − start, to 0.1 mm. Another index: unchanged. */
export function movedBoxes(boxes: readonly KeepOut[], index: number, xy: [number, number], start: [number, number]): KeepOut[] {
  const dx = xy[0] - start[0];
  const dy = xy[1] - start[1];
  return boxes.map((b, i) =>
    i === index
      ? { ...b, xMin: round1(b.xMin + dx), xMax: round1(b.xMax + dx), yMin: round1(b.yMin + dy), yMax: round1(b.yMax + dy) }
      : { ...b },
  );
}

/**
 * The boxes with a 100 × 100 mm box centred at `centre`, its top 50 mm above the table (the
 * floor `floorZ` when the robot has no table height). Already MAX_BOXES, or a blank name:
 * unchanged. The name is the caller's (translated, e.g. `control.cell.boxN`), cut to the core's
 * 40 characters.
 */
export function addedBox(
  boxes: readonly KeepOut[],
  name: string,
  centre: [number, number],
  tableZ: number | null,
  floorZ: number,
): KeepOut[] {
  const out = boxes.map((b) => ({ ...b }));
  const label = name.trim().slice(0, 40);
  if (out.length >= MAX_BOXES || !label) return out;
  const half = NEW_BOX_SIDE / 2;
  const [cx, cy] = [round1(centre[0]), round1(centre[1])];
  out.push({
    name: label,
    xMin: round1(cx - half),
    xMax: round1(cx + half),
    yMin: round1(cy - half),
    yMax: round1(cy + half),
    topZ: round1((tableZ ?? floorZ) + NEW_BOX_HEIGHT),
  });
  return out;
}

/** The device config that saves these boxes (`api.updateDevice(config)`), every other option kept. */
export function boxesSave(device: DeviceInfo, boxes: KeepOut[]): DeviceConfig {
  return { ...device.config, options: { ...device.config.options, keepOut: boxes.map((b) => ({ ...b })) } };
}
