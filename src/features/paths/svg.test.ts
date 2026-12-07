import { describe, expect, it } from "vitest";
import { boundsOf, flatten } from "./geometry";
import { lengthMm, parsePathData, parseSvg, parseTransform } from "./svg";

const points = (d: string) => parsePathData(d).map((p) => flatten(p, 0.01));
const close = (a: number[], b: number[]) => a.every((v, i) => Math.abs(v - b[i]) < 1e-6);

describe("lengths", () => {
  it("are read in millimetres", () => {
    expect(lengthMm("210mm")).toBe(210);
    expect(lengthMm("2.5cm")).toBe(25);
    expect(lengthMm("1in")).toBeCloseTo(25.4);
    expect(lengthMm("96")).toBeCloseTo(25.4);
    expect(lengthMm("96px")).toBeCloseTo(25.4);
    expect(lengthMm("100%")).toBeNull();
    expect(lengthMm(undefined)).toBeNull();
  });
});

describe("transform attribute", () => {
  it("applies its parts from right to left", () => {
    const m = parseTransform("translate(10 20) scale(2)");
    expect([m[0] * 1 + m[4], m[3] * 1 + m[5]]).toEqual([12, 22]);
  });
  it("turns around a point", () => {
    const [a, b, c, d, e, f] = parseTransform("rotate(90, 10, 10)");
    expect(close([a * 20 + c * 10 + e, b * 20 + d * 10 + f], [10, 20])).toBe(true);
  });
});

describe("path data", () => {
  it("reads lines, relative moves and repeated numbers", () => {
    expect(points("M10 10 L20 10 l0 5 h-10 V10 z")).toEqual([
      [
        [10, 10],
        [20, 10],
        [20, 15],
        [10, 15],
        [10, 10],
      ],
    ]);
    // More pairs after M are lines; numbers may touch each other; half a pair is dropped.
    expect(points("M0,0 10,0 10-5.5.5")).toEqual([
      [
        [0, 0],
        [10, 0],
        [10, -5.5],
      ],
    ]);
  });

  it("starts a new subpath after Z from the old start", () => {
    const paths = parsePathData("M5 5 h10 v10 z l-5 0");
    expect(paths).toHaveLength(2);
    expect(paths[0].closed).toBe(true);
    expect(paths[1].start).toEqual([5, 5]);
    expect(paths[1].segs[0].to).toEqual([0, 5]);
  });

  it("reads curves, smooth curves and quadratic curves", () => {
    const [path] = parsePathData("M0 0 C10 0 10 10 20 10 S30 20 40 10 Q50 0 60 10 T80 10");
    expect(path.segs).toHaveLength(4);
    const smooth = path.segs[1];
    // S mirrors the last control point through the current point.
    expect("c1" in smooth && smooth.c1).toEqual([30, 10]);
    const last = path.segs[3];
    // T mirrors the quadratic control point: (50,0) through (60,10) is (70,20).
    expect("c1" in last && close(last.c1, [60 + (2 / 3) * 10, 10 + (2 / 3) * 10])).toBe(true);
    expect(last.to).toEqual([80, 10]);
  });

  it("reads arcs, also with flags written without spaces", () => {
    for (const d of ["M0 0 A10 10 0 0 1 20 0", "M0 0a10 10 0 0120 0"]) {
      const [stroke] = points(d);
      expect(stroke[0]).toEqual([0, 0]);
      expect(stroke[stroke.length - 1]).toEqual([20, 0]);
      for (const [x, y] of stroke) expect(Math.abs(Math.hypot(x - 10, y) - 10)).toBeLessThan(0.02);
      // Sweep 1 in SVG (Y down) goes through negative Y.
      expect(Math.min(...stroke.map((p) => p[1]))).toBeLessThan(-9.9);
    }
    const big = points("M0 0 A10 10 0 1 0 10 10")[0];
    const b = boundsOf([big])!;
    expect(b.maxX - b.minX).toBeGreaterThan(19.9);
  });

  it("grows radii that are too small to reach", () => {
    const [stroke] = points("M0 0 A1 1 0 0 1 20 0");
    for (const [x, y] of stroke) expect(Math.abs(Math.hypot(x - 10, y) - 10)).toBeLessThan(0.02);
  });

  it("keeps what it could read when the rest is broken", () => {
    expect(points("M0 0 L10 0 L oops")).toEqual([
      [
        [0, 0],
        [10, 0],
      ],
    ]);
    expect(parsePathData("")).toEqual([]);
  });
});

