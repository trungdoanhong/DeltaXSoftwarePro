import { describe, expect, it } from "vitest";
import type { DeviceOptions } from "../../types";
import { flangeAt, tipAt, toolStep } from "./armTool";

const down = { x: 0, y: 740, z: 660, w: 180, u: 0, v: 0 };

describe("a step in an arm's tool frame", () => {
  it("goes along the tool's own axes", () => {
    // Turned over, the tool's Z points down and its Y against the robot's.
    expect(toolStep(down, "z", 10)).toMatchObject({ x: 0, y: 740, z: 650 });
    expect(toolStep(down, "y", 5)).toMatchObject({ x: 0, y: 735, z: 660 });
    expect(toolStep(down, "x", 5)).toMatchObject({ x: 5, y: 740, z: 660 });
  });

  it("turns about the tool's axes and keeps the tip where it is", () => {
    const turned = toolStep(down, "v", 10)!;
    expect(turned).toMatchObject({ x: 0, y: 740, z: 660, w: 180, u: 0, v: -10 });
    const options = { toolLength: 100, toolOffset: [40, 0] } as unknown as DeviceOptions;
    const flange = flangeAt(turned, options);
    expect(tipAt(flange, options)).toMatchObject({ x: 0, y: 740, z: 660 });
  });

  it("needs the tool's turn", () => {
    expect(toolStep({ ...down, w: null }, "z", 1)).toBeNull();
  });
});
