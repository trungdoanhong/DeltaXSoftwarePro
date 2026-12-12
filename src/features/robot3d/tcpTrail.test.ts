import { describe, expect, it } from "vitest";
import { between, quatOf, TcpTrail, turn, type Vec3 } from "./tcpTrail";

/** R = Rz(v) · Ry(u) · Rx(w) applied to `t`, as the robot turns its tool. */
function byMatrix(w: number, u: number, v: number, t: Vec3): Vec3 {
  const rad = Math.PI / 180;
  const [sw, cw] = [Math.sin(w * rad), Math.cos(w * rad)];
  const [su, cu] = [Math.sin(u * rad), Math.cos(u * rad)];
  const [sv, cv] = [Math.sin(v * rad), Math.cos(v * rad)];
  const r = [
    [cv * cu, cv * su * sw - sv * cw, cv * su * cw + sv * sw],
    [sv * cu, sv * su * sw + cv * cw, sv * su * cw - cv * sw],
    [-su, cu * sw, cu * cw],
  ];
  return r.map((row) => row[0] * t[0] + row[1] * t[1] + row[2] * t[2]) as Vec3;
}

const close = (a: Vec3, b: Vec3) => a.forEach((v, i) => expect(v).toBeCloseTo(b[i], 6));

describe("the tool tip's trail", () => {
  it("turns the tool as the robot does", () => {
    for (const [w, u, v] of [
      [180, 0, 0],
      [180, 0, 90],
      [150, 20, -35],
      [-90, 45, 170],
    ]) {
      close(turn(quatOf(w, u, v), [40, -10, 150]), byMatrix(w, u, v, [40, -10, 150]));
    }
  });

  it("swings the tip of a tool off the axis while the tool turns", () => {
    // Tool straight down, tip 40 mm off the flange's axis; the tip turns about Z where it is.
    const a = { x: 40, y: 600, z: 300, w: 180, u: 0, v: 0 };
    const b = { ...a, v: 90 };
    const fill = between(a, b, [40, 0, 150]);
    close(fill[fill.length - 1], [40, 600, 300]);
    // The flange runs straight from (0, 600) to (40, 560): half way the tip is off its place.
    const away = Math.max(...fill.map((p) => Math.hypot(p[0] - 40, p[1] - 600)));
    expect(away).toBeGreaterThan(5);
    // A tool on the axis stays where it is.
    const onAxis = between(a, b, [0, 0, 150]);
    onAxis.forEach((p) => close(p, [40, 600, 300]));
  });

  it("joins straight moves, skips repeats and starts a new piece after a break", () => {
    const trail = new TcpTrail();
    expect(trail.add({ x: 0, y: 0, z: 0 }, null)).toBe(true);
    expect(trail.add({ x: 0, y: 0, z: 0 }, null)).toBe(false);
    trail.add({ x: 100, y: 0, z: 0 }, null);
    expect(trail.points[trail.points.length - 1]).toEqual([100, 0, 0]);
    trail.break();
    trail.add({ x: 0, y: 50, z: 0 }, null);
    expect(trail.points.slice(-2)).toEqual([null, [0, 50, 0]]);
    trail.clear();
    expect(trail.points).toEqual([]);
  });
});
