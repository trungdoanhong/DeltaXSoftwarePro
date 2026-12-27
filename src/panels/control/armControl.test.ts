import { describe, expect, it } from "vitest";
import type { RobotState } from "../../api/types";
import { armWarning, driveStatus, nearLimit, refusedMove, teachingSource } from "./armControl";

describe("arm controls", () => {
  const point = { x: 1, y: 2, z: 3, w: 180, u: 0, v: -10 };
  const points = [{ name: "P1", point, taughtBy: null }, { name: "P2", point: { ...point, x: 5 }, taughtBy: null }];

  it("keeps all six base coordinates in travel order including a return", () => {
    const first = "G01 X1 Y2 Z3 W180 U0 V-10 F50";
    const second = "G01 X5 Y2 Z3 W180 U0 V-10 F50";
    expect(teachingSource(points, ["P2", "P1", "P2"], 50))
      .toBe(["G90", "useFrame()", second, first, second, ""].join("\n"));
  });

  it("refuses incomplete paths instead of skipping a move", () => {
    expect(teachingSource(points, ["P1", "deleted", "P2"], 50)).toBeNull();
    expect(teachingSource([{ name: "A", point: { x: 0, y: 0, z: 0 }, taughtBy: null }], ["A"], 50)).toBeNull();
    for (const feed of [NaN, 0, -5, 301]) expect(teachingSource(points, ["P1"], feed)).toBeNull();
    expect(teachingSource([{ name: "B", point: { ...point, v: NaN }, taughtBy: null }], ["B"], 50)).toBeNull();
  });

  it("distinguishes a missing sample, a disabled drive and a fault", () => {
    expect([null, 0x1640, 0x1637, 0x163f].map(driveStatus)).toEqual(["unknown", "inactive", "enabled", "fault"]);
    const limit = { min: -85, max: 135 };
    expect([undefined, -74, -73, 0, 123, 124].map(q => nearLimit(limit, q)))
      .toEqual([false, true, false, false, false, true]);
  });

  it("sends a refused move to the ready pose only when the straight wrist is why", () => {
    const refused = { code: "outOfWorkspace", message: "" };
    const at = (j5: number) => ({ joints: [0, 0, 0, 0, j5, 0] });
    expect(refusedMove(refused, at(0))).toBe("control.ready.straight");
    expect(refusedMove(refused, at(-6))).toBe("control.ready.straight");
    expect(refusedMove(refused, at(-90))).toBeNull();
    expect(refusedMove(refused, { joints: null })).toBeNull();
    expect(refusedMove(refused, { joints: [0, 0, 0] })).toBeNull();
    expect(refusedMove({ code: "timeout", message: "" }, at(0))).toBeNull();
  });

  it("does not infer a trustworthy reference from Home alone", () => {
    const robot = { homed: "homed", positionTrusted: false } as RobotState;
    expect(armWarning(robot)).toBe("unverified");
    expect(armWarning({ ...robot, positionTrusted: true })).toBeNull();
    expect(armWarning({ ...robot, stopped: true, drives: { fault: "drive", estopPressed: true, motionStop: true } }))
      .toBe("estop");
  });
});
