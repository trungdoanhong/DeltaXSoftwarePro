// Small in-memory device simulators for the browser mock: a delta robot (X3 and X2
// dialects), the X Conveyor / X Encoder board, the Slider X and a generic line device.
// Pure logic: no timers, no globals. The mock backend (../devices.ts) owns queues, delays
// and events; these classes only say what a device answers and how long it takes.
//
// Behaviour follows docs/reference/devices/. Where the documents are silent the cautious
// reading from docs/reference/devices/README.md is used.
import type {
  Axis,
  ConveyorMode,
  DeviceAction,
  DeviceIdentity,
  DeviceKind,
  DeviceOptions,
  DeviceState,
  EndEffectorKind,
  ErrorCode,
  IoPoint,
  MotionParams,
  Position,
  ProfileInfo,
  Workspace,
} from "../../types";
import { isElbotDiagnostic } from "../../elbotDiagnostics";
import { effectiveWorkspace } from "../../geometry";
import { mayGo } from "./reach";
import { elbotPose } from "./elbotArm";
import { IoSim } from "./ioSim";
import { END_EFFECTOR_CODES, SLIDER_TRAVEL_MM, endEffectorFromCode } from "./profiles";

export interface SimError {
  code: ErrorCode;
  message: string;
}

export interface SimResult {
  /** Lines the device sends back, in order. */
  replies: string[];
  /** The device answered with an error line (`Error:…` / `Unknown:…`). */
  rejected: boolean;
}

/** One line being executed by the device. */
export interface SimStep {
  /** Time until the device answers (ms). */
  delayMs: number;
  /** The line moves something. */
  motion: boolean;
  /** The device never answers this line; the app has to time out. */
  silent?: boolean;
  /** Apply the effects and return what the device says. */
  finish(): SimResult;
  /** Interrupted after `fraction` (0..1) of `delayMs`. */
  abort?(fraction: number): void;
}

export interface ActionContext {
  /** Feed for a jog that does not name one (settings.jog.feed). */
  jogFeed: number;
  /** Home sets the cautious motion parameters (settings.safety.cautiousMotion). */
  cautious: boolean;
}

export interface Sim {
  readonly kind: DeviceKind;
  /** Lines the app sends right after the link opens (origin "system"): queries only. */
  handshake(): string[];
  identity(): DeviceIdentity;
  /**
   * App-side safety check of a raw line before it is sent. `resumed`: an earlier line of the
   * same action resumes a stopped robot, so the stop latch does not refuse this one.
   */
  precheck(line: string, requireHome: boolean, resumed?: boolean): SimError | null;
  /** The device starts executing a line. */
  exec(line: string): SimStep;
  /** Wire lines of a typed action for this model. Throws a SimError when not possible. */
  lines(action: DeviceAction, ctx: ActionContext): string[];
  /** The firmware stop of this device, when it has one. */
  stop(): { line: string; replies: string[] } | null;
  /** The app's view of the device (what DeviceInfo.state shows). */
  state(): DeviceState;
  /** Period of unsolicited reports in ms, 0 when off. */
  reportEveryMs(): number;
  /** One unsolicited report line (called every `reportEveryMs`). */
  report(): string | null;
  /** The app stops trusting what it knows (stop, timeout, lost link). */
  untrust(): void;
}

export interface Word {
  letter: string;
  /** NaN when the letter stands alone (`M315 P`). */
  value: number;
}

export interface ParsedLine {
  /** `G1`, `M3`, … normalised without leading zeros; empty for text commands. */
  code: string;
  words: Word[];
  /** The trimmed line, comments removed. */
  text: string;
}

export function parseLine(line: string): ParsedLine {
  const text = line.split(";")[0].trim();
  const match = /^([GMgm])0*(\d+)(?:\s+(.*))?$/.exec(text);
  if (!match) return { code: "", words: [], text };
  const words: Word[] = [];
  for (const token of (match[3] ?? "").split(/\s+/).filter(Boolean)) {
    // `OUT D2 S200 E100` at the end of an arm's move: an output on along it (the mock
    // moves without switching it).
    if (token.toUpperCase() === "OUT") break;
    const value = token.length > 1 ? Number(token.slice(1)) : Number.NaN;
    words.push({ letter: token[0].toUpperCase(), value });
  }
  return { code: `${match[1].toUpperCase()}${match[2]}`, words, text };
}

function word(parsed: ParsedLine, letter: string): number | undefined {
  const found = parsed.words.find((w) => w.letter === letter);
  return found && Number.isFinite(found.value) ? found.value : undefined;
}

function has(parsed: ParsedLine, letter: string): boolean {
  return parsed.words.some((w) => w.letter === letter);
}

/** Shortest text for a coordinate: at most 3 decimals, no trailing zeros. */
export function fmt(value: number): string {
  const rounded = Math.round(value * 1000) / 1000;
  return String(Object.is(rounded, -0) ? 0 : rounded);
}

const ok = (delayMs = 25): SimStep => ({
  delayMs,
  motion: false,
  finish: () => ({ replies: ["Ok"], rejected: false }),
});

const say = (replies: string[], delayMs = 25, onFinish?: () => void): SimStep => ({
  delayMs,
  motion: false,
  finish: () => {
    onFinish?.();
    return { replies, rejected: false };
  },
});

const reject = (text: string): SimStep => ({
  delayMs: 25,
  motion: false,
  finish: () => ({ replies: [text], rejected: true }),
});

const clamp = (value: number, min: number, max: number) => Math.min(max, Math.max(min, value));
const lerp = (a: number, b: number, f: number) => a + (b - a) * f;

function emptyState(): DeviceState {
  return { robot: null, conveyor: null, encoder: null, slider: null };
}

// ───────────────────────────── robot ─────────────────────────────

const MOVE_AXES: Axis[] = ["x", "y", "z", "w", "u", "v"];
type MotionKey = "feed" | "accel" | "jerk" | "startSpeed" | "endSpeed";
const NOT_HOMED_REPLY = "Error:XYZ position is unknown; home with G28";

/** Time of a straight move with a trapezoid speed profile (ms). */
export function moveDurationMs(distance: number, feed: number, accel: number): number {
  if (distance <= 0) return 30;
  const f = Math.max(feed, 1);
  const a = Math.max(accel, 1);
  const ramp = (f * f) / a; // distance used by speeding up and slowing down
  const seconds = distance >= ramp ? distance / f + f / a : 2 * Math.sqrt(distance / a);
  return clamp(Math.round(seconds * 1000), 30, 15000);
}

const round3 = (v: number) => Math.round(v * 1000) / 1000;
/** An angle in degrees within (−180, 180]. */
const halfTurn = (a: number) => {
  const w = round3((((a + 180) % 360) + 360) % 360 - 180);
  return w <= -180 ? 180 : w;
};

/** Where the simulators of `deltax-sim` stand after Home (reach.json has their answer). */
const HOME_Z: Record<string, number> = {
  "delta-x-3": -303.66, "delta-x-2": -238, "delta-x-s-d400": -558, "delta-x-s-d600": -608, "delta-x-s-d800": -718,
};

export class RobotSim implements Sim {
  readonly kind = "robot" as const;
  private readonly x2: boolean;
  private readonly home: Position;

  // what the device really does
  private homed = false;
  /** The firmware's software stop is latched: G and M codes wait until `Emergency:Resume`. */
  private stopped = false;
  private pos: Position;
  private absolute = true;
  /** Belt velocity while following a conveyor (`SYNC`); the demo moves as if it stood still. */
  private tracking: [number, number, number] | null = null;
  private motion: Record<MotionKey, number>;
  private tool: { kind: EndEffectorKind; on: boolean; value: number | null };
  private digitalOut: (number | null)[];
  private pwmOut: (number | null)[];
  private pwmWords: (number | undefined)[] = [];
  private flangeInputs: (number | null)[];
  private flangeOutputs: (number | null)[];

