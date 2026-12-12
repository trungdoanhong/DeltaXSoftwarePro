import { describe, expect, it } from "vitest";
import type { DeviceOptions, DeviceState } from "../../types";
import { keepOutProblem, stateWithTip, tipAfter } from "./keepOut";

const at = (x: number, y: number, z: number, absolute = true) =>
  ({ robot: { position: { x, y, z }, positionTrusted: true, absolute } }) as unknown as DeviceState;

const options = {
  tableZ: 300,
  keepOut: [{ name: "Feeder", xMin: -50, xMax: 50, yMin: 600, yMax: 700, topZ: 400 }],
} as unknown as DeviceOptions;

describe("the mock's table and keep-out boxes", () => {
  it("refuses a move into them as the core does", () => {
    expect(keepOutProblem("G01 Z299.5", at(0, 740, 760), options)).toBeNull();
    expect(keepOutProblem("G01 Z298", at(0, 740, 760), options)).toMatch(/below the table/);
    expect(keepOutProblem("G01 Y650", at(0, 740, 350), options)).toMatch(/"Feeder"/);
    expect(keepOutProblem("G01 Y650", at(0, 740, 450), options)).toBeNull();
    expect(keepOutProblem("G91 Z-1", at(0, 740, 350), options)).toBeNull();
    expect(keepOutProblem("G1 Z-70", at(0, 740, 350, false), options)).toMatch(/below the table/);
    expect(keepOutProblem("M03", at(0, 740, 350), options)).toBeNull();
  });

  it("lets a tool found inside go out or up, not deeper", () => {
    expect(keepOutProblem("G01 Z360", at(0, 650, 350), options)).toBeNull();
    expect(keepOutProblem("G01 Z340", at(0, 650, 350), options)).toMatch(/"Feeder"/);
    expect(keepOutProblem("G01 Y800", at(0, 650, 350), options)).toBeNull();
  });

  it("checks an arc along its circle", () => {
    const post = { keepOut: [{ name: "Post", xMin: 95, xMax: 105, yMin: 840, yMax: 860, topZ: 400 }] } as DeviceOptions;
    expect(keepOutProblem("G02 X0 Y850 I50 J0", at(0, 850, 360), post)).toMatch(/"Post"/);
    expect(keepOutProblem("G01 X0 Y860", at(0, 850, 360), post)).toBeNull();
  });
});

describe("a line queued behind others", () => {
  it("starts where they leave the tip", () => {
    const moving = at(0, 900, 500);
    const end = tipAfter("G01 Y650", moving)!;
    expect(end).toEqual({ x: 0, y: 650, z: 500 });
    // From where the robot is now, going down misses the box; from where it will be, it does not.
    expect(keepOutProblem("G01 Z350", moving, options)).toBeNull();
    expect(keepOutProblem("G01 Z350", stateWithTip(moving, end), options)).toMatch(/"Feeder"/);
    expect(tipAfter("M03", moving)).toBeNull();
  });
});
