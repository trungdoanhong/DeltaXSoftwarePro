// Taught points: robot positions saved as project variables of type point3, so programs use
// them as `#P1.X`. Pure helpers; the section lives in PointsSection.tsx. OWNER: ui-core.
import type { Point3, Position, VarEntry, VarValue } from "../../api/types";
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

/** The robot's current XYZ as a variable value, or null while the position is unknown. */
export function pointFromPosition(position: Position | null | undefined): VarValue | null {
  if (!position) return null;
  return { type: "point3", value: { x: round(position.x), y: round(position.y), z: round(position.z) } };
}

/** The program line that moves to a taught point. */
export function moveLine(name: string): string {
  return `G01 X[#${name}.X] Y[#${name}.Y] Z[#${name}.Z]`;
}