  // what the app knows
  private known: Position | null = null;
  /** An arm's joint angles after a move by joint angles or a joint jog; null after any other move. */
  private armJoints: number[] | null = null;
  private homeSpeed = { F: 8, A: 100, J: 5000, S: 0, E: 0 };
  private origins = Array<number>(6).fill(0);
  private trusted = false;
  private homing = false;
  private moving = false;
  private knownMotors: boolean | null = null;
  private knownMotion: MotionParams = {};
  private inputs: (number | null)[];
  private analogInputs: (number | null)[];

  constructor(
    private readonly profile: ProfileInfo,
    private readonly now: () => number = Date.now,
    extraAxes?: number | null,
    /** The device's own, tighter reach. */
    public workspace: Workspace | null = null,
  ) {
    this.x2 = profile.family === "delta-x2";
    const ws = profile.workspace;
    const mid = (range: { min: number; max: number } | null | undefined) =>
      range ? (range.min + range.max) / 2 : null;
    this.home = {
      x: 0,
      y: 0,
      z: HOME_Z[profile.id] ?? ws?.zMax ?? 0,
      w: profile.axes.includes("w") ? (this.x2 ? 0 : mid(ws?.w)) : null,
      u: profile.axes.includes("u") ? mid(ws?.u) : null,
      v: profile.axes.includes("v") ? mid(ws?.v) : null,
    };
    // RobotXs homes with its fitted auxiliary axes at zero.
    if (profile.family === "delta-xs" && extraAxes != null) {
      this.home.w = extraAxes >= 1 ? 0 : null;
      this.home.u = extraAxes >= 2 ? 0 : null;
      this.home.v = extraAxes >= 3 ? 0 : null;
    }
    // The Elbot's home: every joint at 0° (docs/reference/devices/robot-elbot.md).
    if (profile.family === "elbot") {
      this.knownMotors = true;
      this.home = { x: 0, y: 855, z: 875, w: -90, u: 0, v: 0 };
    }
    this.pos = { ...this.home };
    const d = profile.motion?.default ?? {};
    this.motion = {
      feed: d.feed ?? 200,
      accel: d.accel ?? 1200,
      jerk: d.jerk ?? 0,
      startSpeed: d.startSpeed ?? 0,
      endSpeed: d.endSpeed ?? 0,
    };
    this.tool = { kind: profile.endEffectors[0] ?? "none", on: false, value: null };
    this.digitalOut = new Array(profile.digitalOutputs).fill(null);
    this.pwmOut = new Array(profile.pwmOutputs).fill(null);
    this.flangeInputs = new Array(profile.family === "elbot" ? 2 : 0).fill(null);
    this.flangeOutputs = new Array(this.flangeInputs.length).fill(null);
    this.inputs = new Array(profile.digitalInputs).fill(null);
    this.analogInputs = new Array(profile.analogInputs).fill(null);
  }

  handshake(): string[] {
    // Connecting only asks questions: a stopped robot would queue anything else.
    if (this.profile.family === "elbot") return ["IsElbot", "Infor"];
    return ["IsDelta", "Infor", "DeltaState"];
  }

  /** What Home sends after `G28`: absolute mode and, when asked for, the cautious motion setup. */
  private setupLines(cautious: boolean): string[] {
    const lines = ["G90"];
    const c = this.profile.motion?.cautious;
    if (cautious && c) {
      if (this.x2) {
        if (c.feed != null) lines.push(`G01 F${fmt(c.feed)}`);
        if (c.accel != null) lines.push(`M204 A${fmt(c.accel)}`);
        if (c.startSpeed != null) lines.push(`M205 S${fmt(c.startSpeed)}`);
      } else {
        lines.push(
          `M210 F${fmt(c.feed ?? 100)} A${fmt(c.accel ?? 1000)} J${fmt(c.jerk ?? 10000)}` +
            ` S${fmt(c.startSpeed ?? 0)} E${fmt(c.endSpeed ?? 0)}`,
        );
      }
    }
    return lines;
  }

  identity(): DeviceIdentity {
    if (this.profile.family === "elbot") {
      return { handshake: "YesElbot", model: "ELBOT-V1", firmware: "1.00", extra: { mainBoard: "V2.0" } };
    }
    return {
      handshake: "YesDelta",
      model: this.x2 ? "DELTA_X_2" : "DELTA_X_3",
      firmware: this.x2 ? "0.9.5" : "1.08",
      extra: { mainBoard: this.x2 ? "V2.0" : "V1.02", IMEI: this.imei() },
    };
  }

  private imei(): string {
    return this.x2 ? "0004-0000-0000-0012" : "IMEI:0002-0000-0001";
  }

  /** Whether the app sends the robot to `target`, a move of the axes `moved`. */
  reachable(target: Position, moved: readonly Axis[]): boolean {
    const workspace = effectiveWorkspace(this.profile.workspace, this.workspace);
    return mayGo(this.profile, workspace, this.homed && this.trusted ? this.pos : null, target, moved);
  }

  /** Target of a G0/G1 line, or null when the line only sets parameters. */
  private target(parsed: ParsedLine): { target: Position; xyz: boolean; moved: Axis[] } | null {
    const moved: Axis[] = [];
    let xyz = false;
    const target: Position = { ...this.pos };
    for (const axis of MOVE_AXES) {
      if (!this.profile.axes.includes(axis)) continue;
      const value = word(parsed, axis.toUpperCase());
      if (value === undefined) continue;
      moved.push(axis);
      if (axis === "x" || axis === "y" || axis === "z") xyz = true;
      const current = this.pos[axis] ?? 0;
      target[axis] = this.absolute ? value : current + value;
    }
    return moved.length ? { target, xyz, moved } : null;
  }

  precheck(line: string, requireHome: boolean, resumed = false): SimError | null {
    const parsed = parseLine(line);
    if (this.profile.family === "elbot" && isElbotDiagnostic(parsed.text)) return null;
    // A stopped robot answers questions and `Emergency:…` only; everything else would wait in
    // its queue and run when it is resumed.
    if (this.stopped && !resumed && parsed.code !== "") {
      const hint = this.profile.family === "elbot" ? "check the stop signals in Console diagnostics" : "home it to continue";
      return { code: "stopped", message: `"${parsed.text}" was not sent: the robot is stopped, ${hint}` };
    }
    if (parsed.code !== "G0" && parsed.code !== "G1") return null;
    const move = this.target(parsed);
    if (!move) return null;
    if (move.xyz && requireHome && !this.homed) {
      return { code: "notHomed", message: `"${parsed.text}" was not sent: the robot is not homed` };
    }
    if (!this.reachable(move.target, move.moved)) {
      const t = move.target;
      return {
        code: "outOfWorkspace",
        message: `"${parsed.text}" was not sent: X${fmt(t.x)} Y${fmt(t.y)} Z${fmt(t.z)} is outside the workspace`,
      };
    }
    return null;
  }

  private positionReply(): string {
    const p = this.pos;
    if (this.profile.family === "delta-xs" || this.profile.family === "elbot") {
      return [p.x, p.y, p.z, p.w, p.u, p.v].filter(v => v != null).map(v => v.toFixed(2)).join(",");
    }
    if (!this.x2) return `${p.x.toFixed(2)},${p.y.toFixed(2)},${p.z.toFixed(2)}`;
    return `X${fmt(p.x)} Y${fmt(p.y)} Z${fmt(p.z)}` + (p.w != null ? ` W${fmt(p.w)}` : "");
  }

  private queryPosition(): SimStep {
    if (!this.homed && this.profile.family === "elbot") return say([this.positionReply()]);
    if (!this.homed) return reject(NOT_HOMED_REPLY);
    return {
      delayMs: 25,
      motion: false,
      finish: () => {
        this.known = { ...this.pos };
        this.trusted = true;
        return { replies: [this.positionReply()], rejected: false };
      },
    };
  }

