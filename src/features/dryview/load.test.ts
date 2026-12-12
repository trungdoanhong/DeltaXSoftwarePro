import { describe, expect, it } from "vitest";
import type { DryRunPoint } from "../../api/types";
import { multiply, rotation, translation, type Mat4 } from "../robot3d/rig";
import { partAtTime, partTracks, readScene, switches, type DryScene } from "./load";

const at = (m: Mat4) => [m[12], m[13], m[14]].map((v) => Math.round(v * 100) / 100);
/** The turn about the vertical of a pose, degrees. */
const turnOf = (m: Mat4) => Math.round((Math.atan2(m[1], m[0]) * 180) / Math.PI);

const path: DryRunPoint[] = [
  { tMs: 0, x: 500, y: 0, z: 400, tool: false },
  { tMs: 1000, x: 500, y: 0, z: 300, tool: true },
  { tMs: 3000, x: -500, y: 200, z: 250, tool: true },
  { tMs: 3200, x: -500, y: 200, z: 250, tool: false },
  { tMs: 4000, x: 500, y: 0, z: 300, tool: true },
  { tMs: 6000, x: -300, y: 200, z: 250, tool: false },
];

/** A tool that turns with W (a Delta X robot): its pose at a path point. */
const toolAt = (p: DryRunPoint, w = 0) => multiply(translation([p.x, p.y, p.z]), rotation([0, 0, 1], (w * Math.PI) / 180));

describe("a scene a plugin gives with a try", () => {
  it("is checked: sizes, looks and how many", () => {
    expect(readScene(null)).toBeNull();
    const s = readScene({ boxes: [{ x: 0, y: 0, z: -144, size: [1200, 800, 144], look: "board" }], carried: { size: [400, 300, 250] } });
    expect(s?.boxes[0]).toEqual({ x: 0, y: 0, z: -144, size: [1200, 800, 144], turn: 0, look: "board" });
    expect(s?.carried).toEqual({ size: [400, 300, 250], turn: 0, look: "part" });
    expect(() => readScene({ boxes: [{ x: 0, y: 0, z: 0, size: [0, 1, 1] }] })).toThrow(/more than 0/);
    expect(() => readScene({ parts: [{ x: 0, y: 0, z: 0, size: [1, 1, 1], look: "glass" }] })).toThrow(/look/);
    expect(() => readScene({ boxes: Array.from({ length: 501 }, () => ({ x: 0, y: 0, z: 0, size: [1, 1, 1] })) })).toThrow(/at most 500/);
    expect(() => readScene({ carried: { size: [1, 1] } })).toThrow(/size/);
  });
});

describe("the parts a try carries", () => {
  const scene: DryScene = { boxes: [], parts: [], carried: { size: [400, 300, 250], turn: 0, look: "part" } };
  const events = switches(path);

  it("switches where the tool comes on and goes off", () => {
    expect(events.map((e) => [e.tMs, e.on])).toEqual([
      [1000, true],
      [3200, false],
      [4000, true],
      [6000, false],
    ]);
  });

  it("lies at the pick, rides with the tool and stays where it is let go", () => {
    const tracks = partTracks(scene, events, events.map((e) => toolAt(e.at)));
    expect(tracks).toHaveLength(2);
    const [first, second] = tracks;
    // At the pick from the start, its top at the tip.
    const before = partAtTime(first, 500);
    expect(before && "stand" in before ? at(before.stand) : null).toEqual([500, 0, 50]);
    // Held: in the tool's frame it hangs below the tip.
    const held = partAtTime(first, 2000);
    expect(held && "grip" in held ? at(held.grip) : null).toEqual([0, 0, -250]);
    // Let go at the pallet.
    const after = partAtTime(first, 9000);
    expect(after && "stand" in after ? at(after.stand) : null).toEqual([-500, 200, 0]);
    // The second lies at the pick once the first is let go, not before.
    expect(partAtTime(second, 3000)).toBeNull();
    const waiting = partAtTime(second, 3500);
    expect(waiting && "stand" in waiting ? at(waiting.stand) : null).toEqual([500, 0, 50]);
    const left = partAtTime(second, 7000);
    expect(left && "stand" in left ? at(left.stand) : null).toEqual([-300, 200, 0]);
  });

  it("turns with the tool", () => {
    const tools = events.map((e, i) => toolAt(e.at, i === 1 ? 90 : 0));
    const [first] = partTracks(scene, events, tools);
    const after = partAtTime(first, 9000);
    expect(after && "stand" in after ? turnOf(after.stand) : null).toBe(90);
  });

  it("takes a part standing where the tool comes on, and none appears", () => {
    // A machine tended: the raw part waits in the tray; it goes into the machine and comes back.
    const tending: DryScene = { boxes: [], parts: [{ x: 500, y: 0, z: 250, size: [40, 40, 50], turn: 0, look: "part" }], carried: null };
    const there: DryRunPoint[] = [
      { tMs: 0, x: 500, y: 0, z: 400, tool: false },
      { tMs: 1000, x: 500, y: 0, z: 300, tool: true },
      { tMs: 2000, x: 0, y: 600, z: 100, tool: false },
      { tMs: 5000, x: 0, y: 600, z: 100, tool: true },
      { tMs: 6000, x: 500, y: 0, z: 300, tool: false },
    ];
    const ev = switches(there);
    const tracks = partTracks(tending, ev, ev.map((e) => toolAt(e.at)));
    expect(tracks).toHaveLength(1);
    const inMachine = partAtTime(tracks[0], 3000);
    expect(inMachine && "stand" in inMachine ? at(inMachine.stand) : null).toEqual([0, 600, 50]);
    const back = partAtTime(tracks[0], 7000);
    expect(back && "stand" in back ? at(back.stand) : null).toEqual([500, 0, 250]);
  });

  it("carries nothing in when the scene has no carried part", () => {
    expect(partTracks({ boxes: [], parts: [], carried: null }, events, events.map((e) => toolAt(e.at)))).toEqual([]);
  });
});
