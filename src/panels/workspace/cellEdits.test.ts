import { describe, expect, it } from "vitest";
import type { DeviceInfo, KeepOut, VarEntry, Workspace } from "../../api/types";
import { addedBox, boxesSave, MAX_BOXES, movedBoxes, pointAllowed, pointWrite } from "./cellEdits";

const entry = (name: string, value: VarEntry["value"], persistent = true): VarEntry => ({ name, value, persistent, updatedAt: 0 });

describe("moving a taught point in 3D", () => {
  const vars: Record<string, VarEntry> = {
    P1: entry("P1", { type: "point3", value: { x: 10, y: 20, z: -300 } }),
    Count: entry("Count", { type: "number", value: 3 }),
    Tmp: entry("Tmp", { type: "point3", value: { x: 0, y: 0, z: -250 } }, false),
  };

  it("writes the new X, Y and keeps its Z", () => {
    expect(pointWrite(vars, "P1", [55.12345, -4])).toEqual({
      name: "P1",
      value: { type: "point3", value: { x: 55.123, y: -4, z: -300 } },
      persistent: true,
    });
  });

  it("keeps the variable's name as stored and whether it is kept", () => {
    expect(pointWrite(vars, "tmp", [1, 2])).toEqual({
      name: "Tmp",
      value: { type: "point3", value: { x: 1, y: 2, z: -250 } },
      persistent: false,
    });
  });

  it("is nothing for a variable that is not a point, or none", () => {
    expect(pointWrite(vars, "Count", [1, 2])).toBeNull();
    expect(pointWrite(vars, "P9", [1, 2])).toBeNull();
  });
});

describe("a point outside the reach is refused", () => {
  const ws: Workspace = { radius: 200, zMin: -400, zMax: -200, w: null, u: null, v: null };

  it("takes a point inside the reach and refuses one outside it", () => {
    expect(pointAllowed(ws, { x: 100, y: 100, z: -300 })).toBe(true);
    expect(pointAllowed(ws, { x: 150, y: 150, z: -300 })).toBe(false);
    expect(pointAllowed(ws, { x: 0, y: 0, z: -450 })).toBe(false);
  });

  it("takes any point when no reach is known, never one that is not a number", () => {
    expect(pointAllowed(null, { x: 900, y: 0, z: 0 })).toBe(true);
    expect(pointAllowed(null, { x: Number.NaN, y: 0, z: 0 })).toBe(false);
  });
});

describe("keep-out boxes in 3D", () => {
  const boxes: KeepOut[] = [
    { name: "Feeder", xMin: -50, xMax: 50, yMin: 100, yMax: 160, topZ: -330 },
    { name: "Camera", xMin: 200, xMax: 240, yMin: -20, yMax: 20, topZ: -250 },
  ];

  it("moves one box by as much as it was dragged, to 0.1 mm", () => {
    const out = movedBoxes(boxes, 1, [233.04, 10], [220, 0]);
    expect(out[1]).toEqual({ name: "Camera", xMin: 213, xMax: 253, yMin: -10, yMax: 30, topZ: -250 });
    expect(out[0]).toEqual(boxes[0]);
    expect(out[0]).not.toBe(boxes[0]);
    expect(boxes[1].xMin).toBe(200);
  });

  it("adds a 100 mm box with its top 50 mm above the table, or the floor without one", () => {
    expect(addedBox(boxes, " Box 3 ", [10, -20], -380, -420)[2]).toEqual({
      name: "Box 3",
      xMin: -40,
      xMax: 60,
      yMin: -70,
      yMax: 30,
      topZ: -330,
    });
    expect(addedBox([], "Box 1", [0, 0], null, -420)[0].topZ).toBe(-370);
  });

  it("adds no box past the limit or without a name", () => {
    expect(MAX_BOXES).toBe(20);
    const full = Array.from({ length: MAX_BOXES }, (_, i) => ({ ...boxes[0], name: `B${i}` }));
    expect(addedBox(full, "One more", [0, 0], null, -400)).toHaveLength(MAX_BOXES);
    expect(addedBox(boxes, "  ", [0, 0], null, -400)).toHaveLength(2);
  });

  it("saves the boxes with every other option of the device kept", () => {
    const device = {
      config: {
        id: "r1",
        name: "Robot",
        kind: "robot",
        profile: "deltax3",
        link: { type: "serial", port: "/dev/x", baud: 115200 },
        autoConnect: false,
        options: { workspace: null, safeZ: -250, endEffector: "vacuum", tableZ: -380, keepOut: [] },
      },
    } as unknown as DeviceInfo;
    const config = boxesSave(device, boxes);
    expect(config.options).toEqual({ workspace: null, safeZ: -250, endEffector: "vacuum", tableZ: -380, keepOut: boxes });
    expect(config.id).toBe("r1");
    expect(device.config.options.keepOut).toEqual([]);
  });
});