  private applyMotionWords(parsed: ParsedLine) {
    const set = (key: MotionKey, letter: string) => {
      const value = word(parsed, letter);
      if (value === undefined) return;
      this.motion[key] = value;
      this.knownMotion = { ...this.knownMotion, [key]: value };
    };
    set("feed", "F");
    if (!this.x2) {
      set("accel", "A");
      set("jerk", "J");
      set("startSpeed", "S");
      set("endSpeed", "E");
    }
  }

  private move(parsed: ParsedLine): SimStep {
    const move = this.target(parsed);
    if (!move) {
      this.applyMotionWords(parsed);
      return ok();
    }
    if (move.xyz && !this.homed) return reject(NOT_HOMED_REPLY);
    if (!this.reachable(move.target, move.moved)) return reject("Error:Position is out of range");
    this.applyMotionWords(parsed);
    const from = { ...this.pos };
    const to = move.target;
    const distance = Math.hypot(to.x - from.x, to.y - from.y, to.z - from.z);
    const delayMs = move.xyz ? moveDurationMs(distance, this.motion.feed, this.motion.accel) : 150;
    this.moving = true;
    return {
      delayMs,
      motion: true,
      finish: () => {
        this.moving = false;
        this.pos = to;
        this.known = { ...to };
        this.trusted = true;
        this.armJoints = null;
        return { replies: ["Ok"], rejected: false };
      },
      abort: (fraction) => {
        this.moving = false;
        const f = clamp(fraction, 0, 1);
        const mix = (a: number | null, b: number | null) => (a != null && b != null ? lerp(a, b, f) : b);
        const at: Position = {
          x: lerp(from.x, to.x, f),
          y: lerp(from.y, to.y, f),
          z: lerp(from.z, to.z, f),
          w: mix(from.w, to.w),
          u: mix(from.u, to.u),
          v: mix(from.v, to.v),
        };
        this.pos = at;
        this.known = { ...at };
        this.trusted = false;
        this.armJoints = null;
      },
    };
  }

  isArm(): boolean {
    return (this.profile.joints?.length ?? 0) === 6;
  }

  /** An arm's joint angles: preserve known reference poses after a round trip without guessing inverse kinematics. */
  private joints(): number[] | null {
    if (!this.isArm() || !this.homed) return null;
    if (this.armJoints) return this.armJoints;
    if (!this.known) return null;
    if (this.atHome(this.known)) return [0, 0, 0, 0, 0, 0];
    const ready = this.profile.readyPose;
    if (ready?.length === 6 && this.profile.family === "elbot") {
      const p = elbotPose(ready);
      const at = this.known;
      if (Math.hypot(at.x - p.x, at.y - p.y, at.z - p.z, halfTurn((at.w ?? 0) - p.w),
        halfTurn((at.u ?? 0) - p.u), halfTurn((at.v ?? 0) - p.v)) < .01) return [...ready];
    }
    return null;
  }

  /** G07: every joint named goes to its angle, the others stay. */
  private jointMove(parsed: ParsedLine): SimStep {
    if (!this.isArm()) return reject("Unknown:Gcode!");
    const from = this.joints();
    // Cartesian moves lose the mock's joint solution. A fully specified G07
    // supplies a new one, but cannot establish a missing reference.
    if (!from && (!this.homed || !this.trusted)) return reject(NOT_HOMED_REPLY);
    const to: number[] = from ? [...from] : Array(6).fill(NaN);
    ["X", "Y", "Z", "W", "U", "R"].forEach((letter, k) => {
      const value = word(parsed, letter);
      if (value !== undefined) to[k] = this.absolute ? value : to[k] + value;
    });
    if (!to.every(Number.isFinite)) return reject(NOT_HOMED_REPLY);
    if (!this.jointsWithin(to)) return reject("Unknown:DesiredPoint is outside the moving area!");
    const turn = from ? Math.max(...to.map((a, k) => Math.abs(a - from[k]))) : 90;
    this.moving = true;
    return {
      delayMs: Math.max(50, Math.min(4000, (turn / (word(parsed, "F") ?? 30)) * 1000)),
      motion: true,
      finish: () => {
        this.moving = false;
        this.setJoints(to);
        return { replies: ["Ok"], rejected: false };
      },
      abort: () => {
        this.moving = false;
        this.trusted = false;
      },
    };
  }

  private jointsWithin(q: readonly number[]): boolean {
    const limits = this.profile.joints ?? [];
    return q.every((a, k) => limits[k] == null || (a >= limits[k].min - 1e-9 && a <= limits[k].max + 1e-9));
  }

  private setJoints(q: number[]) {
    const pose = elbotPose(q);
    this.armJoints = q.map((a) => Math.round(a * 1000) / 1000);
    this.pos = { ...this.pos, ...pose };
    this.known = { ...this.pos };
    this.trusted = true;
  }

  /** Hold-to-jog of one joint: a small turn, or null at its limit. */
  jointNudge(joint: number, delta: number): string | null {
    const from = this.joints();
    if (!from || joint < 1 || joint > 6) return null;
    const to = [...from];
    to[joint - 1] += delta;
    if (!this.jointsWithin(to)) return null;
    this.setJoints(to);
    return `G07 ${["X", "Y", "Z", "W", "U", "R"][joint - 1]}${fmt(round3(to[joint - 1]))}`;
  }

  private homeStep(): SimStep {
    this.tracking = null;
    this.homing = true;
    this.moving = true;
    return {
      delayMs: 1600,
      motion: true,
      finish: () => {
        this.homing = false;
        this.moving = false;
        this.homed = true;
        this.knownMotors = true;
        this.pos = { ...this.home };
        this.known = { ...this.home };
        this.trusted = true;
        this.armJoints = null;
        return { replies: ["Ok"], rejected: false };
      },
      abort: () => {
        this.homing = false;
        this.moving = false;
        this.homed = false;
        this.trusted = false;
      },
    };
  }

  private loseReference() {
    this.tracking = null;
    this.homed = false;
    this.trusted = false;
  }

  private setTool(on: boolean, value: number | null) {
    this.tool = { ...this.tool, on, value };
  }

  private driveWords() {
    return Array<number>(6).fill(this.knownMotors === false ? 0x1640 : 0x1637);
  }

  private elbotOutput(parsed: ParsedLine): SimStep {
    const scope = word(parsed, "T") ?? 0;
    const pins = scope === 1 ? this.flangeOutputs : this.digitalOut;
    const wide = parsed.code === "M4";
    const level = parsed.code === "M5" ? 0 : word(parsed, "W") ?? (wide ? NaN : 1);
    const max = scope === 1 ? 1 : wide ? 65535 : 255;
    const reset = word(parsed, "U");
    if (parsed.code === "M5" && reset != null && [0, 1].includes(scope) &&
        Number.isInteger(reset) && reset >= 0 && reset < pins.length) {
      pins[reset] = 0;
      if (scope === 0 && reset === 0) this.setTool(false, null);
      if (scope === 0 && reset < this.pwmOut.length) {
        this.pwmOut[reset] = 0;
        this.pwmWords[reset] = undefined;
      }
      return ok();
    }
    const selected = parsed.words.filter((w) => w.letter === "D" || w.letter === "P");
    if (![0, 1].includes(scope) || !Number.isInteger(level) || level < 0 || level > max ||
        !selected.length || selected.some(({ letter, value }) =>
          !Number.isInteger(value) || value < 0 ||
          (letter === "D" ? value >= pins.length : scope === 1 || value >= this.pwmOut.length))) {
      return reject("Unknown:Invalid output");
    }
    for (const { letter, value: index } of selected) {
      if (letter === "D") {
        pins[index] = level ? 1 : 0;
        if (scope === 0 && index === 0) this.setTool(level !== 0, null);
      } else {
        this.pwmOut[index] = wide ? round3(level / 257) : level;
        this.pwmWords[index] = wide ? level : undefined;
      }
    }
    return ok();
  }

