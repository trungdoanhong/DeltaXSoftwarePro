import { describe, expect, it } from "vitest";
import type { Axis } from "../../types";
import { findProfile } from "./profiles";
import { mayGo } from "./reach";
import reach from "./reach.json";
import { ConveyorBoardSim, RobotSim, SliderSim, createSim, fmt, moveDurationMs, parseLine, unknownState } from "./sim";

const x3 = findProfile("delta-x-3")!;
const x2 = findProfile("delta-x-2")!;

/** Run a line to completion and return what the device said. */
function run(sim: { exec(line: string): { finish(): { replies: string[]; rejected: boolean } } }, line: string) {
  return sim.exec(line).finish();
}

describe("parseLine", () => {
  it("normalises G/M words and reads letter values", () => {
    const parsed = parseLine("g01 X10 Y-5.5 F100 ; comment");
    expect(parsed.code).toBe("G1");
    expect(parsed.words).toEqual([
      { letter: "X", value: 10 },
      { letter: "Y", value: -5.5 },
      { letter: "F", value: 100 },
    ]);
    expect(parsed.text).toBe("g01 X10 Y-5.5 F100");
  });

  it("keeps text commands as they are", () => {
    expect(parseLine("  IsDelta ")).toEqual({ code: "", words: [], text: "IsDelta" });
    expect(parseLine("M317 R").words[0].letter).toBe("R");
    expect(Number.isNaN(parseLine("M317 R").words[0].value)).toBe(true);
  });

  it("leaves out the output an arm's move switches on its path", () => {
    const parsed = parseLine("G01 X10 F80 OUT D2 S200 E100");
    expect(parsed.words).toEqual([
      { letter: "X", value: 10 },
      { letter: "F", value: 80 },
    ]);
  });
});

describe("helpers", () => {
  it("formats coordinates without noise", () => {
    expect(fmt(10)).toBe("10");
    expect(fmt(-0.0001)).toBe("0");
    expect(fmt(12.34567)).toBe("12.346");
  });

  it("estimates move time with a trapezoid profile", () => {
    // 100 mm at 100 mm/s with 1000 mm/s²: 1 s cruise + 0.1 s of ramps.
    expect(moveDurationMs(100, 100, 1000)).toBe(1100);
    expect(moveDurationMs(0, 100, 1000)).toBe(30);
    // Too short to reach the feed: triangle profile.
    expect(moveDurationMs(1, 1000, 1000)).toBe(63);
  });
});

