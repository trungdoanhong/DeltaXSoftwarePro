import { describe, expect, it } from "vitest";
import { phoneTarget, teachesMore, turnFrom, turnSheet, type M3 } from "./motion";

const I: M3 = [
  [1, 0, 0],
  [0, 1, 0],
  [0, 0, 1],
];
/** Axes turned by `deg` about the sheet's Z. */
function aboutZ(deg: number): M3 {
  const a = (deg * Math.PI) / 180;
  const c = Math.cos(a);
  const s = Math.sin(a);
  // Rows are the axes in the sheet's frame: each turned about Z.
  return [
    [c, s, 0],
    [-s, c, 0],
    [0, 0, 1],
  ];
}

describe("phone motion", () => {
  it("moves the tip by the phone's move, scaled", () => {
    const base = { x: 0, y: 600, z: 300 };
    expect(phoneTarget(base, [10, 10, 100], [110, 10, 100], 1, 0).target).toEqual({ x: 100, y: 600, z: 300 });
    expect(phoneTarget(base, [10, 10, 100], [110, 10, 100], 0.5, 0).target).toEqual({ x: 50, y: 600, z: 300 });
    expect(phoneTarget(base, [0, 0, 0], [0, 0, 40], 0.25, 0).target).toEqual({ x: 0, y: 600, z: 310 });
  });

  it("turns the move with the sheet", () => {
    expect(turnSheet([1, 0, 0], 90)).toEqual([-0, 1, 0]);
    expect(turnSheet([1, 2, 3], 180)).toEqual([-1, -2, 3]);
    expect(turnSheet([1, 0, 0], 270)).toEqual([0, -1, 0]);
  });

  it("keeps the tip within the box and says so", () => {
    const out = phoneTarget({ x: 0, y: 0, z: 0 }, [0, 0, 0], [400, -20, -500], 1, 0);
    expect(out.target).toEqual({ x: 150, y: -20, z: -150 });
    expect(out.held).toBe(true);
    expect(phoneTarget({ x: 0, y: 0, z: 0 }, [0, 0, 0], [100, 0, 0], 1, 0).held).toBe(false);
  });

  it("measures the turn from the zero", () => {
    expect(turnFrom(I, I)).toEqual([0, 0, 0]);
    const t = turnFrom(I, aboutZ(30));
    expect(t[0]).toBeCloseTo(0);
    expect(t[1]).toBeCloseTo(0);
    expect(Math.abs(t[2])).toBeCloseTo(30);
  });

  it("keeps teaching pictures only from new sides", () => {
    const kept = [{ position: [0, 0, 300] as [number, number, number], rotation: I }];
    expect(teachesMore(kept, { position: [10, 0, 300], rotation: I })).toBe(false);
    expect(teachesMore(kept, { position: [100, 0, 300], rotation: I })).toBe(true);
    const tilted: M3 = [
      [1, 0, 0],
      [0, Math.cos(0.3), Math.sin(0.3)],
      [0, -Math.sin(0.3), Math.cos(0.3)],
    ];
    expect(teachesMore(kept, { position: [0, 0, 300], rotation: tilted })).toBe(true);
  });
});
