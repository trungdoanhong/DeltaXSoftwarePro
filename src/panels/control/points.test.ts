import { describe, expect, it } from "vitest";
import type { VarEntry, VarValue } from "../../api/types";
import { moveLine, nextPointName, pointFromPosition, taughtPoints } from "./points";

const entry = (name: string, value: VarValue): VarEntry => ({ name, value, persistent: true, updatedAt: 0 });
const point = (x: number, y: number, z: number): VarValue => ({ type: "point3", value: { x, y, z } });

describe("taught points", () => {
  it("lists only point3 variables, in natural order", () => {
    const vars = {
      P10: entry("P10", point(1, 2, 3)),
      P2: entry("P2", point(4, 5, 6)),
      Count: entry("Count", { type: "number", value: 3 }),
    };
    expect(taughtPoints(vars).map((p) => p.name)).toEqual(["P2", "P10"]);
  });

  it("suggests the first free name, ignoring case", () => {
    expect(nextPointName({})).toBe("P1");
    expect(nextPointName({ p1: entry("p1", point(0, 0, 0)), P2: entry("P2", { type: "null" }) })).toBe("P3");
  });

  it("stores the position rounded to 0.001 mm, and nothing while it is unknown", () => {
    expect(pointFromPosition({ x: 10.123456, y: -0.0000001, z: -238, w: null, u: null, v: null })).toEqual(point(10.123, 0, -238));
    expect(pointFromPosition(null)).toBeNull();
  });

  it("writes a move that reads the point when the program runs", () => {
    expect(moveLine("Pick.Above")).toBe("G01 X[#Pick.Above.X] Y[#Pick.Above.Y] Z[#Pick.Above.Z]");
  });
});
