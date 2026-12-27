import { describe, expect, it } from "vitest";
import { cornersNeeded, nextCorner, positionBlock, samePlace, type Corner } from "./corners";

const position = { x: 1, y: 2, z: 3 } as never;

describe("Teaching the corners of a tray", () => {
  it("asks only for the corners the grid needs", () => {
    expect(cornersNeeded(4, 6)).toEqual(["first", "rowEnd", "lastRow"]);
    expect(cornersNeeded(1, 6)).toEqual(["first", "rowEnd"]);
    expect(cornersNeeded(4, 1)).toEqual(["first", "lastRow"]);
    expect(cornersNeeded(null, null)).toHaveLength(3);
  });

  it("goes on to the first corner that is left, also after one was taught again", () => {
    const needed = cornersNeeded(4, 6);
    expect(nextCorner(needed, new Set<Corner>(["first"]))).toBe("rowEnd");
    expect(nextCorner(needed, new Set<Corner>(["lastRow"]))).toBe("first");
    expect(nextCorner(needed, new Set<Corner>(needed))).toBeNull();
  });

  it("keeps no position that is unknown, not verified or still changing", () => {
    expect(positionBlock(null)).toBe("paths.tray.teach.connect");
    expect(positionBlock({ position: null, positionTrusted: true, moving: false })).toBe("paths.tray.teach.home");
    expect(positionBlock({ position, positionTrusted: false, moving: false })).toBe("paths.tray.teach.home");
    expect(positionBlock({ position, positionTrusted: true, moving: true })).toBe("paths.tray.teach.moving");
    expect(positionBlock({ position, positionTrusted: true, moving: false })).toBeNull();
  });

  it("knows when the robot has not left the last corner", () => {
    expect(samePlace({ x: 0, y: 0, z: 0 }, { x: 0.2, y: 0, z: 0 })).toBe(true);
    expect(samePlace({ x: 0, y: 0, z: 0 }, { x: 5, y: 0, z: 0 })).toBe(false);
  });
});
