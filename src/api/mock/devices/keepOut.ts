// The table and the keep-out boxes refuse a move whose tool would go into them, as the core
// does (crates/deltax-protocol/src/family/robot/keep_out.rs): a move that starts inside one
// may go out or up, not deeper. The mock checks the tip's straight line between its ends
// (and an arc's circle); the core also follows a turning tool's swing.

import type { DeviceOptions, DeviceState, KeepOut } from "../../types";

/** How far below the table the tool may go, mm (`TABLE_TOLERANCE_MM` in the core). */
export const TABLE_TOLERANCE_MM = 1;

type P = [number, number, number];

const depthInTable = (table: number, p: P) => Math.max(0, table - TABLE_TOLERANCE_MM - p[2]);

function depthInBox(b: KeepOut, p: P): number {
  const inside = p[0] >= b.xMin && p[0] <= b.xMax && p[1] >= b.yMin && p[1] <= b.yMax;
  return inside && p[2] < b.topZ ? b.topZ - p[2] : 0;
}

const fmt = (v: number) => String(Math.round(v * 10) / 10);

/** The tip's points along a `G0`/`G1`/`G2`/`G3` line from where it is, or null. */
function pathOf(line: string, state: DeviceState): P[] | null {
  const robot = state.robot;
  const at = robot?.position;
  if (!robot || !at || !robot.positionTrusted) return null;
  const words = line.replace(/;.*$/, "").trim().split(/\s+/);
  const code = (words[0] ?? "").toUpperCase().replace(/^G0(\d)$/, "G$1");
  if (!["G0", "G1", "G2", "G3"].includes(code)) return null;
  const value = (letter: string) => {
    const w = words.slice(1).find((x) => x[0]?.toUpperCase() === letter);
    const n = w ? Number(w.slice(1)) : NaN;
    return Number.isFinite(n) ? n : null;
  };
  if (!["X", "Y", "Z"].some((l) => value(l) != null)) return null;
  const from: P = [at.x, at.y, at.z];
  const to = from.map((v, i) => {
    const w = value("XYZ"[i]);
    return w == null ? v : robot.absolute ? w : v + w;
  }) as P;
  const path: P[] = [from];
  const i = value("I");
  const j = value("J");
  if ((code === "G2" || code === "G3") && i != null && j != null) {
    const centre = [from[0] + i, from[1] + j];
    const radius = Math.hypot(i, j);
    const a0 = Math.atan2(from[1] - centre[1], from[0] - centre[0]);
    const a1 = Math.atan2(to[1] - centre[1], to[0] - centre[0]);
    const tau = 2 * Math.PI;
    const ccw = code === "G3";
    const same = Math.hypot(from[0] - to[0], from[1] - to[1]) < 1e-6;
    const mod = (v: number) => ((v % tau) + tau) % tau;
    const turn = same ? tau : ccw ? mod(a1 - a0) : mod(a0 - a1);
    const n = Math.min(4000, Math.max(2, Math.ceil(radius * turn)));
    for (let k = 1; k <= n; k++) {
      const f = k / n;
      const a = a0 + (ccw ? turn : -turn) * f;
      path.push([centre[0] + radius * Math.cos(a), centre[1] + radius * Math.sin(a), from[2] + (to[2] - from[2]) * f]);
    }
    return path;
  }
  const n = Math.min(4000, Math.max(1, Math.ceil(Math.hypot(to[0] - from[0], to[1] - from[1], to[2] - from[2]))));
  for (let k = 1; k <= n; k++) path.push(from.map((v, a) => v + (to[a] - v) * (k / n)) as P);
  return path;
}

/** Where the tip ends a move line from `state`, or null for a line that is not one. */
export function tipAfter(line: string, state: DeviceState): { x: number; y: number; z: number } | null {
  const path = pathOf(line, state);
  const end = path?.[path.length - 1];
  return end ? { x: end[0], y: end[1], z: end[2] } : null;
}

/** `state` with the tip put at `tip`: where the moves already queued leave it. */
export function stateWithTip(state: DeviceState, tip: { x: number; y: number; z: number }): DeviceState {
  const robot = state.robot;
  if (!robot?.position) return state;
  return { ...state, robot: { ...robot, position: { ...robot.position, ...tip } } };
}

/** Why the line may not be sent, or null. `state` is at the tool's tip. */
export function keepOutProblem(line: string, state: DeviceState, options: DeviceOptions): string | null {
  const table = options.tableZ ?? null;
  const boxes = options.keepOut ?? [];
  if (table == null && boxes.length === 0) return null;
  const path = pathOf(line, state);
  if (!path) return null;
  const near = (p: P) => `X${fmt(p[0])} Y${fmt(p[1])} Z${fmt(p[2])}`;
  if (table != null) {
    const allowed = depthInTable(table, path[0]);
    // Where it would go deepest.
    const p = path
      .slice(1)
      .filter((q) => depthInTable(table, q) > allowed + 1e-6)
      .reduce<P | undefined>((low, q) => (!low || q[2] < low[2] ? q : low), undefined);
    if (p) {
      return `the tool would go ${fmt(table - p[2])} mm below the table (Z ${fmt(table)}) near ${near(p)}: the table is set in Obstacles and tool`;
    }
  }
  for (const b of boxes) {
    const allowed = depthInBox(b, path[0]);
    const p = path.slice(1).find((q) => depthInBox(b, q) > allowed + 1e-6);
    if (p) {
      return `the tool would go into the keep-out box "${b.name}" near ${near(p)}: go around it or change the box in Obstacles and tool`;
    }
  }
  return null;
}