  private outputOn(parsed: ParsedLine): SimStep {
    const d = word(parsed, "D");
    const p = word(parsed, "P");
    if (d !== undefined && p !== undefined) return reject("Error:Do not mix D and P");
    if (d !== undefined) {
      if (d === this.digitalOut.length) this.setTool(true, this.tool.value);
      else if (d >= 0 && d < this.digitalOut.length) this.digitalOut[d] = 1;
      else return reject("Error:No such output");
      if (this.profile.family === "delta-xs" && d === 0) this.setTool(true, null);
      return ok();
    }
    if (p !== undefined) {
      const w = word(parsed, "W");
      if (p < 0 || p >= this.pwmOut.length || w === undefined) return reject("Error:Bad PWM output");
      this.pwmOut[p] = clamp(Math.round(w), 0, parsed.code === "M4" ? 65535 : 255);
      return ok();
    }
    const s = word(parsed, "S");
    const max = toolValueMax(this.tool.kind);
    this.setTool(true, max === null ? null : clamp(s ?? max, 0, max));
    return ok();
  }

  private outputOff(parsed: ParsedLine): SimStep {
    const d = word(parsed, "D");
    const p = word(parsed, "P");
    if (d !== undefined && d < this.digitalOut.length) {
      if (d < 0) return reject("Error:No such output");
      this.digitalOut[d] = 0;
      if (this.profile.family === "delta-xs" && d === 0) this.setTool(false, null);
    } else if (p !== undefined) {
      if (p < 0 || p >= this.pwmOut.length) return reject("Error:Bad PWM output");
      this.pwmOut[p] = 0;
    } else {
      this.setTool(false, toolValueMax(this.tool.kind) === null ? null : 0);
    }
    return ok();
  }

  /** Inputs change slowly with time so the panel has something to show. */
  private digitalIn(index: number): number {
    return (Math.floor(this.now() / (3000 + index * 1700)) + index) % 2;
  }

  private analogIn(index: number): number {
    return Math.round(512 + 400 * Math.sin(this.now() / 5000 + index * 2));
  }

  private readInputs(parsed: ParsedLine): SimStep {
    const replies: string[] = [];
    if (this.flangeInputs.length && word(parsed, "T") === 1) {
      this.flangeInputs.forEach((_, i) => {
        if (!parsed.words.some((w) => w.letter === "I" && w.value === i)) return;
        const value = this.digitalIn(i + this.inputs.length);
        this.flangeInputs[i] = value;
        replies.push(`TI${i} V${value}`);
      });
      return replies.length ? say(replies) : reject("Unknown:No such flange input");
    }
    for (const w of parsed.words) {
      if (w.letter === "I" && w.value >= 0 && w.value < this.inputs.length) {
        const value = this.digitalIn(w.value);
        this.inputs[w.value] = value;
        replies.push(`I${w.value} V${value}`);
      } else if (w.letter === "A" && w.value >= 0 && w.value < this.analogInputs.length) {
        const value = this.analogIn(w.value);
        this.analogInputs[w.value] = value;
        replies.push(`A${w.value} V${value}`);
      }
    }
    return replies.length ? say(replies) : reject("Error:No such input");
  }

  private motionReport(): string {
    const m = this.motion;
    return `F:${fmt(m.feed)} A:${fmt(m.accel)} J:${fmt(m.jerk)} S:${fmt(m.startSpeed)} E:${fmt(m.endSpeed)}`;
  }

  /** After a jog or a Go to at its own speed, the working speed the app knows goes back. */
  private restoreLines(used: number | null | undefined): string[] {
    const known = this.knownMotion.feed;
    if (used == null || known == null || Math.abs(used - known) <= 0.0005) return [];
    return [this.x2 ? `G01 F${fmt(known)}` : `M210 F${fmt(known)}`];
  }

  private sync(arg: string): SimStep {
    if (/^off$/i.test(arg)) {
      if (!this.tracking) return reject("Error: not following a conveyor");
      this.tracking = null;
      return ok();
    }
    if (!this.homed) return reject(NOT_HOMED_REPLY);
    // `… AT t`: when the object lay there. The demo moves as if it stood still anyway.
    arg = arg.replace(/\s+AT\s+-?[\d.]+\s*$/i, "");
    const parts = /^\((.*)\)$/.exec(arg)?.[1].split(/[\s,]+/).filter(Boolean).map(Number) ?? [];
    if (parts.length === 3 && parts.every(Number.isFinite)) {
      this.tracking = [parts[0], parts[1], parts[2]];
    } else if (parts.length === 2 && parts.every(Number.isFinite)) {
      const angle = (parts[1] * Math.PI) / 180;
      this.tracking = [parts[0] * Math.cos(angle), parts[0] * Math.sin(angle), 0];
    } else {
      return reject("Error: SYNC takes (vx, vy, vz) or OFF");
    }
    return ok();
  }

  private setMotionWord(key: MotionKey, value: number | undefined): SimStep {
    if (value === undefined) return reject("Error:Missing value");
    this.motion[key] = value;
    this.knownMotion = { ...this.knownMotion, [key]: value };
    return ok();
  }

