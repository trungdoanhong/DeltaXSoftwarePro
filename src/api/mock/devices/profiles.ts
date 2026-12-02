// Device profiles of the mock backend. Values follow docs/reference/devices/ where the
// documents state them; everything else is a plausible stand-in so the UI has ranges to
// work with. The real profiles are data files in `profiles/` (owner: core-protocol).
import type { EndEffectorKind, ProfileInfo } from "../../types";

export const DEFAULT_DEMO_MODEL = "delta-x-3";

export const mockProfiles: ProfileInfo[] = [
  {
    id: "delta-x-3",
    name: "Delta X 3",
    kind: "robot",
    family: "delta-x3",
    description: "Delta robot with two servo axes (W, U), vacuum, gripper or pen.",
    docsUrl: "https://docs.deltaxrobot.com/reference/gcodes/gc_x3/",
    baud: 115200,
    tcp: { host: "", port: 8844 },
    axes: ["x", "y", "z", "w", "u"],
    workspace: {
      radius: 170,
      zMin: -450,
      zMax: -291,
      w: { min: 0, max: 180 },
      u: { min: 0, max: 180 },
      v: null,
    },
    motion: {
      max: { feed: 2000, accel: 50000, jerk: 10_000_000, startSpeed: 500, endSpeed: 500 },
      default: { feed: 1500, accel: 15000, jerk: 550_000, startSpeed: 50, endSpeed: 50 },
      cautious: { feed: 100, accel: 1000, jerk: 10_000, startSpeed: 0, endSpeed: 0 },
      minStep: 0.1,
    },
    endEffectors: ["vacuum", "gripper", "pen"],
    tools: [
      { kind: "vacuum", on: "M03 D4", onValue: null, off: "M05", level: null },
      { kind: "gripper", on: null, onValue: "M03 S{value}", off: "M05", level: { min: 0, max: 100 } },
      { kind: "pen", on: null, onValue: null, off: null, level: null },
    ],
    digitalInputs: 4,
    digitalOutputs: 4,
    analogInputs: 2,
    pwmOutputs: 2,
    conveyorModes: [],
    simulated: true,
  },
  {
    id: "delta-x-2",
    name: "Delta X 2",
    kind: "robot",
    family: "delta-x2",
    description: "Desktop delta robot with an optional 4th axis (W).",
    docsUrl: "https://docs.deltaxrobot.com/reference/gcodes/gc_x2/",
    baud: 115200,
    tcp: null,
    axes: ["x", "y", "z", "w"],
    workspace: {
      radius: 160,
      zMin: -430,
      zMax: -230,
      w: { min: 0, max: 180 },
      u: null,
      v: null,
    },
    motion: {
      // X2 moves take only F; acceleration and begin/end speed are separate settings.
      max: { feed: 800, accel: 20000, jerk: null, startSpeed: 200, endSpeed: null },
      default: { feed: 200, accel: 1200, jerk: null, startSpeed: 40, endSpeed: null },
      cautious: { feed: 100, accel: 500, jerk: null, startSpeed: 20, endSpeed: null },
      minStep: 0.2,
    },
    endEffectors: ["vacuum", "gripper", "pen", "laser", "custom"],
    tools: [
      { kind: "vacuum", on: "M03", onValue: null, off: "M05", level: null },
      { kind: "gripper", on: "M03", onValue: "M03 S{value}", off: "M05", level: { min: 0, max: 100 } },
      { kind: "pen", on: null, onValue: null, off: null, level: null },
      { kind: "laser", on: null, onValue: "M03 S{value}", off: "M05", level: { min: 0, max: 255 } },
      { kind: "custom", on: "M03", onValue: "M03 S{value}", off: "M05", level: { min: 0, max: 255 } },
    ],
    digitalInputs: 0,
    digitalOutputs: 0,
    analogInputs: 0,
    pwmOutputs: 0,
    conveyorModes: [],
    simulated: true,
  },
  {
    id: "x-conveyor",
    name: "X Conveyor",
    kind: "conveyor",
    family: "x-conveyor",
    description: "Belt conveyor with speed and position modes.",
    docsUrl: "https://docs.deltaxrobot.com/reference/gcodes/gc_industrial_conveyor/",
    baud: 115200,
    tcp: { host: "", port: 8844 },
    axes: [],
    workspace: null,
    motion: {
      max: { feed: 600, accel: 5000, jerk: null, startSpeed: null, endSpeed: null },
      default: { feed: 50, accel: 500, jerk: null, startSpeed: null, endSpeed: null },
      cautious: { feed: 50, accel: 500, jerk: null, startSpeed: null, endSpeed: null },
      minStep: 0.1,
    },
    endEffectors: [],
    tools: [],
    digitalInputs: 4,
    digitalOutputs: 4,
    analogInputs: 0,
    pwmOutputs: 0,
    conveyorModes: ["output", "position", "velocity", "input"],
    simulated: true,
  },
  {
    id: "x-encoder",
    name: "X Encoder",
    kind: "encoder",
    family: "x-conveyor",
    description: "Belt encoder that reports how far the conveyor has moved.",
    docsUrl: "https://docs.deltaxrobot.com/reference/gcodes/gc_industrial_conveyor/#encoder-commands",
    baud: 115200,
    tcp: { host: "", port: 8844 },
    axes: [],
    workspace: null,
    motion: null,
    endEffectors: [],
    tools: [],
    digitalInputs: 0,
    digitalOutputs: 0,
    analogInputs: 0,
    pwmOutputs: 0,
    conveyorModes: [],
    simulated: true,
  },
  {
    id: "slider-x",
    name: "Slider X",
    kind: "slider",
    family: "slider-x",
    description: "Linear rail that carries a robot along 300 mm of travel.",
    docsUrl: "https://docs.deltaxrobot.com/reference/gcodes/gc_slider/",
    baud: 115200,
    tcp: null,
    axes: [],
    workspace: null,
    motion: {
      max: { feed: 80, accel: 900, jerk: null, startSpeed: null, endSpeed: null },
      default: { feed: 60, accel: 500, jerk: null, startSpeed: null, endSpeed: null },
      cautious: { feed: 30, accel: 300, jerk: null, startSpeed: null, endSpeed: null },
      minStep: 0.1,
    },
    endEffectors: [],
    tools: [],
    digitalInputs: 0,
    digitalOutputs: 0,
    analogInputs: 0,
    pwmOutputs: 0,
    conveyorModes: [],
    simulated: true,
  },
  {
    id: "generic",
    name: "Generic device",
    kind: "generic",
    family: "generic",
    description: "Any serial or network device that speaks text lines. Console only.",
    docsUrl: null,
    baud: 115200,
    tcp: null,
    axes: [],
    workspace: null,
    motion: null,
    endEffectors: [],
    tools: [],
    digitalInputs: 0,
    digitalOutputs: 0,
    analogInputs: 0,
    pwmOutputs: 0,
    conveyorModes: [],
    simulated: false,
  },
];

export function findProfile(id: string): ProfileInfo | undefined {
  return mockProfiles.find((p) => p.id === id);
}

/** Travel of the Slider X (mm). The contract's ProfileInfo has no field for it. */
export const SLIDER_TRAVEL_MM = 300;

/** `M360 E<n>` codes (docs/reference/devices/robot-x2.md, robot-x3.md). */
export const END_EFFECTOR_CODES: Partial<Record<EndEffectorKind, number>> = {
  vacuum: 0,
  gripper: 1,
  pen: 2,
  laser: 3,
  custom: 5,
};

export function endEffectorFromCode(code: number): EndEffectorKind | null {
  for (const [kind, value] of Object.entries(END_EFFECTOR_CODES)) {
    if (value === code) return kind as EndEffectorKind;
  }
  return null;
}
