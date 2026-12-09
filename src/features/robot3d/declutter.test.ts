import { describe, expect, it } from "vitest";
import { visibleLabels } from "./declutter";

describe("names of the taught points in 3D", () => {
  const box = (x: number, y: number) => ({ x, y, width: 40, height: 12 });

  it("shows names that have room and hides the ones that would print over them", () => {
    expect(visibleLabels([box(0, 0), box(10, 4), box(100, 0), box(0, 30)])).toEqual([true, false, true, true]);
  });

  it("hides a name whose point is behind the camera", () => {
    expect(visibleLabels([null, box(0, 0)])).toEqual([false, true]);
  });
});
