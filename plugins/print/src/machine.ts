// The robots, as the print program has to talk to them. Outputs are switched differently on
// each line of Delta X robots, the valid output numbers differ, and only some have an axis
// that moves in step with the path (an extruder): this table is the one place that knows.
// Sources: the command references in docs/reference/devices and what the firmware does
// (W keeps step with the path on the Delta X 2 in printer mode and on the Delta X S).

export type Family = "x2" | "x3" | "xs" | "other";

export interface Dialect {
  family: Family;
  /** Output numbers that switch on and off, and those that take a level. */
  digital: number[];
  pwm: number[];
  /** Highest level of `M03` PWM. */
  pwmTop: number;
  on(pin: number): string;
  off(pin: number): string;
  level(pin: number, expression: string): string;
  levelOff(pin: number): string;
  /** Axes that move in step with the path, when the robot is set up for it. */
  axes: string[];
  /** Smallest axis step the robot makes; shorter ones are lost (Delta X S) or saved up (Delta X 2). */
  minStep: number;
  /** Shortest move the robot makes, mm; it skips shorter ones (Delta X 2: 0.2, Delta X 3: 0.1, `M361`). */
  minMove: number;
  /** Lines that make the axis an extruder, before homing (homing then sets it to its start). */
  axisSetup: string[];
  /** The robot heats a hot end itself. */
  heater: boolean;
  /** Read a digital input into `#<robot>.I<n>`. */
  readInput(pin: number): string;
  inputs: number[];
}

export function familyOf(model: string): Family {
  if (model === "delta-x-2" || model === "delta-x-1") return "x2";
  if (model === "delta-x-3") return "x3";
  if (model.startsWith("delta-x-s")) return "xs";
  return "other";
}

const range = (n: number) => Array.from({ length: n }, (_, i) => i);

export const DIALECTS: Record<Family, Dialect> = {
  // One tool output, driven by `M03` / `M03 S<0–255>` / `M05` once a custom tool is selected
  // (`M360 E5`, below in the tool); `M360 E4` makes W the extruder.
  x2: {
    family: "x2",
    digital: [0],
    pwm: [0],
    pwmTop: 255,
    on: () => "M03",
    off: () => "M05",
    level: (_pin, e) => `M03 S[${e}]`,
    levelOff: () => "M05",
    axes: ["W"],
    minStep: 0.012,
    minMove: 0.2,
    axisSetup: ["M360 E4"],
    heater: true,
    // Reading an input is not on the Delta X 2's command page.
    readInput: () => "",
    inputs: [],
  },
  // D0–D3 on and off (D4 is the end effector), P0–P1 PWM. W and U are servos: no extruder.
  x3: {
    family: "x3",
    digital: range(4),
    pwm: [0, 1],
    pwmTop: 255,
    on: (pin) => `M03 D${pin}`,
    off: (pin) => `M05 D${pin}`,
    level: (pin, e) => `M03 P${pin} W[${e}]`,
    levelOff: (pin) => `M05 P${pin}`,
    axes: [],
    minStep: 0,
    minMove: 0.1,
    axisSetup: [],
    heater: false,
    readInput: (pin) => `M07 I${pin}`,
    inputs: range(4),
  },
  // D0–D7 with W1/W0 (W always written), P0–P7 PWM (the outputs of the V5/V6 controller). W,
  // U and V are stepper axes when enabled (`M60`–`M62`); W follows the path, U and V only
  // while they stay under their top speed, so the extruder is W.
  xs: {
    family: "xs",
    digital: range(8),
    pwm: range(8),
    pwmTop: 255,
    on: (pin) => `M03 D${pin} W1`,
    off: (pin) => `M05 D${pin}`,
    level: (pin, e) => `M03 P${pin} W[${e}]`,
    levelOff: (pin) => `M05 P${pin}`,
    axes: ["W"],
    minStep: 0.05,
    minMove: 0,
    axisSetup: [],
    heater: false,
    readInput: (pin) => `M07 I${pin}`,
    inputs: range(6),
  },
  other: {
    family: "other",
    digital: [],
    pwm: [],
    pwmTop: 255,
    on: () => "",
    off: () => "",
    level: () => "",
    levelOff: () => "",
    axes: [],
    minStep: 0,
    minMove: 0,
    axisSetup: [],
    heater: false,
    readInput: () => "",
    inputs: [],
  },
};

/** Where the part stands on the robot. */
export interface Placement {
  /** Robot X and Y of the part's centre, mm. */
  x: number;
  y: number;
  /** Robot Z of the bed, where the first layer lies, mm. */
  bedZ: number;
  /** mm above the bed (and above the part, at the end) the tool travels at to start and to leave. */
  clearance: number;
}

export const PLACEMENT: Placement = { x: 0, y: 0, bedZ: -440, clearance: 20 };