describe("RobotSim (Delta X 3)", () => {
  it("answers the handshake and identity", () => {
    const sim = new RobotSim(x3);
    expect(run(sim, "IsDelta").replies).toEqual(["YesDelta"]);
    expect(run(sim, "Infor").replies.at(-1)).toBe("Model: DELTA_X_3");
    // Connecting only asks questions; the setup belongs to Home.
    expect(sim.handshake()).toEqual(["IsDelta", "Infor", "DeltaState"]);
    expect(sim.identity()).toMatchObject({ handshake: "YesDelta", model: "DELTA_X_3", firmware: "1.08" });
  });

  it("does not know its position before homing", () => {
    const sim = new RobotSim(x3);
    expect(run(sim, "Position")).toEqual({
      replies: ["Error:XYZ position is unknown; home with G28"],
      rejected: true,
    });
    expect(run(sim, "G01 X10").rejected).toBe(true);
    expect(sim.state().robot).toMatchObject({ homed: "unknown", position: null, positionTrusted: false });
    // Parameters and servo axes do not need homing.
    expect(run(sim, "G01 F200").replies).toEqual(["Ok"]);
  });

  it("homes, moves and reports its position", () => {
    const sim = new RobotSim(x3);
    const homing = sim.exec("G28");
    expect(sim.state().robot?.homed).toBe("homing");
    expect(homing.motion).toBe(true);
    expect(homing.finish().replies).toEqual(["Ok"]);
    expect(sim.state().robot).toMatchObject({ homed: "homed", positionTrusted: true, motorsEnabled: true });
    expect(run(sim, "Position").replies).toEqual(["0.00,0.00,-303.66"]);

    const move = sim.exec("G01 X30 Y40 Z-380 F200");
    expect(sim.state().robot?.moving).toBe(true);
    expect(move.delayMs).toBeGreaterThan(100);
    move.finish();
    const robot = sim.state().robot!;
    expect(robot.moving).toBe(false);
    expect(robot.position).toMatchObject({ x: 30, y: 40, z: -380, w: 180, u: 180 });
    expect(robot.motion.feed).toBe(200);
  });

  it("supports relative moves and a stop half way", () => {
    const sim = new RobotSim(x3);
    run(sim, "G28");
    run(sim, "G01 Z-400");
    run(sim, "G91");
    run(sim, "G01 X10");
    run(sim, "G01 X10");
    expect(sim.state().robot?.position?.x).toBe(20);
    expect(sim.state().robot?.absolute).toBe(false);
    run(sim, "G90");
    const move = sim.exec("G01 X120");
    move.abort?.(0.5);
    expect(sim.state().robot).toMatchObject({ moving: false, positionTrusted: false });
    expect(sim.state().robot?.position?.x).toBe(70);
    run(sim, "Position");
    expect(sim.state().robot?.positionTrusted).toBe(true);
  });

  it("checks reach before a line is sent", () => {
    const sim = new RobotSim(x3);
    expect(sim.precheck("G01 X10", true)?.code).toBe("notHomed");
    expect(sim.precheck("G01 X10", false)).toBeNull();
    expect(sim.precheck("G01 W45", true)).toBeNull();
    run(sim, "G28");
    // At Home the arms stand at their limit: down first, as with the core's simulator.
    expect(sim.precheck("G01 X10", true)?.code).toBe("outOfWorkspace");
    run(sim, "G01 Z-400");
    expect(sim.precheck("G01 X10", true)).toBeNull();
    // Inside the cylinder, but further than the arms stretch.
    expect(sim.precheck("G01 X160 Z-515", true)?.code).toBe("outOfWorkspace");
    sim.workspace = { ...x3.workspace!, radius: 50 };
    expect(sim.precheck("G01 X60", true)?.code).toBe("outOfWorkspace");
    sim.workspace = null;
    expect(sim.precheck("G01 X171", true)?.code).toBe("outOfWorkspace");
    expect(sim.precheck("G01 X121 Y121", true)?.code).toBe("outOfWorkspace");
    expect(sim.precheck("G01 Z-519", true)?.code).toBe("outOfWorkspace");
    expect(sim.precheck("G01 W361", true)?.code).toBe("outOfWorkspace");
    expect(sim.precheck("M03", true)).toBeNull();
  });

  it("drives the tool, outputs and inputs", () => {
    const sim = new RobotSim(x3, () => 0);
    run(sim, "M03");
    expect(sim.state().robot?.endEffector).toEqual({ kind: "vacuum", on: true, value: null });
    run(sim, "M05");
    expect(sim.state().robot?.endEffector.on).toBe(false);
    run(sim, "M360 E1");
    run(sim, "M03 S40");
    expect(sim.state().robot?.endEffector).toEqual({ kind: "gripper", on: true, value: 40 });
    expect(run(sim, "M360 E3").rejected).toBe(true); // no laser on an X3

    run(sim, "M03 D2");
    run(sim, "M03 P1 W128");
    const outputs = sim.state().robot!.outputs;
    expect(outputs.find((o) => !o.analog && o.index === 2)?.value).toBe(1);
    expect(outputs.find((o) => o.analog && o.index === 1)?.value).toBe(128);
    run(sim, "M05 D2");
    expect(sim.state().robot!.outputs.find((o) => !o.analog && o.index === 2)?.value).toBe(0);

    expect(run(sim, "M07 I0 I1 A0").replies).toEqual(["I0 V0", "I1 V1", "A0 V512"]);
    expect(sim.state().robot!.inputs.filter((i) => i.value !== null)).toHaveLength(3);
  });

  it("latches a stop until it is resumed", () => {
    const sim = new RobotSim(x3);
    run(sim, "G28");
    expect(run(sim, "DeltaState").replies).toEqual(["Free"]);
    expect(sim.stop()).toEqual({ line: "Emergency:Stop", replies: ["Delta:Stop"] });
    expect(sim.state().robot).toMatchObject({ stopped: true });
    expect(run(sim, "DeltaState").replies).toEqual(["Stop"]);
    // G and M codes would wait in the robot's queue, so the app never sends them.
    expect(sim.precheck("G01 X5", true)?.code).toBe("stopped");
    expect(sim.precheck("M03", true)?.code).toBe("stopped");
    expect(sim.precheck("G28", true)?.code).toBe("stopped");
    expect(sim.precheck("Position", true)).toBeNull();
    expect(sim.precheck("Emergency:Resume", true)).toBeNull();
    // Inside Home the lines after the resume pass.
    expect(sim.precheck("G28", true, true)).toBeNull();
    run(sim, "Emergency:Resume");
    expect(sim.state().robot).toMatchObject({ stopped: false });
    expect(sim.precheck("G01 X5 Y0 Z-400", true)).toBeNull();
  });

  it("loses its reference when the motors are switched off", () => {
    const sim = new RobotSim(x3);
    run(sim, "G28");
    run(sim, "M84");
    expect(sim.state().robot).toMatchObject({ homed: "unknown", motorsEnabled: false, positionTrusted: false });
  });

  it("turns typed actions into wire lines", () => {
    const sim = new RobotSim(x3);
    const ctx = { jogFeed: 100, cautious: true };
    run(sim, "G28");
    expect(sim.lines({ type: "home" }, ctx)).toEqual([
      "Emergency:Resume",
      "G28",
      "G90",
      "M210 F100 A1000 J10000 S0 E0",
      "Position",
    ]);
    expect(sim.lines({ type: "home" }, { ...ctx, cautious: false })).toEqual([
      "Emergency:Resume",
      "G28",
      "G90",
      "Position",
    ]);
    expect(sim.lines({ type: "jog", axis: "x", distance: 5, feed: null }, ctx)).toEqual(["G01 X5 F100"]);
    expect(sim.lines({ type: "jog", axis: "z", distance: -10, feed: 50 }, ctx)).toEqual(["G01 Z-313.66 F50"]);
    expect(
      sim.lines({ type: "moveTo", target: { x: 10, z: -300 }, relative: false, motion: { feed: 300 } }, ctx),
    ).toEqual(["G01 X10 Z-300 F300"]);
    expect(sim.lines({ type: "setMotion", motion: { feed: 200, accel: 2000 } }, ctx)).toEqual(["M210 F200 A2000"]);
    expect(sim.lines({ type: "setEndEffector", on: true, value: null }, ctx)).toEqual(["M03"]);
    expect(sim.lines({ type: "setEndEffector", on: true, value: 60 }, ctx)).toEqual(["M03 S60"]);
    expect(sim.lines({ type: "setEndEffector", on: false, value: null }, ctx)).toEqual(["M05"]);
    expect(sim.lines({ type: "selectEndEffector", kind: "pen" }, ctx)).toEqual(["M360 E2"]);
    expect(sim.lines({ type: "setOutput", index: 1, analog: false, value: 1 }, ctx)).toEqual(["M03 D1"]);
    expect(sim.lines({ type: "setOutput", index: 0, analog: true, value: 0 }, ctx)).toEqual(["M05 P0"]);
    expect(sim.lines({ type: "readInputs" }, ctx)).toEqual(["M07 I0 I1 I2 I3", "M07 A0 A1"]);
    expect(sim.lines({ type: "setMotors", enabled: false }, ctx)).toEqual(["M84"]);
    expect(() => sim.lines({ type: "jog", axis: "v", distance: 1, feed: null }, ctx)).toThrow();
    expect(() => sim.lines({ type: "conveyorRun", speed: 10 }, ctx)).toThrow();
  });

  it("separates Elbot controller pins from the flange and preserves M04 levels", () => {
    const sim = new RobotSim(findProfile("elbot")!);
    const ctx = { jogFeed: 100, cautious: true };
    expect(sim.handshake()).toEqual(["IsElbot", "Infor"]);
    expect(run(sim, "Infor").replies).toContain("Model: ELBOT-V1");
    const [line] = sim.lines({ type: "setFlangeOutput", index: 0, on: true }, ctx);
    expect(line).toBe("M03 D0 W1 T1");
    run(sim, line);
    expect(sim.state().robot!.flangeOutputs![0].value).toBe(1);
    expect(sim.state().robot!.outputs[0].value).toBeNull();
    expect(sim.state().robot!.endEffector.on).toBe(false);
    expect(run(sim, "M03 D2 W1 T1").rejected).toBe(true);
    const [wide] = sim.lines({ type: "setOutput16", index: 1, value: 65535 }, ctx);
    expect(wide).toBe("M04 P1 W65535");
    run(sim, wide);
    expect(sim.state().robot!.outputs[9]).toMatchObject({ value: 255, word16: 65535 });
    expect(run(sim, "M03 P1 W256").rejected).toBe(true);
    run(sim, "M03 P1 W0");
    expect(sim.state().robot!.outputs[9].word16).toBeUndefined();
    expect(sim.state().robot!.outputs[9].value).toBe(0);
    const reads = sim.lines({ type: "readInputs" }, ctx);
    expect(reads[2]).toBe("M07 I0 I1 T1");
    expect(run(sim, reads[2]).replies[1]).toMatch(/^TI1 V[01]$/);
    expect(sim.state().robot!.inputs[1].value).toBeNull();
    expect(sim.state().robot!.flangeInputs![1].value).not.toBeNull();
  });

  it("jogs in small steps until the edge of the workspace", () => {
    const sim = new RobotSim(x3);
    run(sim, "G28");
    expect(sim.nudge("z", 5)).toBeNull(); // already at the top
    expect(sim.nudge("z", -20)).toBe("G01 Z-323.66");
    expect(sim.nudge("x", 10)).toBe("G01 X10");
    expect(sim.state().robot?.position?.x).toBe(10);
  });
});

