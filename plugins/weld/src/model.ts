// Robot coordinates in mm. The preview moves the twin, never the project devices.
import type { DeviceInfo, Robot } from "../../sdk";

export type Point = [number, number, number];
export interface Seam { start: Point; end: Point }
export interface Job { seams: Seam[]; selected: number }
export const limit = 50;
export const sample = (): Job => ({ seams: [{ start: [-100, 650, 450], end: [100, 650, 450] }], selected: 0 });
export const length = (s: Seam) => Math.hypot(...s.end.map((v, i) => v - s.start[i]));
export const validCoordinate = (v: number) => Number.isFinite(v) && Math.abs(v) <= 10000 && Math.round(v * 1000) / 1000 === v;
const point = (v: unknown) => Array.isArray(v) && v.length === 3 && v.every(validCoordinate);

export function validJob(j: Job): boolean {
  return Array.isArray(j.seams) && j.seams.length <= limit && Number.isInteger(j.selected)
    && j.selected >= 0 && j.selected < j.seams.length && j.seams.every(s => s && point(s.start) && point(s.end));
}

export function problem(s: Seam, arm?: Robot) {
  if (length(s) < 0.01) return "short";
  const w = arm?.workspace;
  if (w && [s.start, s.end].some(([x,y,z]) => Math.hypot(x,y) > w.radius || z < w.zMin || z > w.zMax)) return "outside";
  return null;
}

export function sourceState(d?: DeviceInfo) {
  if (!d || d.model !== "welder-sim" || !d.simulated || d.kind !== "io") return "noSource";
  if (d.connection !== "connected") return "offline";
  const v = (d.state.signals as { values?: Record<string, number> } | null)?.values;
  if (v?.Fault === 1 || v?.TestFault === 1) return "fault";
  if (v?.Ready !== 1 || v.Fault !== 0 || v.ArcOn !== 0 || v.TestFault !== 0) return "unknown";
  return "ready";
}

export function preview(s: Seam, arm: Robot, power: DeviceInfo, vi: boolean): string | null {
  if (!arm.simulated || !arm.connected || arm.model !== "elbot" || !arm.arm || sourceState(power) !== "ready"
      || ![arm.id, power.id].every(id => /^[A-Za-z_][A-Za-z_0-9]*$/.test(id))
      || !point(s.start) || !point(s.end) || problem(s, arm)) return null;
  const io = "#" + power.id;
  const move = ([x,y,z]: Point, feed: number) => `G01 X${x} Y${y} Z${z} W180 U0 V0 F${feed}`;
  return [
    "; Delta X Weld · " + (vi ? "Chỉ xem chuyển động · Tắt hồ quang" : "Motion preview only · Arc off"),
    `assert(#${arm.id}.Simulated == 1 AND ${io}.Simulated == 1, "${vi ? "Chỉ mô phỏng" : "Simulation only"}")`,
    `assert(${io}.Ready == 1 AND ${io}.Fault == 0 AND ${io}.ArcOn == 0, "${vi ? "Kiểm tra Weld Simulator" : "Check Weld Simulator"}")`,
    "useFrame()", "G90", "G07 X0 Y0 Z0 W0 U-90 R0", move(s.start, 100), move(s.end, 50), "",
  ].join("\n");
}