  exec(line: string): SimStep {
    const parsed = parseLine(line);
    const sync = /^SYNC(?:\s+|(?=\())(.*)$/i.exec(parsed.text);
    if (sync) return this.sync(sync[1].trim());
    if (this.profile.family === "elbot" && isElbotDiagnostic(parsed.text)) {
      const counts = (prefix: string, q = Array<number>(6).fill(0)) =>
        this.origins.map((v, i) => prefix + (i + 1) + ":" + (v + Math.round(q[i] * 1000))).join(",");
      switch (parsed.text) {
        case "M211": return say([counts("T")]);
        case "M212":
        case "M213": {
          const q = this.armJoints ?? this.joints() ?? (this.atHome(this.pos) ? Array<number>(6).fill(0) : null);
          return q ? say([counts("T", q)]) : reject(NOT_HOMED_REPLY);
        }
        case "M214": return say([counts("C")]);
        case "M216": {
          const { F, A, J, S, E } = this.homeSpeed;
          return say([`HomeMotion:F${F} A${A} J${J} S${S} E${E}`]);
        }
        case "M431": return say(["Map:OFF"]);
        case "M433": return say(["KinematicFrames:BEGIN", "KinematicContract:1", "JointLimits:-170,-85,-80,-160,-125,-360,170,135,90,160,125,360", "KinematicFrames:END"]);
        case "M437": return say(["JointDynamics:E0 V180,180,180,180,180,180 A100,100,100,100,100,100"]);
        case "M462": return say(["DriveMode=CSP cycle_ms=2.0", "PlannerTiming:simulated"]);
      }
    }
    switch (parsed.text) {
      case "IsDelta":
        return this.profile.family === "elbot" ? reject("Unknown:Model") : say(["YesDelta"]);
      case "IsElbot":
        return this.profile.family === "elbot" ? say(["YesElbot"]) : reject("Unknown:Model");
      case "Infor": {
        const identity = this.identity();
        return say([
          "@Delta X Robotics",
          `Main_board_version: ${identity.extra.mainBoard}`,
          `Firmware_version: ${identity.firmware}`,
          `Model: ${identity.model}`,
        ]);
      }
      case "IMEI":
        return say([this.imei()]);
      case "Position":
      case "PositionOffset":
        return this.queryPosition();
      case "Angle": {
        if (this.isArm()) {
          // Reading the joint sensors does not establish a trusted Cartesian reference.
          const q = this.armJoints ?? this.joints() ?? (this.atHome(this.pos) ? [0, 0, 0, 0, 0, 0] : null);
          this.armJoints = q;
          return q ? say([q.map((a) => `${a < 0 ? "-" : "+"}${Math.abs(a).toFixed(3)}`).join(",")]) : reject(NOT_HOMED_REPLY);
        }
        return this.homed ? say([this.x2 ? "X2.46 Y2.46 Z2.46" : "2.46,2.46,2.46"]) : reject(NOT_HOMED_REPLY);
      }
      case "HTs":
        return say([this.homed && this.pos.z === this.home.z ? "111" : "000"]);
      case "DeltaState":
        return say([this.stopped ? "Stop" : "Free"]);
      case "Disconnect":
        return ok();
      case "Emergency:Stop":
        this.stopped = true;
        this.tracking = null;
        return say(["Delta:Stop"]);
      case "Emergency:Pause":
        this.stopped = true;
        this.tracking = null;
        return say(["Delta:Pause"]);
      case "Emergency:Resume":
        this.stopped = false;
        return ok();
    }
    switch (parsed.code) {
      case "G0":
      case "G1":
        return this.move(parsed);
      case "G4": {
        const ms = word(parsed, "P");
        return ms === undefined ? ok() : ok(clamp(ms, 0, 60000));
      }
      case "G28":
        return this.homeStep();
      case "G7":
        return this.jointMove(parsed);
      case "G90":
        this.absolute = true;
        return ok();
      case "G91":
        this.absolute = false;
        return ok();
      case "G93":
        return this.queryPosition();
      case "M3":
      case "M4":
        return this.profile.family === "elbot" ? this.elbotOutput(parsed) : this.outputOn(parsed);
      case "M5":
        return this.profile.family === "elbot" ? this.elbotOutput(parsed) : this.outputOff(parsed);
      case "M7":
        return this.readInputs(parsed);
      case "M463":
        if (this.profile.family !== "elbot") return reject("Unknown:Gcode!");
        return say([`MotorState:axes=6 status_words=[${this.driveWords().map(v => "0x" + v.toString(16)).join(",")}] valid=[1,1,1,1,1,1] fault=0 estop_latched=${Number(this.stopped)} robot_stop=${Number(this.stopped)}`]);
      case "M209":
        if (this.profile.family !== "elbot") return reject("Unknown:Gcode!");
        if (this.armJoints) this.origins = this.armJoints.map((q, i) => this.origins[i] + Math.round(q * 1000));
        this.loseReference();
        this.armJoints = null;
        this.known = null;
        this.pos = { ...this.home };
        return say(["OK"]);
      case "M84":
        this.knownMotors = false;
        this.loseReference();
        return ok();
      case "M85":
        this.knownMotors = true;
        return ok();
      case "M203":
        // X3: jerk. X2: answered and ignored, like the real firmware (its handler is empty).
        if (this.x2) return word(parsed, "S") === undefined ? reject("Error:Missing value") : ok();
        return this.setMotionWord("jerk", word(parsed, "S"));
      case "M204":
        return this.setMotionWord("accel", word(parsed, "A"));
      case "M205": {
        const s = word(parsed, "S");
        if (s !== undefined && !this.x2) {
          this.motion.endSpeed = s;
          this.knownMotion = { ...this.knownMotion, endSpeed: s };
        }
        return this.setMotionWord("startSpeed", s);
      }
      case "M216": {
        if (this.profile.family !== "elbot" || !parsed.words.length) break;
        const next = { ...this.homeSpeed };
        for (const { letter, value } of parsed.words) {
          if (!Object.hasOwn(next, letter) || !Number.isFinite(value)) return reject("Unknown:Gcode!");
          next[letter as keyof typeof next] = value;
        }
        const { F, A, J, S, E } = next;
        if (F <= 0 || A <= 0 || J <= 0 || S < 0 || E < 0 || S > F || E > F) return reject("Unknown:Gcode!");
        this.homeSpeed = next;
        return ok();
      }
      case "M210":
        if (this.x2) break;
        this.applyMotionWords(parsed);
        return ok();
      case "M220":
        if (this.x2) break;
        return say([this.motionReport()]);
      case "M360": {
        const kind = endEffectorFromCode(word(parsed, "E") ?? -1);
        if (!kind || !this.profile.endEffectors.includes(kind)) return reject("Error:Unknown end effector");
        this.tool = { kind, on: false, value: null };
        return ok();
      }
      case "M206":
      case "M207":
      case "M361":
      case "M362":
      case "M500":
        return ok();
      case "M501":
      case "M502":
        this.loseReference();
        return ok();
    }
    return reject(`Unknown:${parsed.text}`);
  }

  lines(action: DeviceAction, ctx: ActionContext): string[] {
    switch (action.type) {
      case "home":
        // Home is the one action that resumes a stopped robot.
        return ["Emergency:Resume", "G28", ...this.setupLines(ctx.cautious), "Position"];
      case "queryPosition":
        return ["Position"];
      case "jog": {
        if (!this.profile.axes.includes(action.axis)) {
          throw unsupported(`this robot has no ${action.axis.toUpperCase()} axis`);
        }
        let target = (this.pos[action.axis] ?? 0) + action.distance;
        // An arm's tool turned past half a turn about X or Z is the same turn from the other side.
        if (this.isArm() && (action.axis === "w" || action.axis === "v")) target = halfTurn(target);
        const feed = action.feed ?? ctx.jogFeed;
        return [`G01 ${action.axis.toUpperCase()}${fmt(target)} F${fmt(feed)}`, ...this.restoreLines(feed)];
      }
      case "moveTo": {
        const parts: string[] = [];
        for (const axis of MOVE_AXES) {
          const value = action.target[axis];
          if (value == null) continue;
          if (!this.profile.axes.includes(axis)) throw unsupported(`this robot has no ${axis.toUpperCase()} axis`);
          parts.push(`${axis.toUpperCase()}${fmt(action.relative ? (this.pos[axis] ?? 0) + value : value)}`);
        }
        if (!parts.length) throw invalid("the move names no axis");
        const m = action.motion;
        if (m?.feed != null) parts.push(`F${fmt(m.feed)}`);
        if (!this.x2) {
          if (m?.accel != null) parts.push(`A${fmt(m.accel)}`);
          if (m?.jerk != null) parts.push(`J${fmt(m.jerk)}`);
          if (m?.startSpeed != null) parts.push(`S${fmt(m.startSpeed)}`);
          if (m?.endSpeed != null) parts.push(`E${fmt(m.endSpeed)}`);
        }
        return [`G01 ${parts.join(" ")}`, ...this.restoreLines(m?.feed)];
      }
      case "setMotion": {
        const m = action.motion;
        if (this.x2) {
          const lines: string[] = [];
          if (m.feed != null) lines.push(`G01 F${fmt(m.feed)}`);
          if (m.accel != null) lines.push(`M204 A${fmt(m.accel)}`);
          if (m.startSpeed != null) lines.push(`M205 S${fmt(m.startSpeed)}`);
          if (!lines.length) throw invalid("no motion parameter given");
          return lines;
        }
        const parts: string[] = [];
        if (m.feed != null) parts.push(`F${fmt(m.feed)}`);
        if (m.accel != null) parts.push(`A${fmt(m.accel)}`);
        if (m.jerk != null) parts.push(`J${fmt(m.jerk)}`);
        if (m.startSpeed != null) parts.push(`S${fmt(m.startSpeed)}`);
        if (m.endSpeed != null) parts.push(`E${fmt(m.endSpeed)}`);
        if (!parts.length) throw invalid("no motion parameter given");
        return [`M210 ${parts.join(" ")}`];
      }
      case "setEndEffector":
        if (this.profile.family === "elbot") return [action.on ? "M03 D0 W1" : "M05 D0"];
        if (!action.on) return ["M05"];
        return [action.value != null ? `M03 S${fmt(action.value)}` : "M03"];
      case "selectEndEffector": {
        const code = END_EFFECTOR_CODES[action.kind];
        if (code === undefined || !this.profile.endEffectors.includes(action.kind)) {
          throw unsupported(`this robot has no ${action.kind} tool`);
        }
        return [`M360 E${code}`];
      }
      case "setFlangeOutput":
        if (!Number.isInteger(action.index) || action.index < 0 || action.index >= this.flangeOutputs.length) throw invalid("invalid flange output");
        return [action.on ? `M03 D${action.index} W1 T1` : `M05 D${action.index} T1`];
      case "setOutput16":
        if (this.profile.family !== "elbot") throw unsupported("no 16-bit output command");
        if (!Number.isInteger(action.index) || action.index < 0 || action.index >= this.pwmOut.length ||
            !Number.isInteger(action.value) || action.value < 0 || action.value > 65535) throw invalid("invalid analog output");
        return [action.value === 0 ? `M05 P${action.index}` : `M04 P${action.index} W${action.value}`];
      case "setOutput": {
        const count = action.analog ? this.pwmOut.length : this.digitalOut.length;
        if (action.index < 0 || action.index >= count) throw unsupported(`no such output: ${action.index}`);
        if (this.profile.family === "elbot") {
          if (!Number.isInteger(action.index) || !Number.isInteger(action.value) ||
              action.value < 0 || action.value > (action.analog ? 255 : 1)) throw invalid("invalid output");
          if (action.analog) return [action.value === 0 ? `M05 P${action.index}` : `M03 P${action.index} W${action.value}`];
          return [action.value ? `M03 D${action.index} W1` : `M05 D${action.index}`];
        }
        if (action.analog) {
          return [action.value > 0 ? `M03 P${action.index} W${fmt(action.value)}` : `M05 P${action.index}`];
        }
        return [`${action.value ? "M03" : "M05"} D${action.index}`];
      }
      case "readInputs": {
        const lines: string[] = [];
        if (this.inputs.length) lines.push(`M07 ${this.inputs.map((_, i) => `I${i}`).join(" ")}`);
        if (this.analogInputs.length) lines.push(`M07 ${this.analogInputs.map((_, i) => `A${i}`).join(" ")}`);
        if (this.flangeInputs.length) lines.push("M07 I0 I1 T1");
        if (!lines.length) throw unsupported("this robot has no inputs");
        return lines;
      }
      case "moveJoints": {
        if (!this.isArm()) throw unsupported("a delta robot has no joint move");
        const words = action.joints.flatMap((a, k) => (a === null ? [] : [`${"XYZWUR"[k]}${fmt(round3(a))}`]));
        if (!words.length) throw invalid("the move names no joint");
        const line = `G07 ${words.join(" ")}${action.feed === null ? "" : ` F${fmt(action.feed)}`}`;
        return [...(this.absolute ? [line] : ["G90", line, "G91"]), "Position", "Angle"];
      }
      case "setMotors":
        return [action.enabled ? "M85" : "M84"];
      default:
        throw unsupported(`a robot cannot do "${action.type}"`);
    }
  }

  /** Hold-to-jog: one small step along an axis. Returns the wire line, or null when the
   *  step would leave the workspace. */
  nudge(axis: Axis, delta: number): string | null {
    if (!this.profile.axes.includes(axis)) return null;
    let value = (this.pos[axis] ?? 0) + delta;
    if (this.isArm() && (axis === "w" || axis === "v")) value = halfTurn(value);
    const target: Position = { ...this.pos, [axis]: value };
    if (!this.reachable(target, [axis])) return null;
    this.pos = target;
    this.known = { ...target };
    this.trusted = true;
    this.armJoints = null;
    return `G01 ${axis.toUpperCase()}${fmt(target[axis] ?? 0)}`;
  }

  /** A held jog in an arm's tool frame: the flange put at `target` (all six axes). The wire
   *  line, or null when it is out of reach. */
  placeAt(target: Position): string | null {
    if (!this.isArm() || !this.reachable(target, MOVE_AXES)) return null;
    this.pos = { ...target };
    this.known = { ...target };
    this.trusted = true;
    this.armJoints = null;
    const t = target;
    return `G01 X${fmt(t.x)} Y${fmt(t.y)} Z${fmt(t.z)} W${fmt(t.w ?? 0)} U${fmt(t.u ?? 0)} V${fmt(t.v ?? 0)}`;
  }

  /** Follow: move straight toward `target` by at most `maxStep` mm; the line, or null
   * when the robot is already there or the next point is out of reach. */
  stepToward(target: { x: number; y: number; z: number }, maxStep: number): string | null {
    const from = { x: this.pos.x ?? 0, y: this.pos.y ?? 0, z: this.pos.z ?? 0 };
    const d = Math.hypot(target.x - from.x, target.y - from.y, target.z - from.z);
    if (d < 0.1) return null;
    const k = Math.min(1, maxStep / d);
    const next: Position = {
      ...this.pos,
      x: round3(from.x + (target.x - from.x) * k),
      y: round3(from.y + (target.y - from.y) * k),
      z: round3(from.z + (target.z - from.z) * k),
    };
    if (!this.reachable(next, ["x", "y", "z"])) return null;
    this.pos = next;
    this.known = { ...next };
    this.trusted = true;
    this.armJoints = null;
    return `G01 X${fmt(next.x ?? 0)} Y${fmt(next.y ?? 0)} Z${fmt(next.z ?? 0)}`;
  }

  isHomed(): boolean {
    return this.homed;
  }

  isStopped(): boolean {
    return this.stopped;
  }

  stop() {
    this.stopped = true;
    return { line: "Emergency:Stop", replies: ["Delta:Stop"] };
  }

  untrust() {
    this.trusted = false;
    this.moving = false;
    if (this.homing) {
      this.homing = false;
      this.homed = false;
    }
  }

  state(): DeviceState {
    const inputs: IoPoint[] = [
      ...this.inputs.map((value, index) => ({ index, analog: false, value })),
      ...this.analogInputs.map((value, index) => ({ index, analog: true, value })),
    ];
    const outputs: IoPoint[] = [
      ...this.digitalOut.map((value, index) => ({ index, analog: false, value })),
      ...this.pwmOut.map((value, index) => ({ index, analog: true, value, word16: this.pwmWords[index] })),
    ];
    return {
      ...emptyState(),
      robot: {
        homed: this.homing ? "homing" : this.homed ? "homed" : "unknown",
        stopped: this.stopped,
        stopIgnored: false,
        position: this.known ? { ...this.known } : null,
        positionTrusted: this.trusted && this.homed,
        moving: this.moving,
        motorsEnabled: this.knownMotors,
        drives: this.profile.family === "elbot"
          ? { statusWords: this.driveWords(), fault: null, estopPressed: false, motionStop: false }
          : null,
        absolute: this.absolute,
        motion: { ...this.knownMotion },
        endEffector: { ...this.tool },
        inputs,
        outputs,
        flangeInputs: this.flangeInputs.map((value, index) => ({ index, analog: false, value })),
        flangeOutputs: this.flangeOutputs.map((value, index) => ({ index, analog: false, value })),
        tracking: this.tracking ? { velocity: [...this.tracking] } : null,
        // The mock works out an arm's joints only from joint moves and known reference poses.
        joints: this.armJoints ?? this.joints(),
      },
    };
  }

  private atHome(p: { x: number; y: number; z: number; w?: number | null; u?: number | null; v?: number | null }) {
    const h = this.home;
    return [p.x - h.x, p.y - h.y, p.z - h.z, (p.w ?? 0) - (h.w ?? 0), (p.u ?? 0) - (h.u ?? 0), (p.v ?? 0) - (h.v ?? 0)].every((d) => Math.abs(d) < 0.01);
  }

  reportEveryMs() {
    return 0;
  }

  report() {
    return null;
  }
}

// ───────────────────────────── X Conveyor / X Encoder board ─────────────────────────────

const BOARD_MODES: ConveyorMode[] = ["output", "position", "velocity", "input"];

/** Speed of the belt an encoder-only board is mounted on (mm/s): the line "next door". */
const ENCODER_BELT_SPEED = 20;

export class ConveyorBoardSim implements Sim {
  // device
  private mode = 2;
  private speed = 0;
  private positionSpeed = 50;
  private motorPosition = 0;
  private belt = 0;
  private beltAt: number;
  private reportMs = 0;
  private outputs = [0, 0, 0, 0];

