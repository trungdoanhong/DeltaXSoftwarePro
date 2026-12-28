// Where a belt lies in the drawing of the cell, set by hand: moved sideways, and where it
// starts and ends. The numbers of Vision, step Output, and what a drag in the 3D view turns
// into. A drawing only: nothing here changes what a camera sees or where a robot picks.
// OWNER: ui-cellmap.
import type { BeltDrawing } from "../../api/types";
import type { CellBelt, Xy } from "./model";

/** What of a belt is held: its side (moved across), or the end the parts come in or leave at. */
export type BeltGrip = "shift" | "from" | "to";

export const SHIFT_LIMIT = 3000;
export const END_LIMIT = 10000;
/** A belt is never drawn shorter than this (the core's `SHORTEST`), mm. */
export const SHORTEST = 100;

/** The drawing with one number changed; null when nothing is set any more. */
export function drawnWith(drawn: BeltDrawing | null | undefined, change: Partial<BeltDrawing>): BeltDrawing | null {
  const next = { shift: drawn?.shift ?? 0, from: drawn?.from ?? null, to: drawn?.to ?? null, ...change };
  return next.shift === 0 && next.from === null && next.to === null ? null : next;
}

/** A belt's strip as drawn: along it (u) and across it (v, to the left of the way it runs). */
function strip(belt: CellBelt) {
  const length = Math.hypot(belt.direction[0], belt.direction[1]);
  if (!(length > 1e-9) || belt.band.length < 3) return null;
  const u: Xy = [belt.direction[0] / length, belt.direction[1] / length];
  const v: Xy = [-u[1], u[0]];
  const along = belt.band.map((p) => p[0] * u[0] + p[1] * u[1]);
  const across = belt.band.map((p) => p[0] * v[0] + p[1] * v[1]);
  const zero = belt.origin[0] * u[0] + belt.origin[1] * u[1];
  return { u, v, zero, from: Math.min(...along), to: Math.max(...along), low: Math.min(...across), high: Math.max(...across) };
}

/** Where each grip of a belt is, the way it moves and the number it stands at. */
export function beltGrips(belt: CellBelt): { grip: BeltGrip; at: Xy; way: Xy; value: number }[] {
  const s = strip(belt);
  if (!s) return [];
  const { u, v, zero, from, to, low, high } = s;
  const at = (a: number, c: number): Xy => [a * u[0] + c * v[0], a * u[1] + c * v[1]];
  const middle = (low + high) / 2;
  return [
    { grip: "shift", at: at((from + to) / 2, middle), way: v, value: belt.drawn?.shift ?? 0 },
    { grip: "from", at: at(from, middle), way: u, value: from - zero },
    { grip: "to", at: at(to, middle), way: u, value: to - zero },
  ];
}

/** The number kept within what may be set, and the belt no shorter than it may be. */
export function gripLimited(belt: CellBelt, grip: BeltGrip, value: number): number {
  const s = strip(belt);
  if (!s) return value;
  if (grip === "shift") return Math.max(-SHIFT_LIMIT, Math.min(SHIFT_LIMIT, value));
  if (grip === "from") return Math.max(-END_LIMIT, Math.min(Math.floor(s.to - s.zero - SHORTEST), value));
  return Math.min(END_LIMIT, Math.max(Math.ceil(s.from - s.zero + SHORTEST), value));
}

/** The belt with one grip moved to `value`: how it is drawn until the core has laid it out again. */
export function beltAt(belt: CellBelt, grip: BeltGrip, value: number): CellBelt {
  const s = strip(belt);
  if (!s) return belt;
  const { u, v, zero } = s;
  let { from, to, low, high } = s;
  if (grip === "shift") {
    const by = value - (belt.drawn?.shift ?? 0);
    low += by;
    high += by;
  } else if (grip === "from") from = zero + value;
  else to = zero + value;
  const at = (a: number, c: number): Xy => [a * u[0] + c * v[0], a * u[1] + c * v[1]];
  return { ...belt, drawn: drawnWith(belt.drawn, { [grip]: value }), band: [at(from, low), at(to, low), at(to, high), at(from, high)] };
}
