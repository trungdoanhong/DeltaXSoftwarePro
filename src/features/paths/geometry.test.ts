import { describe, expect, it } from "vitest";
import {
  IDENTITY,
  apply,
  arcSegs,
  arcStart,
  boundsOf,
  flatten,
  multiply,
  naturalSize,
  orderStrokes,
  placeDrawing,
  simplify,
  strokeLength,
  type Drawing,
  type Pt,
  type Subpath,
} from "./geometry";

const circle = (r: number): Subpath => ({ start: arcStart(0, 0, r, r, 0), segs: arcSegs(0, 0, r, r, 0, 2 * Math.PI), closed: true });
const square = (size: number): Subpath => ({
  start: [0, 0],
  segs: [{ to: [size, 0] }, { to: [size, size] }, { to: [0, size] }],
  closed: true,
});

describe("transforms", () => {
  it("apply the inner one first", () => {
    const move: [number, number, number, number, number, number] = [1, 0, 0, 1, 10, 0];
    const double: [number, number, number, number, number, number] = [2, 0, 0, 2, 0, 0];
    expect(apply(multiply(move, double), [1, 1])).toEqual([12, 2]);
    expect(apply(multiply(double, move), [1, 1])).toEqual([22, 2]);
    expect(apply(multiply(IDENTITY, move), [1, 1])).toEqual([11, 1]);
  });
});

describe("curves", () => {
  it("a circle cut into moves stays within the tolerance", () => {
    for (const tolerance of [1, 0.2, 0.02]) {
      const points = flatten(circle(40), tolerance);
      expect(points[0]).toEqual(points[points.length - 1]);
      for (let i = 1; i < points.length; i++) {
        const [ax, ay] = points[i - 1];
        const [bx, by] = points[i];
        // Corners lie on the circle, the middle of each move is the farthest from it.
        expect(Math.abs(Math.hypot(bx, by) - 40)).toBeLessThan(0.02);
        expect(40 - Math.hypot((ax + bx) / 2, (ay + by) / 2)).toBeLessThan(tolerance);
      }
    }
    expect(flatten(circle(40), 0.02).length).toBeGreaterThan(flatten(circle(40), 1).length);
  });

  it("an arc turns from +X towards +Y for a positive sweep", () => {
    const segs = arcSegs(0, 0, 10, 10, 0, Math.PI / 2);
    expect(segs).toHaveLength(1);
    const end = segs[0].to;
    expect(end[0]).toBeCloseTo(0, 9);
    expect(end[1]).toBeCloseTo(10, 9);
    expect(arcSegs(0, 0, 10, 10, 0, 2 * Math.PI)).toHaveLength(4);
  });

  it("straight runs lose the points they do not need", () => {
    const line: Pt[] = [
      [0, 0],
      [1, 0.01],
      [2, -0.01],
      [3, 0],
      [3, 5],
    ];
    expect(simplify(line, 0.05)).toEqual([
      [0, 0],
      [3, 0],
      [3, 5],
    ]);
    expect(simplify(line, 0.001)).toHaveLength(5);
  });
});

describe("strokes", () => {
  it("are drawn nearest first, an open one from its nearer end", () => {
    const far: Pt[] = [
      [100, 0],
      [110, 0],
    ];
    const near: Pt[] = [
      [20, 0],
      [5, 0],
    ];
    const ordered = orderStrokes([far, near], [0, 0]);
    expect(ordered[0]).toEqual([
      [5, 0],
      [20, 0],
    ]);
    expect(ordered[1]).toEqual(far);
    expect(strokeLength(ordered[0])).toBe(15);
  });
});

describe("placing a drawing", () => {
  const drawing: Drawing = { paths: [square(10)], unitMm: 2, yDown: true, skipped: {} };

  it("knows its size in millimetres", () => {
    expect(naturalSize(drawing)).toEqual({ width: 20, height: 20 });
    expect(naturalSize({ ...drawing, paths: [] })).toBeNull();
  });

  it("resizes to the width, centres, and turns the picture the right way up", () => {
    const strokes = placeDrawing(drawing, { width: 40, centerX: 100, centerY: -50, rotation: 0, detail: 0.1 });
    expect(strokes).toHaveLength(1);
    expect(boundsOf(strokes)).toEqual({ minX: 80, minY: -70, maxX: 120, maxY: -30 });
    // The file's first corner is its top left: on the table that is the far left corner.
    expect(strokes[0]).toContainEqual([80, -30]);
    expect(strokes[0][0]).toEqual(strokes[0][strokes[0].length - 1]);
  });

  it("turns counter-clockwise seen from above", () => {
    const line: Drawing = { paths: [{ start: [0, 0], segs: [{ to: [10, 0] }], closed: false }], unitMm: 1, yDown: false, skipped: {} };
    const [stroke] = placeDrawing(line, { width: 10, centerX: 0, centerY: 0, rotation: 90, detail: 0.1 });
    expect(stroke.map(([x, y]) => [Math.abs(x), y]).sort((a, b) => a[1] - b[1])).toEqual([
      [0, -5],
      [0, 5],
    ]);
  });

  it("gives round numbers and no doubled points", () => {
    const strokes = placeDrawing({ paths: [circle(7)], unitMm: 1, yDown: false, skipped: {} }, { width: 33.333, centerX: 1, centerY: 2, rotation: 17, detail: 0.2 });
    for (const [x, y] of strokes[0]) {
      expect(Math.round(x * 100) / 100).toBe(x);
      expect(Math.round(y * 100) / 100).toBe(y);
    }
    for (let i = 1; i < strokes[0].length; i++) expect(strokes[0][i]).not.toEqual(strokes[0][i - 1]);
  });
});
