// The mock's side of an arm's tool, as the core does it: the simulated arm knows its flange,
// the app reads and moves the tool's tip (`toolLength` along the tool's axis, `toolOffset`
// across). A position is turned into the tip for the app; an absolute G0/G1 that names an
// axis is written at the flange with all six axes. Relative moves and arcs pass unchanged.
// The arithmetic is the app's own (`src/api/armPose.ts`).
import { flangeAt, frameAxes, fromFrame, inFrame, round3, tipAt, toolTipOf, turned, type ToolTip } from "../../armPose";
import type { DeviceOptions, DeviceState, NamedTool, Position } from "../../types";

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

/**
 * A raw line of a program or the console written in the work frame in use, in the robot's
 * coordinates (at the tip), as the core does: absolute G0/G1 with the words left out filled in
 * from where the tip is in the frame, relative ones along the frame's axes. Null: no frame in
 * use, or not a move. Throws for what the core refuses in a frame.
 */
export function lineOutOfFrame(line: string, state: DeviceState, options: DeviceOptions | null | undefined): string | null {
  const name = options?.frameName;
  if (!name) return null;
  const frame = options?.frames?.find((f) => f.name.trim().toLowerCase() === name.trim().toLowerCase());
  if (!frame) throw new Error(`there is no work frame "${name}"`);
  const words = line.replace(/;.*$/, "").trim().split(/\s+/);
  if (/\bSYNC\b/i.test(line)) throw new Error(`a conveyor is followed in the robot's own coordinates: useFrame() before SYNC (work frame "${frame.name}" is in use)`);
  const move = /^G0?[01]$/i.test(words[0] ?? "");
  const arc = /^G0?[23]$/i.test(words[0] ?? "");
  const value = (letter: string) => {
    const word = words.slice(1).find((w) => w[0]?.toUpperCase() === letter);
    const n = word ? Number(word.slice(1)) : NaN;
    return Number.isFinite(n) ? n : null;
  };
  const axes = ["X", "Y", "Z", "W", "U", "V"] as const;
  if ((!move && !arc) || !axes.some((a) => value(a) != null)) return null;
  if (arc) throw new Error(`the mock does not play arcs in work frame "${frame.name}"`);
  const robot = state.robot;
  const rest = words.slice(1).filter((w) => !axes.includes(w[0]?.toUpperCase() as (typeof axes)[number]));
  const turns = value("W") != null || value("U") != null || value("V") != null;
  if (robot && !robot.absolute) {
    if (turns) throw new Error(`in work frame "${frame.name}", turn the tool in absolute moves (G90)`);
    const axesOf = frameAxes(frame);
    if (!axesOf) throw new Error(`work frame "${frame.name}" cannot be used: teach it again`);
    const d = turned(axesOf, [value("X") ?? 0, value("Y") ?? 0, value("Z") ?? 0]);
    return [words[0], `X${round3(d[0])}`, `Y${round3(d[1])}`, `Z${round3(d[2])}`, ...rest].join(" ");
  }
  const here = robot?.position ? inFrame(tipAt(robot.position, toolTip(options)), frame) : null;
  const want: Position = {
    x: value("X") ?? here?.x ?? NaN,
    y: value("Y") ?? here?.y ?? NaN,
    z: value("Z") ?? here?.z ?? NaN,
    w: value("W") ?? here?.w ?? null,
    u: value("U") ?? here?.u ?? null,
    v: value("V") ?? here?.v ?? null,
  };
  if (![want.x, want.y, want.z].every(Number.isFinite) || (turns && (want.w == null || want.u == null || want.v == null))) {
    throw new Error(`in work frame "${frame.name}", the app needs to know where the tool is: home the robot first, or give X Y Z W U V`);
  }
  const to = fromFrame(want, frame);
  if (!to) throw new Error(`work frame "${frame.name}" cannot be used: teach it again`);
  const turn = to.w != null && to.u != null && to.v != null ? [`W${to.w}`, `U${to.u}`, `V${to.v}`] : [];
  return [words[0], `X${to.x}`, `Y${to.y}`, `Z${to.z}`, ...turn, ...rest].join(" ");
}

/** A robot's options with the named tool in use as its tip, as the core keeps them. */
export function withToolInUse(options: DeviceOptions): DeviceOptions {
  const find = (name: string | null | undefined, list: { name: string }[] | undefined) =>
    name ? list?.find((x) => x.name.trim().toLowerCase() === name.trim().toLowerCase()) : undefined;
  if (options.frameName && !find(options.frameName, options.frames)) throw new Error(`There is no work frame "${options.frameName}".`);
  if (!options.toolName) return options;
  const tool = find(options.toolName, options.tools) as NamedTool | undefined;
  if (!tool) throw new Error(`There is no tool "${options.toolName}".`);
  const offset = tool.offset && tool.offset.some((v) => Math.abs(v) > 1e-9) ? tool.offset : null;
  return { ...options, toolName: tool.name, toolLength: Math.abs(tool.length) > 1e-9 ? tool.length : null, toolOffset: offset };
}
