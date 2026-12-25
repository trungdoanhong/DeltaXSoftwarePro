import { describe, expect, it } from "vitest";
import type { VarEntry, VarValue } from "../../api/types";
import { moveLine, movablePoints, nextPointName, pointFor, pointForTool, pointFromPosition, pointTarget, taughtPoints, toolTipOf } from "./points";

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

  it("keeps the tool's turn on an arm, and only there", () => {
    const pose = { x: 0, y: 700, z: 400, w: 180, u: -0.0000001, v: 90 };
    expect(pointFromPosition(pose, true)).toEqual({ type: "point3", value: { x: 0, y: 700, z: 400, w: 180, u: 0, v: 90 } });
    expect(pointFromPosition(pose)).toEqual(point(0, 700, 400));
    // An arm that has not reported its turn: the point keeps what is known.
    expect(pointFromPosition({ ...pose, w: null }, true)).toEqual(point(0, 700, 400));
    const taught = { x: 0, y: 700, z: 400, w: 180, u: 0, v: 90 };
    expect(moveLine("P1", taught)).toBe("G01 X[#P1.X] Y[#P1.Y] Z[#P1.Z] W[#P1.W] U[#P1.U] V[#P1.V]");
    expect(moveLine("P1", { x: 1, y: 2, z: 3 })).toBe("G01 X[#P1.X] Y[#P1.Y] Z[#P1.Z]");
    expect(pointTarget(taught)).toEqual(taught);
    expect(pointTarget({ x: 1, y: 2, z: 3, w: 4 })).toEqual({ x: 1, y: 2, z: 3 });
  });
});

describe("an arm's points and its tool", () => {
  it("is not set until a length or an offset is", () => {
    expect(toolTipOf(null, null)).toBeNull();
    expect(toolTipOf(0, [0, 0])).toBeNull();
    expect(toolTipOf(100, null)).toEqual([0, 0, 100]);
    expect(toolTipOf(null, [20, -5])).toEqual([20, -5, 0]);
  });

  it("moves a point so the arm still goes where it went", () => {
    // Tool straight down (W180): a 100 mm tool's tip is 100 below the flange.
    const flange = { x: 10, y: 600, z: 400, w: 180, u: 0, v: 0 };
    expect(pointForTool(flange, null, [0, 0, 100])).toEqual({ ...flange, z: 300 });
    // Back again, and a 40 mm offset turned with the tool about Z.
    expect(pointForTool({ ...flange, z: 300 }, [0, 0, 100], null)).toEqual(flange);
    const turned = { ...flange, v: 90 };
    expect(pointForTool(turned, null, [40, 0, 0])).toEqual({ ...turned, y: 640 });
    // A point without a turn cannot be moved.
    expect(pointForTool({ x: 0, y: 0, z: -300 }, null, [0, 0, 100])).toBeNull();
  });
});

describe("whose point it is", () => {
  it("lets a robot go to its own points, asks for unknown ones and refuses another robot's", () => {
    const both = ["robot0", "robot1"];
    expect(pointFor("robot0", "robot0", both)).toBe("own");
    expect(pointFor("robot0", "robot1", both)).toBe("other");
    expect(pointFor(null, "robot1", both)).toBe("ask");
    // The robot that taught it is gone from the project.
    expect(pointFor("robot7", "robot1", both)).toBe("ask");
    // One robot: nothing to mix up.
    expect(pointFor(null, "robot0", ["robot0"])).toBe("own");
    expect(pointFor("robot7", "robot0", ["robot0"])).toBe("own");
  });

  it("moves only the arm's own points with its tool", () => {
    const at = { x: 0, y: 600, z: 400, w: 180, u: 0, v: 0 };
    const points = [
      { name: "A", point: at, taughtBy: "robot0" },
      { name: "B", point: at, taughtBy: "robot1" },
      { name: "C", point: at, taughtBy: null },
      { name: "Delta", point: { x: 0, y: 0, z: -300 }, taughtBy: null },
    ];
    const names = (arms: string[]) => {
      const { mine, left } = movablePoints(points, "robot0", arms, null, [0, 0, 100]);
      return [mine.map((p) => p.name).join(), left];
    };
    expect(names(["robot0", "robot1"])).toEqual(["A", 2]);
    // The only arm: what an arm that is gone taught, and what nobody knows, goes with it.
    expect(names(["robot0"])).toEqual(["A,B,C", 0]);
  });
});
