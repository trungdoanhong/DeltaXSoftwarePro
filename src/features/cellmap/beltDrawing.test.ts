import { describe, expect, it } from "vitest";
import { beltAt, beltGrips, drawnWith, gripLimited } from "./beltDrawing";
import type { CellBelt } from "./model";

/** A belt that runs along +Y, 100 mm wide, seen from a robot 50 mm up its way. */
const belt: CellBelt = {
  job: "Job 1",
  list: "Parts",
  camera: true,
  direction: [0, 1],
  speed: 30,
  band: [[50, -300], [50, 200], [-50, 200], [-50, -300]],
  widthSet: false,
  origin: [0, 50],
};
const box = (b: CellBelt) => {
  const [x, y] = [b.band.map((p) => p[0]), b.band.map((p) => p[1])];
  return [Math.min(...x), Math.max(...x), Math.min(...y), Math.max(...y)];
};

describe("where a belt is drawn", () => {
  it("keeps the other numbers, and is nothing when nothing is set", () => {
    expect(drawnWith(null, { shift: 5 })).toEqual({ shift: 5, from: null, to: null });
    expect(drawnWith({ shift: 5, from: -100 }, { to: 300 })).toEqual({ shift: 5, from: -100, to: 300 });
    expect(drawnWith({ shift: 5 }, { shift: 0 })).toBeNull();
  });

  it("says where each grip is, from the job's robot", () => {
    const grips = Object.fromEntries(beltGrips(belt).map((g) => [g.grip, g]));
    expect(grips.from.value).toBe(-350);
    expect(grips.to.value).toBe(150);
    expect(grips.to.at[1]).toBe(200);
    // To the left of a belt that runs along +Y is -X.
    expect(grips.shift.way[0]).toBe(-1);
  });

  it("moves the strip sideways or one of its ends", () => {
    const moved = beltAt(belt, "shift", 20);
    expect(box(moved)).toEqual([-70, 30, -300, 200]);
    // From where it is drawn now, not once more.
    expect(box(beltAt(moved, "shift", 25))).toEqual([-75, 25, -300, 200]);
    expect(box(beltAt(belt, "from", -200))).toEqual([-50, 50, -150, 200]);
    expect(beltAt(belt, "to", 400).drawn).toEqual({ shift: 0, from: null, to: 400 });
  });

  it("never lets an end pass the other", () => {
    expect(gripLimited(belt, "from", 500)).toBe(50);
    expect(gripLimited(belt, "to", -900)).toBe(-250);
    expect(gripLimited(belt, "shift", -9000)).toBe(-3000);
  });
});
