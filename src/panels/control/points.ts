// Taught points: robot positions saved as project variables of type point3, so programs use
// them as `#P1.X`. Pure helpers; the section lives in PointsSection.tsx. OWNER: ui-core.
import type { Point3, Position, PositionTarget, VarEntry, VarValue } from "../../api/types";
import { naturalCompare } from "../variables/values";

export interface TaughtPoint {
  name: string;
  point: Point3;
}

/** Every point3 variable, in natural name order. */
export function taughtPoints(vars: Record<string, VarEntry>): TaughtPoint[] {
  const out: TaughtPoint[] = [];
  for (const entry of Object.values(vars)) {
    if (entry.value.type === "point3") out.push({ name: entry.name, point: entry.value.value });
  }
  return out.sort((a, b) => naturalCompare(a.name, b.name));
}

/** The first free name P1, P2, … (case ignored: the variables are). */
export function nextPointName(vars: Record<string, VarEntry>, prefix = "P"): string {
  const taken = new Set(Object.keys(vars).map((name) => name.toLowerCase()));
  for (let n = 1; ; n++) {
    const name = `${prefix}${n}`;
    if (!taken.has(name.toLowerCase())) return name;
  }
}

/** Round to what the robot reports (0.001 mm) so stored points read cleanly. */
function round(value: number): number {
  const rounded = Math.round(value * 1000) / 1000;
  return Object.is(rounded, -0) ? 0 : rounded;
}

/**
 * The robot's current XYZ as a variable value, or null while the position is unknown. On an
 * arm (`turn`) the point also keeps how the tool is turned: W U V.
 */
export function pointFromPosition(position: Position | null | undefined, turn = false): VarValue | null {
  if (!position) return null;
  const value: Point3 = { x: round(position.x), y: round(position.y), z: round(position.z) };
  if (turn && position.w != null && position.u != null && position.v != null) {
    value.w = round(position.w);
    value.u = round(position.u);
    value.v = round(position.v);
  }
  return { type: "point3", value };
}

/** Whether a point keeps a tool turn. */
export function hasTurn(point: Point3 | null | undefined): boolean {
  return point?.w != null && point.u != null && point.v != null;
}

/** The program line that moves to a taught point, with its tool turn when it has one. */
export function moveLine(name: string, point?: Point3 | null): string {
  const turn = hasTurn(point) ? ` W[#${name}.W] U[#${name}.U] V[#${name}.V]` : "";
  return `G01 X[#${name}.X] Y[#${name}.Y] Z[#${name}.Z]${turn}`;
}

/** Where Go to sends the robot for a taught point. */
export function pointTarget(point: Point3): PositionTarget {
  return hasTurn(point) ? { x: point.x, y: point.y, z: point.z, w: point.w, u: point.u, v: point.v } : { x: point.x, y: point.y, z: point.z };
}

/** A six-joint arm's tool: its tip in the flange's frame, mm (`x y` across, `z` along). */
export type ToolTip = [number, number, number];

/** The tool tip of a robot's options, or null when it is not set (the tip is the flange). */
export function toolTipOf(length: number | null | undefined, offset: readonly number[] | null | undefined): ToolTip | null {
  const tip: ToolTip = [offset?.[0] ?? 0, offset?.[1] ?? 0, length ?? 0];
  return tip.every((v) => Math.abs(v) < 1e-9) ? null : tip;
}

/**
 * An arm's taught point moved for a new tool, so the arm still goes where it went: the point
 * is of the old tool's tip, the same flange carries the new one. Null for a point without a
 * tool turn (it cannot be moved).
 */
export function pointForTool(point: Point3, from: ToolTip | null, to: ToolTip | null): Point3 | null {
  if (!hasTurn(point)) return null;
  const rad = Math.PI / 180;
  const [sw, cw] = [Math.sin(point.w! * rad), Math.cos(point.w! * rad)];
  const [su, cu] = [Math.sin(point.u! * rad), Math.cos(point.u! * rad)];
  const [sv, cv] = [Math.sin(point.v! * rad), Math.cos(point.v! * rad)];
  // R = Rz(v) · Ry(u) · Rx(w), as the robot turns its tool.
  const r = [
    [cv * cu, cv * su * sw - sv * cw, cv * su * cw + sv * sw],
    [sv * cu, sv * su * sw + cv * cw, sv * su * cw - cv * sw],
    [-su, cu * sw, cu * cw],
  ];
  const d = [0, 1, 2].map((i) => (to?.[i] ?? 0) - (from?.[i] ?? 0));
  const shift = r.map((row) => row[0] * d[0] + row[1] * d[1] + row[2] * d[2]);
  return { ...point, x: round(point.x + shift[0]), y: round(point.y + shift[1]), z: round(point.z + shift[2]) };
}
