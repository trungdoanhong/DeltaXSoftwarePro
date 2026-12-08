import { describe, expect, it } from "vitest";
import type { FoundPart, VisionPart } from "../../api/types";
import { checkKey, kindFor, latestResult, newCheck, passCount, pngSize, showValue, toSamplePoint, unitOf } from "./checks";

const part = (checks: VisionPart["checks"] = []): VisionPart => ({
  id: 1,
  name: "Plate",
  color: "#22c55e",
  finder: { kind: "shape", minScore: 0.6 },
  shape: "any",
  width: 24,
  length: 40,
  tolerance: 0.25,
  sizeMm: null,
  enabled: true,
  checks,
});

const found = (over: Partial<FoundPart>): FoundPart => ({
  part: 1,
  name: "Plate",
  u: 0,
  v: 0,
  width: 1,
  length: 1,
  angle: 0,
  score: 1,
  unclear: null,
  x: null,
  y: null,
  widthMm: null,
  lengthMm: null,
  angleRobot: null,
  ...over,
});

describe("checks of a part", () => {
  it("names a value the way the core does", () => {
    expect(checkKey("Hole")).toBe("Hole");
    expect(checkKey(" hole size ")).toBe("hole_size");
    expect(checkKey("2nd-hole")).toBe("_2nd_hole");
  });

  it("makes a check from what was drawn, and refuses what is too small", () => {
    expect(kindFor("distance", { from: [10, 10], to: [11, 11] })).toBeNull();
    expect(kindFor("distance", { from: [10.04, 10], to: [40, 10] })).toEqual({ type: "distance", from: [10, 10], to: [40, 10] });
    expect(kindFor("circle", { from: [30, 30], to: [10, 12] })).toEqual({ type: "circle", area: { x: 10, y: 12, width: 20, height: 18 }, maxOffset: null });
    expect(kindFor("present", { from: [0, 0], to: [3, 30] })).toBeNull();
    expect(kindFor("compareAll", null)).toEqual({ type: "compare", area: null, threshold: 40 });
    expect(kindFor("width", null)).toEqual({ type: "width" });
  });

  it("numbers new checks and starts them with limits that need no calibration", () => {
    const first = newCheck(part(), { type: "present", area: { x: 0, y: 0, width: 8, height: 8 } }, false);
    expect(first).toMatchObject({ id: 1, name: "Present", min: 70, max: null, enabled: true });
    const second = newCheck(part([first]), { type: "present", area: { x: 0, y: 0, width: 8, height: 8 } }, false);
    expect(second).toMatchObject({ id: 2, name: "Present2" });
    expect(newCheck(part(), { type: "compare", area: null, threshold: 40 }, true).max).toBe(1);
    expect(newCheck(part(), { type: "compare", area: null, threshold: 40 }, false).max).toBe(16);
    expect(unitOf({ type: "width" }, true)).toBe("mm");
    expect(unitOf({ type: "compare", area: null, threshold: 40 }, false)).toBe("px2");
  });

  it("counts passed and failed parts, unclear ones aside, and reads the first result", () => {
    const result = { check: 1, name: "Hole", value: 8.01, unit: "mm" as const, fail: null };
    const list = [
      found({ pass: true, checks: [result] }),
      found({ pass: false, checks: [{ ...result, value: 6.5, fail: "low" }] }),
      found({ pass: false, unclear: "atEdge" }),
      found({ part: 2, pass: false }),
    ];
    expect(passCount(list, 1)).toEqual({ passed: 1, failed: 1 });
    expect(latestResult(list, 1, 1)?.value).toBe(8.01);
    expect(latestResult(list, 1, 9)).toBeNull();
    expect(showValue(8.0123, "mm")).toBe("8.012 mm");
    expect(showValue(39.987, "mm")).toBe("39.99 mm");
    expect(showValue(99.6, "percent")).toBe("100 %");
    expect(showValue(null, "mm")).toBe("—");
  });

  it("finds the sample pixel under the pointer and reads a PNG's size", () => {
    const rect = { left: 100, top: 50, width: 200, height: 100 } as DOMRect;
    expect(toSamplePoint(150, 75, rect, { width: 100, height: 50 })).toEqual([25, 12.5]);
    expect(toSamplePoint(0, 0, rect, { width: 100, height: 50 })).toEqual([0, 0]);
    // A 3 × 2 PNG header.
    const png = btoa(String.fromCharCode(0x89, 0x50, 0x4e, 0x47, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 3, 0, 0, 0, 2, 8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0));
    expect(pngSize(png)).toEqual({ width: 3, height: 2 });
    expect(pngSize("")).toBeNull();
    expect(pngSize(btoa("not a picture at all, not at all, no"))).toBeNull();
  });
});