describe("svg files", () => {
  it("reads shapes with the transforms of their groups", () => {
    const drawing = parseSvg(`<svg viewBox="0 0 100 100"><g transform="translate(10,10)"><g transform="scale(2)">
      <line x1="0" y1="0" x2="5" y2="0"/></g><polyline points="0,0 1,1 2,0"/></g>
      <polygon points="0 0 4 0 4 4"/></svg>`);
    expect(drawing.paths).toHaveLength(3);
    expect(flatten(drawing.paths[0], 1)).toEqual([
      [10, 10],
      [20, 10],
    ]);
    expect(drawing.paths[1].start).toEqual([10, 10]);
    expect(drawing.paths[2].closed).toBe(true);
    expect(drawing.yDown).toBe(true);
  });

  it("reads rectangles, rounded ones, circles and ellipses", () => {
    const drawing = parseSvg(`<svg><rect x="1" y="2" width="10" height="6"/><rect width="10" height="6" rx="2"/>
      <circle cx="5" cy="5" r="5"/><ellipse cx="0" cy="0" rx="8" ry="2"/><rect width="0" height="5"/></svg>`);
    expect(drawing.paths).toHaveLength(4);
    expect(boundsOf([flatten(drawing.paths[0], 0.01)])).toEqual({ minX: 1, minY: 2, maxX: 11, maxY: 8 });
    const round = boundsOf([flatten(drawing.paths[1], 0.001)])!;
    expect(close([round.minX, round.minY, round.maxX, round.maxY], [0, 0, 10, 6])).toBe(true);
    // The corner is cut: the corner point itself is not on the path.
    expect(flatten(drawing.paths[1], 0.001).some(([x, y]) => x < 0.1 && y < 0.1)).toBe(false);
    const ellipse = boundsOf([flatten(drawing.paths[3], 0.001)])!;
    expect(close([ellipse.minX, ellipse.minY, ellipse.maxX, ellipse.maxY], [-8, -2, 8, 2])).toBe(true);
  });

  it("takes its scale from the size and the viewBox", () => {
    expect(parseSvg(`<svg width="80mm" height="60mm" viewBox="0 0 160 120"><path d="M0 0h160"/></svg>`).unitMm).toBe(0.5);
    // No physical size: one unit is a CSS pixel.
    expect(parseSvg(`<svg viewBox="0 0 96 96"><path d="M0 0h96"/></svg>`).unitMm).toBeCloseTo(25.4 / 96);
    // The viewBox origin is taken off.
    expect(parseSvg(`<svg viewBox="10 20 50 50"><path d="M10 20h5"/></svg>`).paths[0].start).toEqual([0, 0]);
  });

  it("leaves out what is hidden or only defined, and counts what it cannot draw", () => {
    const drawing = parseSvg(`<?xml version="1.0"?><!-- <path d="M0 0h1"/> -->
      <svg xmlns="http://www.w3.org/2000/svg"><defs><path d="M0 0h1"/></defs><clipPath><rect width="5" height="5"/></clipPath>
      <g display="none"><path d="M0 0h1"/></g><path style="fill:none;display:none" d="M0 0h1"/>
      <text x="0" y="0">Hi</text><text>there</text><use href="#a"/><image href="a.png"/>
      <path d="M0 0h7"/></svg>`);
    expect(drawing.paths).toHaveLength(1);
    expect(drawing.paths[0].segs[0].to).toEqual([7, 0]);
    expect(drawing.skipped).toEqual({ text: 2, use: 1, image: 1 });
  });

  it("refuses what is not an SVG", () => {
    expect(() => parseSvg("hello")).toThrow(/not an SVG/);
  });
});
