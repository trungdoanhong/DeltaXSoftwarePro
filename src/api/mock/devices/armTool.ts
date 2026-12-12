// The mock's side of an arm's tool, as the core does it: the simulated arm knows its flange,
// the app reads and moves the tool's tip (`toolLength` along the tool's axis, `toolOffset`
// across). A position is turned into the tip for the app; an absolute G0/G1 that names an
// axis is written at the flange with all six axes. Relative moves and arcs pass unchanged.
import type { Axis, DeviceOptions, DeviceState, Position } from "../../types";

type Tip = [number, number, number];

/** The tool's tip in the flange's frame, or null without one. */
export function toolTip(options: DeviceOptions | null | undefined): Tip | null {
  const tip: Tip = [options?.toolOffset?.[0] ?? 0, options?.toolOffset?.[1] ?? 0, options?.toolLength ?? 0];
  return tip.every((v) => Math.abs(v) < 1e-9) ? null : tip;
}

const round = (v: number) => Math.round(v * 1000) / 1000 || 0;

/** The tool's vector in the base frame for the turn [w, u, v] (R = Rz(v)·Ry(u)·Rx(w)). */
function reach([w, u, v]: number[], t: Tip): Tip {
  const rad = Math.PI / 180;
  const [sw, cw] = [Math.sin(w * rad), Math.cos(w * rad)];
  const [su, cu] = [Math.sin(u * rad), Math.cos(u * rad)];
  const [sv, cv] = [Math.sin(v * rad), Math.cos(v * rad)];
  const r = [
    [cv * cu, cv * su * sw - sv * cw, cv * su * cw + sv * sw],
    [sv * cu, sv * su * sw + cv * cw, sv * su * cw - cv * sw],
    [-su, cu * sw, cu * cw],
  ];
  return r.map((row) => row[0] * t[0] + row[1] * t[1] + row[2] * t[2]) as Tip;
}

type M3 = number[][];

function matrix([w, u, v]: number[]): M3 {
  const rad = Math.PI / 180;
  const [sw, cw] = [Math.sin(w * rad), Math.cos(w * rad)];
  const [su, cu] = [Math.sin(u * rad), Math.cos(u * rad)];
  const [sv, cv] = [Math.sin(v * rad), Math.cos(v * rad)];
  return [
    [cv * cu, cv * su * sw - sv * cw, cv * su * cw + sv * sw],
    [sv * cu, sv * su * sw + cv * cw, sv * su * cw - cv * sw],
    [-su, cu * sw, cu * cw],
  ];
}

/**
 * The pose a step in the tool's own frame ends at, from `p` (the tip, turned [w, u, v]): along
 * the tool's X Y Z by `step` mm, or about them (W U V) by `step` degrees with the tip kept.
 */
export function toolStep(p: Position, axis: Axis, step: number): Position | null {
  if (p.w == null || p.u == null || p.v == null) return null;
  const r = matrix([p.w, p.u, p.v]);
  const index = axis === "x" || axis === "w" ? 0 : axis === "y" || axis === "u" ? 1 : 2;
  if (axis === "x" || axis === "y" || axis === "z") {
    return {
      ...p,
      x: round(p.x + r[0][index] * step),
      y: round(p.y + r[1][index] * step),
      z: round(p.z + r[2][index] * step),
    };
  }
  const about = [0, 0, 0];
  about[index] = step;
  const t = matrix(about);
  const n = r.map((row) => [0, 1, 2].map((j) => row[0] * t[0][j] + row[1] * t[1][j] + row[2] * t[2][j]));
  const deg = 180 / Math.PI;
  const u = Math.asin(Math.max(-1, Math.min(1, -n[2][0])));
  const w = Math.atan2(n[2][1], n[2][2]);
  const v = Math.atan2(n[1][0], n[0][0]);
  return { ...p, w: round(w * deg), u: round(u * deg), v: round(v * deg) };
}

/** Where the tip of `options`' tool is with the flange at `p` (`p` itself without a tool). */
export function tipAt(p: Position, options: DeviceOptions | null | undefined): Position {
  const tip = toolTip(options);
  return tip ? along(p, tip, 1) : p;
}

/** Where the flange is with the tip of `options`' tool at `p`. */
export function flangeAt(p: Position, options: DeviceOptions | null | undefined): Position {
  const tip = toolTip(options);
  return tip ? along(p, tip, -1) : p;
}

/** `p` moved along the tool by `sign` (+1: flange → tip, −1: tip → flange). */
function along(p: Position, tip: Tip, sign: 1 | -1): Position {
  if (p.w == null || p.u == null || p.v == null) return p;
  const d = reach([p.w, p.u, p.v], tip);
  return { ...p, x: round(p.x + sign * d[0]), y: round(p.y + sign * d[1]), z: round(p.z + sign * d[2]) };
}

/** The device's state with its position at the tool's tip. */
export function stateAtTip(state: DeviceState, options: DeviceOptions | null | undefined): DeviceState {
  const tip = toolTip(options);
  const p = state.robot?.position;
  if (!tip || !state.robot || !p) return state;
  return { ...state, robot: { ...state.robot, position: along(p, tip, 1) } };
}

/** A move line at the tip written at the flange; other lines unchanged. `state` is the flange's. */
export function lineAtFlange(line: string, state: DeviceState, options: DeviceOptions | null | undefined): string {
  const tip = toolTip(options);
  const robot = state.robot;
  if (!tip || !robot?.position || !robot.absolute) return line;
  const words = line.replace(/;.*$/, "").trim().split(/\s+/);
  if (!/^G0?[01]$/i.test(words[0] ?? "")) return line;
  const value = (letter: string) => {
    const word = words.slice(1).find((w) => w[0]?.toUpperCase() === letter);
    const n = word ? Number(word.slice(1)) : NaN;
    return Number.isFinite(n) ? n : null;
  };
  const axes = ["X", "Y", "Z", "W", "U", "V"] as const;
  if (!axes.some((a) => value(a) != null)) return line;
  const here = along(robot.position, tip, 1);
  const to: Position = {
    x: value("X") ?? here.x,
    y: value("Y") ?? here.y,
    z: value("Z") ?? here.z,
    w: value("W") ?? here.w,
    u: value("U") ?? here.u,
    v: value("V") ?? here.v,
  };
  if (to.w == null || to.u == null || to.v == null) return line;
  const f = along(to, tip, -1);
  const rest = words.slice(1).filter((w) => !axes.includes(w[0]?.toUpperCase() as (typeof axes)[number]));
  return [words[0], `X${f.x}`, `Y${f.y}`, `Z${f.z}`, `W${to.w}`, `U${to.u}`, `V${to.v}`, ...rest].join(" ");
}