  // app
  private knownMode: ConveyorMode = "unknown";
  private knownSpeed: number | null = null;
  private knownPosition: number | null = null;
  private moving = false;
  private encoderPosition: number | null = null;
  private encoderAt: number | null = null;
  private knownReportMs: number | null = null;

  constructor(
    readonly kind: "conveyor" | "encoder",
    private readonly now: () => number = Date.now,
  ) {
    this.beltAt = now();
  }

  handshake(): string[] {
    return this.kind === "conveyor"
      ? ["IsXConveyor", "FirmwareVersion", "M315"]
      : ["IsXEncoder", "FirmwareVersion", "M318"];
  }

  identity(): DeviceIdentity {
    return {
      handshake: this.kind === "conveyor" ? "YesXConveyor" : "YesXEncoder",
      model: this.kind === "conveyor" ? "XConveyor" : "XEncoder",
      firmware: "2.1.1",
      extra: { MainboardVersion: "2.1" },
    };
  }

  /** Belt travel so far (mm): what the encoder counts. */
  private advance(): number {
    const t = this.now();
    const beltSpeed = this.kind === "encoder" ? ENCODER_BELT_SPEED : this.mode >= 2 ? this.speed : 0;
    this.belt += (beltSpeed * (t - this.beltAt)) / 1000;
    this.beltAt = t;
    return this.belt;
  }

