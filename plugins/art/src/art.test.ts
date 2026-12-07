import { describe, expect, it } from "vitest";
import { drawingBox, heights, onRobot, penSpot, pointCount } from "./compose";
import { cornersPaper, highestZ, paperCorners, placedPaper, surfaceZ, tilt, toRobot } from "./paper";
import { pattern, PATTERNS, type Art } from "./patterns";
import { photo, PHOTO_STYLES, toGray } from "./photo";

function bounds(art: Art) {
  let [minX, minY, maxX, maxY] = [Infinity, Infinity, -Infinity, -Infinity];
  for (const pen of art) for (const s of pen) for (const [x, y] of s) {
    minX = Math.min(minX, x); maxX = Math.max(maxX, x);
    minY = Math.min(minY, y); maxY = Math.max(maxY, y);
  }
  return { minX, minY, maxX, maxY };
}

describe("patterns", () => {
  it.each(PATTERNS)("%s fills its box, with one group per pen, the same every time", (kind) => {
    const settings = { kind, seed: 42, detail: 4, pens: 2, width: 128, height: 90 };
    const art = pattern(settings);
    expect(art).toHaveLength(2);
    expect(pointCount(art)).toBeGreaterThan(100);
    expect(pointCount(art)).toBeLessThan(48000);
    const b = bounds(art);
    expect(b.minX).toBeGreaterThanOrEqual(-64.001);
    expect(b.maxX).toBeLessThanOrEqual(64.001);
    expect(b.minY).toBeGreaterThanOrEqual(-45.001);
    expect(b.maxY).toBeLessThanOrEqual(45.001);
    // Fitted: it touches the box on at least one side.
    expect(Math.max(b.maxX - b.minX - 128, b.maxY - b.minY - 90)).toBeGreaterThan(-0.5);
    expect(pattern(settings)).toEqual(art);
    expect(pattern({ ...settings, seed: 43 })).not.toEqual(art);
  });

  it("even the densest pattern stays under the points a program may hold", () => {
    for (const kind of PATTERNS) {
      const art = pattern({ kind, seed: 1, detail: 10, pens: 3, width: 190, height: 277 });
      expect(pointCount(art), kind).toBeLessThan(48000);
    }
  });
});

describe("photos", () => {
  // A dark disc on white, 40 × 30 pixels.
  const w = 40, h = 30;
  const rgba = new Uint8ClampedArray(w * h * 4);
  for (let j = 0; j < h; j++) for (let i = 0; i < w; i++) {
    const dark = Math.hypot(i - 20, j - 15) < 10;
    rgba.set(dark ? [10, 10, 10, 255] : [250, 250, 250, 255], (j * w + i) * 4);
  }
  const gray = toGray(rgba, w, h);

  it.each(PHOTO_STYLES)("%s keeps to the photo's shape on the paper", (style) => {
    const art = photo(gray, { style, detail: 4, contrast: 0, width: 120, height: 120 });
    expect(art).toHaveLength(1);
    expect(pointCount(art)).toBeGreaterThan(50);
    const b = bounds(art);
    // 40 × 30 fitted into 120 × 120: 120 wide, 90 high.
    expect(b.minX).toBeGreaterThanOrEqual(-60.5);
    expect(b.maxX).toBeLessThanOrEqual(60.5);
    expect(b.minY).toBeGreaterThanOrEqual(-46);
    expect(b.maxY).toBeLessThanOrEqual(46);
  });

  it("hatching inks only the dark part", () => {
    const [strokes] = photo(gray, { style: "hatch", detail: 4, contrast: 0, width: 120, height: 120 });
    // The disc is 30 mm across the middle; its edge blurs over a pixel (3 mm), and a line ends at the next half millimetre.
    for (const s of strokes) for (const [x, y] of s) expect(Math.hypot(x, y)).toBeLessThan(36);
  });
});

describe("paper", () => {
  it("a sheet laid on the robot", () => {
    const p = placedPaper(210, 148, [10, -20], 90, -400);
    expect(toRobot(p, [0, 0])).toEqual([10, -20]);
    // Turned a quarter: its width runs along Y.
    expect(toRobot(p, [105, 0])).toEqual([10, 85]);
    expect(tilt(p)).toBe(0);
    expect(heights(p, { press: 0.5, lift: 8, drawSpeed: 40, travelSpeed: 120 })).toEqual({ drawZ: -400.5, travelZ: -392, surface: null });
  });

  it("three corners give the sheet, its middle and its tilt", () => {
    // A5 landscape, turned 30°, the far edge 1 mm higher, the right edge 0.5 mm lower.
    const turn = Math.PI / 6;
    const at = (x: number, y: number, z: number) => ({
      x: 20 + x * Math.cos(turn) - y * Math.sin(turn),
      y: -10 + x * Math.sin(turn) + y * Math.cos(turn),
      z,
    });
    const p = cornersPaper(at(0, 0, -400), at(210, 0, -400.5), at(0, 148, -399))!;
    expect(p.width).toBeCloseTo(210, 6);
    expect(p.height).toBeCloseTo(148, 6);
    expect(p.angle).toBeCloseTo(turn, 6);
    const [a, b, , c] = paperCorners(p);
    expect(surfaceZ(p, a)).toBeCloseTo(-400, 2);
    expect(surfaceZ(p, b)).toBeCloseTo(-400.5, 2);
    expect(surfaceZ(p, c)).toBeCloseTo(-399, 2);
    expect(highestZ(p)).toBeCloseTo(-399, 1);
    expect(tilt(p)).toBeCloseTo(1.5, 1);
    const h = heights(p, { press: 0.5, lift: 8, drawSpeed: 40, travelSpeed: 120 });
    expect(h.surface).not.toBeNull();
    expect(h.travelZ).toBeCloseTo(-391, 1);
    // The near-left corner is where the pen waits to be changed.
    expect(penSpot(p).x).toBeCloseTo(20, 1);
    expect(penSpot(p).y).toBeCloseTo(-10, 1);
  });

  it("corners that are not a sheet are refused", () => {
    const z = -400;
    expect(cornersPaper({ x: 0, y: 0, z }, { x: 1, y: 0, z }, { x: 0, y: 100, z })).toBeNull();
    // The third corner on the wrong side of the first edge.
    expect(cornersPaper({ x: 0, y: 0, z }, { x: 100, y: 0, z }, { x: 0, y: -100, z })).toBeNull();
  });

  it("a picture lands on the paper in robot millimetres", () => {
    const p = placedPaper(148, 105, [0, 0], 0, -400);
    const box = drawingBox(p, 10);
    expect(box).toEqual({ width: 128, height: 85 });
    const art = onRobot(pattern({ kind: "rings", seed: 3, detail: 2, pens: 1, width: box.width, height: box.height }), p);
    const b = bounds(art);
    expect(b.minX).toBeGreaterThanOrEqual(-64.01);
    expect(b.maxY).toBeLessThanOrEqual(42.51);
  });
});
