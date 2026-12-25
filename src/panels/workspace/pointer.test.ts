import { describe, expect, it } from "vitest";
import type { Workspace } from "../../api/types";
import { sideBox, topBox } from "../../api/geometry";
import { nudgeZ, reachable, snapPointer, targetFrom, targetLine, travel, type SnapOptions } from "./pointer";

// Delta X 2: radius 160, Z −450 … −235.
const ws: Workspace = { radius: 160, zMin: -450, zMax: -235, w: null, u: null, v: null };
const top = topBox(ws, 348); // 1 mm = 1 drawing unit, centre at 174
const side = sideBox(ws, 348);
const P1 = { name: "P1", point: { x: 50, y: 40, z: -300 }, taughtBy: null };

const opts = (extra: Partial<SnapOptions> = {}): SnapOptions => ({
  view: "top",
  box: top,
  points: [P1],
  step: 5,
  lockAxis: false,
  free: false,
  from: { x: 0, y: 0, z: -280 },
  ...extra,
});

describe("the boxes turn drawing points back into millimetres", () => {
  it("top and side views", () => {
    const [px, py] = top.at(37.5, -12.25);
    expect(top.from(px, py)).toEqual([37.5, -12.25]);
    const [sx, sy] = side.at(-80, -400);
    const [x, z] = side.from(sx, sy);
    expect(x).toBeCloseTo(-80, 9);
    expect(z).toBeCloseTo(-400, 9);
  });

  it("also when the views are widened to hold what lies around the robot", () => {
    // A camera 400 mm upstream: the drawing runs from X −400 to the reach, Y as before.
    const extent = { minX: -400, maxX: 160, minY: -160, maxY: 160 };
    const wideTop = topBox(ws, 348, extent);
    const wideSide = sideBox(ws, 348, extent);
    expect(wideTop.scale).toBeCloseTo(320 / 560, 9);
    expect(wideTop.height).toBe(Math.round(320 * wideTop.scale + 28));
    const [px, py] = wideTop.at(-250, 75);
    const [x, y] = wideTop.from(px, py);
    expect(x).toBeCloseTo(-250, 9);
    expect(y).toBeCloseTo(75, 9);
    // The side view keeps X under the same X of the top view.
    expect(wideSide.at(-250, -300)[0]).toBeCloseTo(px, 9);
    const [sx, sz] = wideSide.from(...wideSide.at(120, -400));
    expect(sx).toBeCloseTo(120, 9);
    expect(sz).toBeCloseTo(-400, 9);
  });
});

describe("snapPointer", () => {
  it("rounds a free position to the jog step", () => {
    const [px, py] = top.at(42.4, -31.6);
    expect(snapPointer(px, py, opts())).toEqual({ h: 40, v: -30, point: null });
    expect(snapPointer(px, py, opts({ step: 0.1 }))).toEqual({ h: 42.4, v: -31.6, point: null });
  });

  it("snaps to a taught point and to the centre nearby, unless Alt", () => {
    const [px, py] = top.at(53, 37);
    expect(snapPointer(px, py, opts())).toEqual({ h: 50, v: 40, point: "P1" });
    expect(snapPointer(px, py, opts({ free: true })).point).toBeNull();
    const [cx, cy] = top.at(3, -2);
    expect(snapPointer(cx, cy, opts({ step: 1 }))).toEqual({ h: 0, v: 0, point: null });
    // In the side view the point is matched by X and Z.
    const [sx, sy] = side.at(51, -302);
    expect(snapPointer(sx, sy, opts({ view: "side", box: side }))).toEqual({ h: 50, v: -300, point: "P1" });
  });

  it("keeps one axis with Shift", () => {
    const [px, py] = top.at(80, 12);
    expect(snapPointer(px, py, opts({ lockAxis: true }))).toEqual({ h: 80, v: 0, point: null });
    const [qx, qy] = top.at(-10, -90);
    expect(snapPointer(qx, qy, opts({ lockAxis: true }))).toEqual({ h: 0, v: -90, point: null });
  });
});

describe("targets", () => {
  const robot = { x: 10, y: 20, z: -280 };

  it("keep the axis the view does not show", () => {
    expect(targetFrom("top", 40, -30, robot, null)).toEqual({ x: 40, y: -30, z: -280, point: null });
    expect(targetFrom("side", 40, -320, robot, null)).toEqual({ x: 40, y: 20, z: -320, point: null });
  });

  it("move Z a step with the wheel", () => {
    const target = targetFrom("top", 40, -30, robot, "P1");
    expect(nudgeZ(target, -1, 5)).toEqual({ x: 40, y: -30, z: -285, point: null });
    expect(nudgeZ(target, 120, 0.1).z).toBe(-279.9);
  });

  it("tell the distance, the time at the capped speed and the reach", () => {
    const to = { x: 40, y: 60, z: -280 };
    expect(travel(robot, to, 800, 50)).toEqual({ mm: 50, s: 1 });
    expect(travel(robot, to, 25, null)).toEqual({ mm: 50, s: 2 });
    expect(travel(null, to, 25, null)).toBeNull();
    expect(reachable(ws, to)).toBe(true);
    expect(reachable(ws, { x: 150, y: 60, z: -280 })).toBe(false);
    expect(reachable(ws, { x: 0, y: 0, z: -230 })).toBe(false);
  });

  it("write a program line", () => {
    expect(targetLine({ x: 40, y: -30.25, z: -280 })).toBe("G01 X40 Y-30.25 Z-280");
  });
});