describe("RobotSim (Delta X 2)", () => {
  it("speaks the X2 dialect", () => {
    const sim = new RobotSim(x2);
    run(sim, "G28");
    expect(run(sim, "Position").replies).toEqual(["X0 Y0 Z-238 W0"]);
    expect(sim.handshake()).toEqual(["IsDelta", "Infor", "DeltaState"]);
    expect(sim.lines({ type: "home" }, { jogFeed: 50, cautious: true })).toEqual([
      "Emergency:Resume",
      "G28",
      "G90",
      "G01 F100",
      "M204 A1000",
      "M205 S20",
      "Position",
    ]);
    expect(sim.lines({ type: "setMotion", motion: { feed: 300, accel: 800, jerk: 5 } }, { jogFeed: 50, cautious: true })).toEqual([
      "G01 F300",
      "M204 A800",
    ]);
    expect(run(sim, "M210 F100").rejected).toBe(true);
    expect(sim.state().robot?.position?.u).toBeNull();
  });
});

describe("ConveyorBoardSim", () => {
  it("runs in velocity mode and counts belt travel", () => {
    let t = 0;
    const sim = new ConveyorBoardSim("conveyor", () => t);
    expect(sim.state().conveyor?.mode).toBe("unknown");
    expect(run(sim, "M315").replies).toEqual(["M:2 S:31.83 R:0"]);
    expect(sim.state().conveyor?.mode).toBe("velocity");
    run(sim, "M311 100");
    expect(sim.state().conveyor).toMatchObject({ speed: 100, running: true });
    t = 2000;
    expect(run(sim, "M317").replies).toEqual(["P0:200.00"]);
    run(sim, "M311 0");
    expect(sim.state().conveyor?.running).toBe(false);
    run(sim, "M317 R");
    expect(run(sim, "M317").replies).toEqual(["P0:0.00"]);
  });

  it("ignores a position move in the wrong mode without answering", () => {
    const sim = new ConveyorBoardSim("conveyor", () => 0);
    expect(sim.exec("M312 100").silent).toBe(true);
    run(sim, "M310 1");
    expect(sim.state().conveyor?.mode).toBe("position");
    run(sim, "M313 100");
    const move = sim.exec("M312 150");
    expect(move.delayMs).toBe(1500);
    expect(sim.state().conveyor?.running).toBe(true);
    move.finish();
    expect(sim.state().conveyor).toMatchObject({ position: 150, running: false });
  });

  it("expands typed actions with the mode switch they need", () => {
    const sim = new ConveyorBoardSim("conveyor", () => 0);
    expect(sim.lines({ type: "conveyorSetMode", mode: "position" })).toEqual(["M310 1"]);
    expect(sim.lines({ type: "conveyorRun", speed: -40 })).toEqual(["M311 -40"]);
    expect(sim.lines({ type: "conveyorMoveTo", position: 80, speed: 30 })).toEqual(["M310 1", "M313 30", "M312 80"]);
    expect(() => sim.lines({ type: "conveyorSetMode", mode: "manual" })).toThrow();
    expect(sim.stop()).toEqual({ line: "M311 0", replies: ["Ok"] });
  });

  it("works as an encoder with automatic reports", () => {
    let t = 0;
    const sim = new ConveyorBoardSim("encoder", () => t);
    expect(sim.handshake()).toEqual(["IsXEncoder", "FirmwareVersion", "M318"]);
    expect(sim.reportEveryMs()).toBe(0);
    run(sim, "M317 T100");
    expect(sim.reportEveryMs()).toBe(100);
    t = 1000;
    expect(sim.report()).toBe("P0:20.00");
    expect(sim.state().encoder).toEqual({ position: 20, updatedAt: 1000, autoReportMs: 100 });
    run(sim, "M317 T0");
    expect(sim.reportEveryMs()).toBe(0);
    expect(sim.lines({ type: "encoderAutoReport", intervalMs: 200 })).toEqual(["M317 T200"]);
    expect(sim.stop()).toBeNull();
  });
});

