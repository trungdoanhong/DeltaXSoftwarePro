import { describe, expect, it } from "vitest";
import { parseDxf } from "./dxf";
import { boundsOf, flatten } from "./geometry";

/** A DXF file from (code, value) pairs. */
const dxf = (...pairs: [number, string | number][]) => pairs.map(([code, value]) => `${code}\n${value}\n`).join("");
const entities = (...pairs: [number, string | number][]) =>
  dxf([0, "SECTION"], [2, "ENTITIES"], ...pairs, [0, "ENDSEC"], [0, "EOF"]);
const stroke = (text: string, index = 0) => flatten(parseDxf(text).paths[index], 0.001);

describe("dxf files", () => {
  it("reads lines and takes millimetres when the file says nothing", () => {
    const drawing = parseDxf(entities([0, "LINE"], [8, "0"], [10, 1], [20, 2], [30, 0], [11, 5], [21, 6], [31, 0]));
    expect(drawing.unitMm).toBe(1);
    expect(drawing.yDown).toBe(false);
    expect(flatten(drawing.paths[0], 1)).toEqual([
      [1, 2],
      [5, 6],
    ]);
  });

  it("reads the unit of the drawing", () => {
    const header = (unit: number) =>
      dxf([0, "SECTION"], [2, "HEADER"], [9, "$INSUNITS"], [70, unit], [0, "ENDSEC"]) + entities([0, "LINE"], [10, 0], [20, 0], [11, 1], [21, 0]);
    expect(parseDxf(header(1)).unitMm).toBe(25.4);
    expect(parseDxf(header(4)).unitMm).toBe(1);
    expect(parseDxf(header(5)).unitMm).toBe(10);
    expect(parseDxf(header(6)).unitMm).toBe(1000);
    expect(parseDxf(header(0)).unitMm).toBe(1);
  });

  it("reads polylines, closed ones and bulges", () => {
    // A half circle from (0,0) to (10,0): bulge 1 turns counter-clockwise, so it dips below.
    const half = stroke(entities([0, "LWPOLYLINE"], [90, 2], [70, 0], [10, 0], [20, 0], [42, 1], [10, 10], [20, 0]));
    expect(half[0]).toEqual([0, 0]);
    expect(half[half.length - 1]).toEqual([10, 0]);
    for (const [x, y] of half) expect(Math.abs(Math.hypot(x - 5, y) - 5)).toBeLessThan(0.01);
    expect(Math.min(...half.map((p) => p[1]))).toBeLessThan(-4.99);
    // The other way round with a negative bulge.
    const over = stroke(entities([0, "LWPOLYLINE"], [90, 2], [70, 0], [10, 0], [20, 0], [42, -1], [10, 10], [20, 0]));
    expect(Math.max(...over.map((p) => p[1]))).toBeGreaterThan(4.99);

    const closed = parseDxf(entities([0, "LWPOLYLINE"], [90, 3], [70, 1], [10, 0], [20, 0], [10, 4], [20, 0], [10, 4], [20, 3]));
    expect(closed.paths[0].closed).toBe(true);
    expect(flatten(closed.paths[0], 1)).toHaveLength(4);
  });

  it("reads old-style polylines with their vertices", () => {
    const text = entities(
      [0, "POLYLINE"], [66, 1], [70, 1],
      [0, "VERTEX"], [10, 0], [20, 0],
      [0, "VERTEX"], [10, 8], [20, 0],
      [0, "VERTEX"], [10, 8], [20, 8],
      [0, "SEQEND"],
      [0, "LINE"], [10, 0], [20, 0], [11, 1], [21, 1],
    );
    const drawing = parseDxf(text);
    expect(drawing.paths).toHaveLength(2);
    expect(flatten(drawing.paths[0], 1)).toEqual([
      [0, 0],
      [8, 0],
      [8, 8],
      [0, 0],
    ]);
    expect(drawing.skipped).toEqual({});
  });

  it("reads circles and arcs, counter-clockwise from the start angle", () => {
    const text = entities([0, "CIRCLE"], [10, 5], [20, 5], [40, 5], [0, "ARC"], [10, 0], [20, 0], [40, 10], [50, 270], [51, 90]);
    const circle = boundsOf([stroke(text, 0)])!;
    expect([circle.minX, circle.minY, circle.maxX, circle.maxY].map((v) => Math.round(v * 100) / 100)).toEqual([0, 0, 10, 10]);
    const arc = stroke(text, 1);
    expect(arc[0].map((v) => Math.round(v * 1000) / 1000 + 0)).toEqual([0, -10]);
    expect(arc[arc.length - 1].map((v) => Math.round(v * 1000) / 1000 + 0)).toEqual([0, 10]);
    // From 270° to 90° the arc passes +X.
    expect(Math.max(...arc.map((p) => p[0]))).toBeGreaterThan(9.99);
    expect(Math.min(...arc.map((p) => p[0]))).toBeGreaterThan(-0.01);
  });

  it("reads ellipses and splines", () => {
    const ellipse = boundsOf([stroke(entities([0, "ELLIPSE"], [10, 0], [20, 0], [11, 0], [21, 6], [40, 0.5], [41, 0], [42, 6.283185307179586]))])!;
    // The long axis points along Y: 6 high, 3 wide.
    expect([ellipse.minX, ellipse.minY, ellipse.maxX, ellipse.maxY].map((v) => Math.round(v * 100) / 100)).toEqual([-3, -6, 3, 6]);

    // A straight "curve": a degree-3 spline whose control points lie on a line.
    const spline = stroke(
      entities(
        [0, "SPLINE"], [70, 8], [71, 3], [72, 8], [73, 4],
        [40, 0], [40, 0], [40, 0], [40, 0], [40, 1], [40, 1], [40, 1], [40, 1],
        [10, 0], [20, 0], [10, 10], [20, 10], [10, 20], [20, 20], [10, 30], [20, 30],
      ),
    );
    expect(spline[0]).toEqual([0, 0]);
    const end = spline[spline.length - 1];
    expect(Math.hypot(end[0] - 30, end[1] - 30)).toBeLessThan(1e-4);
    for (const [x, y] of spline) expect(Math.abs(x - y)).toBeLessThan(1e-9);
  });

  it("counts what it leaves out", () => {
    const drawing = parseDxf(
      entities([0, "TEXT"], [10, 0], [20, 0], [1, "Hi"], [0, "MTEXT"], [1, "Ho"], [0, "INSERT"], [2, "B1"], [0, "DIMENSION"], [0, "HATCH"]),
    );
    expect(drawing.paths).toEqual([]);
    expect(drawing.skipped).toEqual({ text: 2, block: 1, other: 2 });
  });

  it("does not draw block definitions or paper space", () => {
    const text =
      dxf([0, "SECTION"], [2, "BLOCKS"], [0, "BLOCK"], [0, "LINE"], [10, 0], [20, 0], [11, 9], [21, 9], [0, "ENDBLK"], [0, "ENDSEC"]) +
      entities([0, "LINE"], [67, 1], [10, 0], [20, 0], [11, 1], [21, 1], [0, "LINE"], [10, 0], [20, 0], [11, 2], [21, 2]);
    const drawing = parseDxf(text);
    expect(drawing.paths).toHaveLength(1);
    expect(drawing.paths[0].segs[0].to).toEqual([2, 2]);
  });

  it("reads Windows line ends and padded codes", () => {
    const text = "  0\r\nSECTION\r\n  2\r\nENTITIES\r\n  0\r\nLINE\r\n 10\r\n1.5\r\n 20\r\n0\r\n 11\r\n3\r\n 21\r\n0\r\n  0\r\nENDSEC\r\n  0\r\nEOF\r\n";
    expect(parseDxf(text).paths[0].start).toEqual([1.5, 0]);
  });

  it("refuses what is not a text DXF", () => {
    expect(() => parseDxf("<svg></svg>")).toThrow(/not a DXF/);
    expect(() => parseDxf("AutoCAD Binary DXF\r\n\u001a\u0000")).toThrow(/binary/);
    expect(() => parseDxf("")).toThrow(/not a DXF/);
  });
});