  private encoderLine(): string {
    const position = this.advance();
    this.encoderPosition = Math.round(position * 100) / 100;
    this.encoderAt = this.now();
    return `P0:${position.toFixed(2)}`;
  }

  precheck(): SimError | null {
    return null;
  }

  exec(line: string): SimStep {
    const parsed = parseLine(line);
    switch (parsed.text) {
      case "IsXConveyor":
        return say(["YesXConveyor"]);
      case "IsXEncoder":
        return say(["YesXEncoder"]);
      case "FirmwareVersion":
        return say(["FirmwareVersion:2.1.1"]);
      case "MainboardVersion":
        return say(["MainboardVersion:2.1"]);
      case "Date":
        return say(["FirmwareDate:27/10/2026"]);
      case "Address":
        return say(["Address:1"]);
    }
    // These commands take a bare number after the code (`M310 2`), not letter words.
    const number = Number(parsed.text.split(/\s+/)[1]);
    switch (parsed.code) {
      case "M310": {
        if (!Number.isInteger(number) || number < 0 || number > 3) return reject("Unknown:Gcode!");
        this.advance();
        if (number !== this.mode) {
          this.mode = number;
          this.speed = 0;
          this.motorPosition = 0;
          this.knownSpeed = 0;
          this.knownPosition = 0;
        }
        this.knownMode = BOARD_MODES[number];
        return ok();
      }
      case "M311": {
        if (!Number.isFinite(number)) return reject("Unknown:Gcode!");
        this.advance();
        if (this.mode >= 2) {
          this.speed = clamp(number, -600, 600);
          this.knownSpeed = this.speed;
        }
        return ok();
      }
      case "M313":
        if (!Number.isFinite(number)) return reject("Unknown:Gcode!");
        this.positionSpeed = clamp(Math.abs(number), 1, 600);
        return ok();
      case "M312": {
        if (!Number.isFinite(number)) return reject("Unknown:Gcode!");
        // Wrong mode: the firmware ignores the line and never answers.
        if (this.mode !== 1) return { delayMs: 0, motion: false, silent: true, finish: () => ({ replies: [], rejected: false }) };
        const from = this.motorPosition;
        const distance = Math.abs(number - from);
        this.moving = distance > 0;
        return {
          delayMs: clamp(Math.round((distance / this.positionSpeed) * 1000), 30, 20000),
          motion: true,
          finish: () => {
            this.moving = false;
            this.belt += number - from;
            this.motorPosition = number;
            this.knownPosition = number;
            return { replies: ["Ok"], rejected: false };
          },
          abort: (fraction) => {
            this.moving = false;
            const at = lerp(from, number, clamp(fraction, 0, 1));
            this.belt += at - from;
            this.motorPosition = at;
            this.knownPosition = Math.round(at * 100) / 100;
          },
        };
      }
      case "M315":
        if (parsed.words.length === 0) return say([`M:${this.mode} S:31.83 R:0`], 25, () => (this.knownMode = BOARD_MODES[this.mode]));
        return ok();
      case "M316":
        this.advance();
        this.belt = 0;
        return ok();
      case "M317":
        if (has(parsed, "R")) {
          this.advance();
          this.belt = 0;
          this.encoderPosition = 0;
          this.encoderAt = this.now();
          return ok();
        }
        if (has(parsed, "T")) {
          const period = word(parsed, "T") ?? 0;
          this.reportMs = period >= 50 ? Math.min(period, 65535) : 0;
          this.knownReportMs = this.reportMs;
          return ok();
        }
        return {
          delayMs: 25,
          motion: false,
          finish: () => ({ replies: [this.encoderLine()], rejected: false }),
        };
      case "M318":
        if (parsed.words.length === 0) {
          return say([`M:0 C:4 S:5.12 R:0 T:${this.reportMs}`], 25, () => (this.knownReportMs = this.reportMs));
        }
        return ok();
      case "M330": {
        const pin = word(parsed, "P");
        const level = word(parsed, "V");
        if (pin === undefined || level === undefined || pin < 0 || pin > 3) return reject("Unknown:Gcode!");
        this.outputs[pin] = level ? 1 : 0;
        return ok();
      }
      case "M331": {
        const pin = word(parsed, "V");
        if (pin === undefined) return ok();
        return say([`I${pin} V${(Math.floor(this.now() / 4000) + pin) % 2}`]);
      }
    }
    return reject("Unknown:Gcode!");
  }

  lines(action: DeviceAction): string[] {
    if (this.kind === "encoder") {
      switch (action.type) {
        case "encoderRead":
          return ["M317"];
        case "encoderReset":
          return ["M317 R"];
        case "encoderAutoReport":
          return [`M317 T${Math.max(0, Math.round(action.intervalMs))}`];
        default:
          throw unsupported(`an encoder cannot do "${action.type}"`);
      }
    }
    switch (action.type) {
      case "conveyorSetMode": {
        const index = BOARD_MODES.indexOf(action.mode);
        if (index < 0) throw unsupported(`this conveyor has no "${action.mode}" mode`);
        return [`M310 ${index}`];
      }
      case "conveyorRun":
        return this.mode >= 2 ? [`M311 ${fmt(action.speed)}`] : ["M310 2", `M311 ${fmt(action.speed)}`];
      case "conveyorMoveTo": {
        const lines = this.mode === 1 ? [] : ["M310 1"];
        if (action.speed != null) lines.push(`M313 ${fmt(Math.abs(action.speed))}`);
        lines.push(`M312 ${fmt(action.position)}`);
        return lines;
      }
      case "encoderRead":
        return ["M317"];
      case "encoderReset":
        return ["M317 R"];
      default:
        throw unsupported(`a conveyor cannot do "${action.type}"`);
    }
  }

  stop() {
    if (this.kind === "encoder") return null;
    if (this.mode === 1) return { line: "M315 P", replies: ["Ok"] };
    this.advance();
    this.speed = 0;
    this.knownSpeed = 0;
    return { line: "M311 0", replies: ["Ok"] };
  }

  untrust() {
    this.moving = false;
  }

  state(): DeviceState {
    if (this.kind === "encoder") {
      return {
        ...emptyState(),
        encoder: {
          position: this.encoderPosition,
          updatedAt: this.encoderAt,
          autoReportMs: this.knownReportMs,
        },
      };
    }
    return {
      ...emptyState(),
      conveyor: {
        mode: this.knownMode,
        speed: this.knownSpeed,
        position: this.knownPosition,
        running: this.moving || (this.knownSpeed ?? 0) !== 0,
      },
    };
  }