describe("SliderSim", () => {
  it("homes, moves inside its travel and releases", () => {
    const sim = new SliderSim();
    expect(sim.precheck("M322 100", true)?.code).toBe("notHomed");
    run(sim, "M320");
    expect(sim.state().slider).toMatchObject({ homed: "homed", position: 0 });
    expect(sim.precheck("M322 301", true)?.code).toBe("outOfWorkspace");
    expect(sim.lines({ type: "sliderMoveTo", position: 120, speed: 40, accel: null })).toEqual(["M321 40", "M322 120"]);
    run(sim, "M321 40");
    const move = sim.exec("M322 120");
    expect(sim.state().slider?.moving).toBe(true);
    move.finish();
    expect(sim.state().slider).toMatchObject({ position: 120, speed: 40, moving: false });
    run(sim, "M323");
    expect(sim.state().slider).toMatchObject({ homed: "unknown", position: null });
  });
});

describe("createSim / unknownState", () => {
  it("builds the simulator and the empty state matching the profile kind", () => {
    expect(createSim(x3).kind).toBe("robot");
    expect(createSim(findProfile("x-conveyor")!).kind).toBe("conveyor");
    expect(createSim(findProfile("x-encoder")!).kind).toBe("encoder");
    expect(createSim(findProfile("slider-x")!).kind).toBe("slider");
    expect(createSim(findProfile("generic")!).kind).toBe("generic");

    const robot = unknownState(x3, "vacuum").robot!;
    expect(robot.inputs).toHaveLength(6);
    expect(robot.outputs).toHaveLength(6);
    expect(unknownState(findProfile("x-encoder")!, "none")).toEqual({
      robot: null,
      conveyor: null,
      encoder: { position: null, updatedAt: null, autoReportMs: null },
      slider: null,
    });
    expect(unknownState(findProfile("generic")!, "none")).toEqual({
      robot: null,
      conveyor: null,
      encoder: null,
      slider: null,
      text: { line: null, count: 0, at: null },
    });
    expect(unknownState(findProfile("modbus-io")!, "none").signals).toEqual({ values: {} });
  });
});

describe("where the mock's robots go", () => {
  // Written by the core and the simulators: UPDATE_UI_PROFILES=1 cargo test -p deltax-protocol --test ui_mock_profiles
  it.each(reach)("stands and is refused like the core's $profile", ({ profile: id, home, from, points }) => {
    const profile = findProfile(id)!;
    const sim = new RobotSim(profile);
    run(sim, "G28");
    expect(run(sim, "Position").replies.join()).toContain(home.toFixed(2).replace(/\.?0+$/, ""));
    const moved: Axis[] = ["x", "y", "z"];
    for (const z of from) {
      const start = { x: 0, y: 0, z, w: null, u: null, v: null };
      const wrong = points.filter(([x, y, to, ...ok]) => mayGo(profile, profile.workspace, start, { ...start, x, y, z: to }, moved) !== (ok[from.indexOf(z)] === 1));
      expect(wrong, `from Z${z}`).toEqual([]);
    }
    // Both answers are in the list, or it proves nothing.
    expect(new Set(points.map((p) => p[3])).size).toBe(2);
  });
});
