import type { DeviceInfo, Point3, VarEntry, VarValue } from "../../api/types";
import { listPoints, trayPoints } from "../paths/tray";

export const FEEDER_PROFILE = "delta-x-s-d600";
export const FEEDER_MODEL = `${FEEDER_PROFILE}?axes=4`;
export const FEEDER_TABLE_Z = -705;
export const trayRanges = { rows: [1, 2], columns: [1, 4], pitch: [40, 64], offset: [-80, 80] } as const;
export const trayFields = Object.keys(trayRanges) as (keyof typeof trayRanges)[];
export const defaultTray = { rows: 1, columns: 3, pitch: 48, offset: 0 };
export type FeederTray = typeof defaultTray;

export function feederRobot(devices: DeviceInfo[]) {
  const robot = devices[0];
  if (devices.length !== 1 || !robot) return null;
  const { profile, link, options } = robot.config;
  return profile === FEEDER_PROFILE && link.type === "simulated" && link.model === FEEDER_MODEL &&
    options.extraAxes === 1 && options.tableZ === FEEDER_TABLE_Z ? robot : null;
}

export function feederProject(vars: Record<string, VarEntry>) {
  return vars.Tray?.persistent && vars.Wait?.value.type === "point3" && vars.Part?.value.type === "point3" &&
    vars.Speed?.value.type === "number" && !!readFeederTray(vars.Tray.value);
}

export function feederSlots({ rows, columns, pitch, offset }: FeederTray): Point3[] {
  const first = { x: offset - (columns - 1) * pitch / 2, y: -116, z: FEEDER_TABLE_Z + 3 };
  return trayPoints({ rows, columns, first, order: "rows",
    rowEnd: { ...first, x: first.x + (columns - 1) * pitch },
    lastRow: { ...first, y: first.y - 36 * (rows - 1) },
  });
}

export function validFeederTray(s: FeederTray) {
  return trayFields.every(key => {
    const [min, max] = trayRanges[key];
    return Number.isInteger(s[key]) && s[key] >= min && s[key] <= max;
  }) && feederSlots(s).every(p => Math.hypot(p.x, p.y) <= 220);
}

// Only offer the simple editor for a matching grid. Never flatten a custom list.
export function readFeederTray(value?: VarValue): FeederTray | null {
  const points = value && listPoints(value);
  if (!points?.length || points.length > 8) return null;
  const columns = points.filter(p => p.y === points[0].y).length;
  const pitch = columns > 1 ? points[1].x - points[0].x : defaultTray.pitch;
  const spec = { rows: points.length / columns, columns, pitch, offset: points[0].x + (columns - 1) * pitch / 2 };
  return validFeederTray(spec) && feederSlots(spec).every(({ x, y, z }, i) =>
    x === points[i].x && y === points[i].y && z === points[i].z) ? spec : null;
}
