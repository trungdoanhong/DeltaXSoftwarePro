// The mock's side of an arm's tool, as the core does it: the simulated arm knows its flange,
// the app reads and moves the tool's tip (`toolLength` along the tool's axis, `toolOffset`
// across). A position is turned into the tip for the app; an absolute G0/G1 that names an
// axis is written at the flange with all six axes. Relative moves and arcs pass unchanged.
import type { DeviceOptions, DeviceState, Position } from "../../types";

type Tip = [number, number, number];

/** The tool's tip in the flange's frame, or null without one. */
export function toolTip(options: DeviceOptions | null | undefined): Tip | null {
  const tip: Tip = [options?.toolOffset?.[0] ?? 0, options?.toolOffset?.[1] ?? 0, options?.toolLength ?? 0];
  return tip.every((v) => Math.abs(v) < 1e-9) ? null : tip;
}

const round = (v: number) => Math.round(v * 1000) / 1000;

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
