import { describe, expect, it } from "vitest";
import { elbotPose } from "./elbotArm";

describe("the mock Elbot", () => {
  it("is at its home pose with every joint at 0°", () => {
    expect(elbotPose([0, 0, 0, 0, 0, 0])).toEqual({ x: 0, y: 855, z: 875, w: -90, u: 0, v: 0 });
  });

  it("turns the whole arm about Z with joint 1", () => {
    const p = elbotPose([90, 0, 0, 0, 0, 0]);
    expect(p.x).toBeCloseTo(-855, 3);
    expect(p.y).toBeCloseTo(0, 3);
    expect(p.z).toBeCloseTo(875, 3);
  });
});
