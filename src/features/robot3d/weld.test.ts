import { describe, expect, it } from "vitest";
import { readScene, type WeldPass } from "../dryview/load";
import { weldTrack } from "../dryview/weld";
import { buildWeld } from "./weld";
import { disposeCell } from "./cellScene";

const pass: WeldPass = { start: [-100, 650, 450], end: [100, 650, 450], torchLength: 150 };
const tip = (x: number, tMs: number, z = 450) => ({ x, y: 650, z, tMs });
const path = [tip(-100, 0, 600), tip(-100, 1000), tip(-100, 1050), tip(0, 3050), tip(100, 5050)];

describe("the simulated weld", () => {
  it("bounds the temporary tool and both endpoints before drawing", () => {
    expect(readScene({ weld: pass })?.weld).toEqual(pass);
    for (const bad of [{ torchLength: 0 }, { torchLength: Infinity }, { end: pass.start }, { start: [0, 1] }, { end: [0, 1, NaN] }]) {
      expect(() => readScene({ weld: { ...pass, ...bad } })).toThrow();
    }
  });

  it("skips approach, dwell, departure and incomplete passes, including on reversed seams", () => {
    const track = weldTrack(pass, path)!;
    expect(track.from).toBe(1050);
    expect(track.at(1000, path[1])).toEqual({ mm: 0, arc: false });
    expect(track.at(3050, tip(0, 3050, 473)).arc).toBe(false);
    expect(track.at(5050, path[4])).toEqual({ mm: 200, arc: false });
    expect(weldTrack(pass, path.slice(0, -1))).toBeNull();
    const reverse = weldTrack({ ...pass, start: pass.end, end: pass.start }, [tip(100, 0), tip(-100, 4000)])!;
    expect(reverse.at(1000, tip(50, 1000))).toEqual({ mm: 50, arc: true });
  });

  it("finds the seam when the core samples either side of the corner", () => {
    const samples = [
      { x: -99.72, y: 650.26, z: 450.45, tMs: 4040 }, tip(-98.51, 4140), tip(99.95, 8130), tip(100, 8150),
    ];
    expect(weldTrack(pass, samples)).toMatchObject({ from: 4040, to: 8150 });
  });

  it("poses the torch and bead from the same sample, also after a backward seek", () => {
    const scene = buildWeld(pass, path);
    scene.update(5050, path[4], [100, 650, 600]);
    expect(scene.guide.visible).toBe(false);
    expect(scene.arc.visible).toBe(false);
    scene.update(3050, path[3], [0, 650, 600]);
    expect(scene.torch.position.toArray()).toEqual([0, 650, 450]);
    expect(scene.arc.visible).toBe(true);
    expect(scene.bead.scale.x).toBe(100);
    expect(scene.guide.scale.x).toBe(100);
    scene.group.updateMatrixWorld(true);
    expect(scene.arc.matrixWorld.elements.slice(12, 15)).toEqual(scene.torch.position.toArray());
    scene.update(0, path[0], [-100, 650, 750]);
    expect(scene.arc.visible || scene.bead.visible).toBe(false);
    expect(scene.guide.scale.x).toBe(200);
    disposeCell(scene.group);
  });
});
