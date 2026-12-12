// The mock's side of an arm's tool, as the core does it: the simulated arm knows its flange,
// the app reads and moves the tool's tip (`toolLength` along the tool's axis, `toolOffset`
// across). A position is turned into the tip for the app; an absolute G0/G1 that names an
// axis is written at the flange with all six axes. Relative moves and arcs pass unchanged.
// The arithmetic is the app's own (`src/api/armPose.ts`).
import { flangeAt, tipAt, toolTipOf, type ToolTip } from "../../armPose";
import type { DeviceOptions, DeviceState, Position } from "../../types";

/** The tool's tip in the flange's frame, or null without one. */
export function toolTip(options: DeviceOptions | null | undefined): ToolTip | null {
  return toolTipOf(options?.toolLength, options?.toolOffset);
}

/** The device's state with its position at the tool's tip. */
export function stateAtTip(state: DeviceState, options: DeviceOptions | null | undefined): DeviceState {
  const tip = toolTip(options);
  const p = state.robot?.position;
  if (!tip || !state.robot || !p) return state;
  return { ...state, robot: { ...state.robot, position: tipAt(p, tip) } };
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
  const here = tipAt(robot.position, tip);
  const to: Position = {
    x: value("X") ?? here.x,
    y: value("Y") ?? here.y,
    z: value("Z") ?? here.z,
    w: value("W") ?? here.w,
    u: value("U") ?? here.u,
    v: value("V") ?? here.v,
  };
  if (to.w == null || to.u == null || to.v == null) return line;
  const f = flangeAt(to, tip);
  const rest = words.slice(1).filter((w) => !axes.includes(w[0]?.toUpperCase() as (typeof axes)[number]));
  return [words[0], `X${f.x}`, `Y${f.y}`, `Z${f.z}`, `W${to.w}`, `U${to.u}`, `V${to.v}`, ...rest].join(" ");
}