  reportEveryMs() {
    return this.reportMs;
  }

  report() {
    return this.reportMs ? this.encoderLine() : null;
  }
}

// ───────────────────────────── Slider X ─────────────────────────────

export class SliderSim implements Sim {
  readonly kind = "slider" as const;
  private homed = false;
  private homing = false;
  private moving = false;
  private position = 0;
  private known: number | null = null;
  private speed = 60;
  private accel = 500;
  private knownSpeed: number | null = null;
  private knownAccel: number | null = null;

  handshake(): string[] {
    // The slider has no documented handshake (M323 would release the motor).
    return [];
  }

  identity(): DeviceIdentity {
    return { handshake: "", model: "Slider X", firmware: null, extra: {} };
  }

  precheck(line: string, requireHome: boolean): SimError | null {
    const parsed = parseLine(line);
    if (parsed.code !== "M322") return null;
    const target = Number(parsed.text.split(/\s+/)[1]);
    if (requireHome && !this.homed) {
      return { code: "notHomed", message: `"${parsed.text}" was not sent: the slider is not homed` };
    }
    if (Number.isFinite(target) && (target < 0 || target > SLIDER_TRAVEL_MM)) {
      return {
        code: "outOfWorkspace",
        message: `"${parsed.text}" was not sent: the slider travels 0 to ${SLIDER_TRAVEL_MM} mm`,
      };
    }
    return null;
  }

  exec(line: string): SimStep {
    const parsed = parseLine(line);
    const number = Number(parsed.text.split(/\s+/)[1]);
    switch (parsed.code) {
      case "M320": {
        this.homing = true;
        this.moving = true;
        return {
          delayMs: clamp(Math.round((this.position / this.speed) * 1000), 700, 6000),
          motion: true,
          finish: () => {
            this.homing = false;
            this.moving = false;
            this.homed = true;
            this.position = 0;
            this.known = 0;
            return { replies: ["Ok"], rejected: false };
          },
          abort: () => {
            this.homing = false;
            this.moving = false;
            this.homed = false;
            this.known = null;
          },
        };
      }
      case "M321":
        if (!Number.isFinite(number)) return reject("Unknown:M321");
        this.speed = clamp(number, 1, 80);
        this.knownSpeed = this.speed;
        return ok();
      case "M324":
        if (!Number.isFinite(number)) return reject("Unknown:M324");
        this.accel = clamp(number, 1, 900);
        this.knownAccel = this.accel;
        return ok();
      case "M322": {
        if (!Number.isFinite(number)) return reject("Unknown:M322");
        const from = this.position;
        const to = clamp(number, 0, SLIDER_TRAVEL_MM);
        this.moving = true;
        return {
          delayMs: moveDurationMs(Math.abs(to - from), this.speed, this.accel),
          motion: true,
          finish: () => {
            this.moving = false;
            this.position = to;
            this.known = to;
            return { replies: ["Ok"], rejected: false };
          },
          abort: (fraction) => {
            this.moving = false;
            this.position = lerp(from, to, clamp(fraction, 0, 1));
            this.known = null;
            this.homed = false;
          },
        };
      }
      case "M323":
        // Motor released: the carriage can be pushed by hand, so the reference is gone.
        this.homed = false;
        this.known = null;
        return ok();
    }
    return reject(`Unknown:${parsed.text}`);
  }

  lines(action: DeviceAction): string[] {
    switch (action.type) {
      case "sliderHome":
        return ["M320"];
      case "sliderMoveTo": {
        const lines: string[] = [];
        if (action.speed != null) lines.push(`M321 ${fmt(action.speed)}`);
        if (action.accel != null) lines.push(`M324 ${fmt(action.accel)}`);
        lines.push(`M322 ${fmt(action.position)}`);
        return lines;
      }
      case "sliderRelease":
        return ["M323"];
      default:
        throw unsupported(`a slider cannot do "${action.type}"`);
    }
  }

  stop() {
    return null;
  }

  untrust() {
    this.moving = false;
    if (this.homing) {
      this.homing = false;
      this.homed = false;
    }
  }

  state(): DeviceState {
    return {
      ...emptyState(),
      slider: {
        homed: this.homing ? "homing" : this.homed ? "homed" : "unknown",
        position: this.known,
        speed: this.knownSpeed,
        accel: this.knownAccel,
        moving: this.moving,
      },
    };
  }

  reportEveryMs() {
    return 0;
  }

  report() {
    return null;
  }
}

// ───────────────────────────── generic ─────────────────────────────

export class GenericSim implements Sim {
  readonly kind = "generic" as const;

  handshake(): string[] {
    return [];
  }

  identity(): DeviceIdentity {
    return { handshake: "", model: null, firmware: null, extra: {} };
  }

  precheck(): SimError | null {
    return null;
  }

  exec(): SimStep {
    return ok(40);
  }

  lines(action: DeviceAction): string[] {
    throw unsupported(`a generic device cannot do "${action.type}"; send lines from the console`);
  }

  stop() {
    return null;
  }

  untrust() {}

  state(): DeviceState {
    return { ...emptyState(), text: { line: null, count: 0, at: null } };
  }

  reportEveryMs() {
    return 0;
  }

  report() {
    return null;
  }
}

// ───────────────────────────── helpers ─────────────────────────────

/** Largest `M03 S<value>` of a tool, or null when the tool is just on/off. */
export function toolValueMax(kind: EndEffectorKind): number | null {
  if (kind === "gripper") return 100;
  if (kind === "laser") return 255;
  return null;
}

function unsupported(message: string): SimError {
  return { code: "unsupported", message };
}

function invalid(message: string): SimError {
  return { code: "invalidArgument", message };
}

export function createSim(profile: ProfileInfo, now: () => number = Date.now, options?: DeviceOptions): Sim {
  switch (profile.kind) {
    case "io":
      return new IoSim(options?.signals ?? { pollMs: 100, lowWordFirst: false, signals: [] }, now, profile.id === "welder-sim");
    case "robot":
      return new RobotSim(profile, now, options?.extraAxes, options?.workspace);
    case "conveyor":
      return new ConveyorBoardSim("conveyor", now);
    case "encoder":
      return new ConveyorBoardSim("encoder", now);
    case "slider":
      return new SliderSim();
    default:
      return new GenericSim();
  }
}

/** State shown for a device that is not connected: the right part, everything unknown. */
export function unknownState(profile: ProfileInfo, tool: EndEffectorKind): DeviceState {
  const state = emptyState();
  switch (profile.kind) {
    case "robot":
      state.robot = {
        homed: "unknown",
        stopped: false,
        stopIgnored: false,
        position: null,
        positionTrusted: false,
        moving: false,
        motorsEnabled: null,
        absolute: true,
        motion: {},
        endEffector: { kind: tool, on: false, value: null },
        inputs: [
          ...Array.from({ length: profile.digitalInputs }, (_, index) => ({ index, analog: false, value: null })),
          ...Array.from({ length: profile.analogInputs }, (_, index) => ({ index, analog: true, value: null })),
        ],
        outputs: [
          ...Array.from({ length: profile.digitalOutputs }, (_, index) => ({ index, analog: false, value: null })),
          ...Array.from({ length: profile.pwmOutputs }, (_, index) => ({ index, analog: true, value: null })),
        ],
      };
      break;
    case "conveyor":
      state.conveyor = { mode: "unknown", speed: null, position: null, running: false };
      break;
    case "encoder":
      state.encoder = { position: null, updatedAt: null, autoReportMs: null };
      break;
    case "slider":
      state.slider = { homed: "unknown", position: null, speed: null, accel: null, moving: false };
      break;
    case "io":
      state.signals = { values: {} };
      break;
    case "generic":
      state.text = { line: null, count: 0, at: null };
      break;
  }
  return state;
}
