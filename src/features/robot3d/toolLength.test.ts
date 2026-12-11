import { describe, expect, it } from "vitest";
import { armTool, armToolSet } from "./toolLength";

describe("an arm's tool as drawn", () => {
  it("is drawn as set, even with no kind of tool chosen", () => {
    expect(armToolSet(null, null)).toBe(false);
    expect(armToolSet(100, null)).toBe(true);
    expect(armToolSet(null, [0, 30])).toBe(true);
    expect(armTool(null, 100, null)).toEqual({ kind: "custom", length: 100 });
    expect(armTool("none", 100, null)).toEqual({ kind: "custom", length: 100 });
    expect(armTool("gripper", 120, [40, 0])).toEqual({ kind: "gripper", length: 120 });
    // Only off the axis: the tip is in the flange's plane.
    expect(armTool("vacuum", null, [40, 0])).toEqual({ kind: "vacuum", length: 0 });
  });

  it("is a usual one of its kind while none is set", () => {
    expect(armTool("vacuum", null, null)).toEqual({ kind: "vacuum", length: 48 });
    expect(armTool(null, null, null)).toEqual({ kind: null, length: 0 });
  });
});
