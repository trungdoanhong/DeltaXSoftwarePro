// Geometry in the robot frame. Tray / pallet and the exercises share the same point list.
import type { DeviceInfo, Point3, VarEntry, VarValue } from "../../../api/types";
import { trayPoints, trayValue } from "../../paths/tray";

export const courseKey = "academy.elbot.v1";
export const tcp = 60;
export const pitch = 50;
export const partHeight = 25;
export const travel = 400;
export const interrupted = 3;
export const chapters = [[1, 2, 3], [4, 5, 6], [7, 8, 9, 10]];
export const ids = chapters.flat();
export const answers = [6, -90, 0, 700, 0, 6, 1, pitch, 300 + partHeight, interrupted + 1];
const pose = (x: number, y: number): Point3 => ({ x, y, z: 300, w: 180, u: 0, v: 0 });
export const pick = pose(0, 700);
export const corners = { A: pose(150, 600), B: pose(150 + pitch * 3, 600), C: pose(150, 600 + pitch) };
export const slots = trayPoints({ first: corners.A, rowEnd: corners.B, lastRow: corners.C, rows: 2, columns: 4, order: "rows" });
export type Vars = Record<string, VarEntry>;

export function practiceRobot(devices: DeviceInfo[], vars: Vars) {
  const d = devices[0];
  const marker = vars.ElbotAcademy?.value;
  return devices.length === 1 && d.config.profile === "elbot" && d.config.link.type === "simulated" &&
    d.config.link.model === "elbot" && marker?.type === "number" && marker.value === 1 ? d : null;
}

export function hasTool(d: DeviceInfo) {
  const o = d.config.options;
  return o.toolLength === tcp && !o.toolOffset?.some(n => n !== 0) && !o.frameName && o.endEffector === "vacuum";
}

export function samples(id: number): Record<string, VarValue> {
  const points = id === 7 ? { Pick: pick, Place: corners.A } : { Pick: pick, ...corners };
  const result: Record<string, VarValue> = {};
  for (const [name, value] of Object.entries(points)) result[name] = { type: "point3", value };
  if (id >= 9) result.Tray = trayValue(slots);
  return result;
}

export const sameXYZ = (a: Pick<Point3, "x" | "y" | "z">, b: Point3) => Math.hypot(a.x - b.x, a.y - b.y, a.z - b.z) < .1;
export function taughtAt(entry: VarEntry | undefined, target: Point3) {
  const p = entry?.value;
  if (!entry?.persistent || p?.type !== "point3" || !sameXYZ(p.value, target)) return false;
  const { w, u, v } = p.value;
  return w != null && u != null && v != null && Math.abs(Math.abs(w)-180) < .1 && Math.abs(u) < .1 && Math.abs(v) < .1;
}

export function validTray(entry?: VarEntry) {
  const list = entry?.value;
  return !!entry?.persistent && list?.type === "list" && list.value.length === slots.length &&
    list.value.every((v, i) => v.type === "point3" && sameXYZ(v.value, slots[i]));
}

export function destinations(id: number) {
  if (id === 7) return slots.slice(0, 1);
  if (id === 9) return [...slots, ...slots.map(p => ({ ...p, z: p.z + partHeight }))];
  return slots.slice(id === 10 ? interrupted : 0);
}

// Explicitly address the guarded simulator on every physical line. No auto-home,
// stop reset or command retry, including on the interrupted tray.
export function program(id: number, robot: string) {
  if (id < 7 || !ids.includes(id) || !/^robot\d+$/.test(robot)) throw new Error("Invalid training program");
  const fixed = id === 7, stack = id === 9, recover = id === 10;
  const output = [
    '; Elbot Academy / simulator only',
    `assert(#${robot}.Simulated == 1, "Use an Elbot simulator")`,
    ...(!fixed ? ['assert(#Tray.Count == 8, "Expected a 2 x 4 tray")'] : []),
    ...(recover ? [`assert(#ElbotCount == ${interrupted}, "Reconcile the partial tray first")`] : ["#ElbotCount = 0"]),
    `#TravelZ = ${travel}`,
    robot + " G90", robot + " M05 D0",
    robot + " G07 X0 Y0 Z0 W0 U-90 R0 F30",
    robot + " Position", robot + " Angle",
  ];
  if (stack) output.push("FOR #Layer = 0 TO 1");
  if (!fixed) output.push((stack ? "    " : "") + "FOR EACH #Slot IN #Tray");
  if (recover) output.push(`    IF #Slot >= ${interrupted}`);
  const indent = fixed ? "" : stack || recover ? "        " : "    ";
  const to = fixed ? "#Place." : "#Slot_current_";
  const layer = stack ? ` + #Layer * ${partHeight}` : "";
  for (const line of [
    "G01 X[#Pick.X] Y[#Pick.Y] Z[#TravelZ] W180 U0 V0 F200",
    "G01 Z[#Pick.Z] F80", "M03 D0 W1", "G04 P300", "G01 Z[#TravelZ] F80",
    `G01 X[${to}X] Y[${to}Y] Z[#TravelZ] F200`,
    `G01 Z[${to}Z${layer}] F80`, "M05 D0", "G04 P300", "G01 Z[#TravelZ] F80",
  ]) output.push(indent + robot + " " + line);
  output.push(indent + "#ElbotCount = #ElbotCount + 1");
  if (recover) output.push("    ENDIF");
  if (!fixed) output.push((stack ? "    " : "") + "ENDFOR");
  if (stack) output.push("ENDFOR");
  output.push(`assert(#ElbotCount == ${fixed ? 1 : stack ? 16 : 8}, "Incomplete batch")`, "");
  return output.join("\n");
}
