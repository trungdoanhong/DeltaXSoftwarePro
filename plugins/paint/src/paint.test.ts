// Delta X Paint: the passes over a face, the beads along a drawing, and the programs.
// `fixtures/plugins/paint-face-elbot.gscript` (a face of a tilted work frame painted, tried) and
// `paint-glue-elbot.gscript` (beads along `fixtures/paths/plate.dxf` on a jig frame, tried) are
// programs this plugin writes; the core's tests run them on the simulated Elbot
// (`crates/deltax-core/tests/plugin_paint.rs`). `UPDATE_FIXTURES=1 npx vitest run plugins/paint`
// writes them again.

import { describe, expect, it } from "vitest";
import type { Robot } from "../../sdk";
import { drawingKind, parseDrawing } from "../../../src/features/paths/drawing";
import { placeDrawing } from "../../../src/features/paths/geometry";
import { GUN, gunProblem, outWords, tilt, toRobot } from "./common";
import { BEAD, beadProblem, beadStats, glueProgram, ordered, pieces, placed, strokeLength, type Bead, type Pt } from "./glue";
import { FACE, faceProblem, passCount, passes, runUp, sprayProgram, type Face } from "./spray";
import { glueWords, sprayWords, TEXT } from "./text";

const elbot: Robot = {
  id: "robot0",
  name: "Elbot",
  model: "elbot",
  modelName: "Elbot",
  connected: true,
  simulated: true,
  homed: true,
  workspace: { radius: 1100, zMin: 0, zMax: 1400 },
  position: { x: 0, y: 855, z: 875 },
  arm: true,
  tools: [{ name: "Gun", length: 150 }],
  toolName: "Gun",
  frames: [
    { name: "Jig", origin: [-150, 600, 300], xPoint: [150, 600, 300], planePoint: [-150, 800, 300] },
    { name: "Panel", origin: [-150, 700, 250], xPoint: [250, 700, 250], planePoint: [-150, 873.2, 350] },
  ],
  frameName: null,
};
const frames = ["Jig", "Panel"];

const face = (over: Partial<Face> = {}): Face => ({ ...FACE, frame: "Panel", ...over });

/** The plate drawing, read as the app reads it for a plugin (`app.readDrawing`). */
async function plate(width: number): Promise<Pt[][]> {
  // @ts-expect-error -- no Node type definitions in this project; this runs under vitest only
  const fs: { readFileSync(path: URL, encoding: "utf8"): string } = await import("node:fs");
  const text = fs.readFileSync(new URL("../../../fixtures/paths/plate.dxf", import.meta.url), "utf8");
  const drawing = parseDrawing(drawingKind("plate.dxf", text)!, text);
  return placeDrawing(drawing, { width, centerX: 0, centerY: 0, rotation: 0, detail: 0.2 }) as Pt[][];
}

async function bead(over: Partial<Bead> = {}): Promise<Bead> {
  const width = over.width ?? 120;
  return { ...BEAD, frame: "Jig", file: "plate.dxf", strokes: await plate(width), width, x: 150, y: 100, top: 10, gap: 2, ...over };
}

describe("painting a face", () => {
  it("spaces the passes evenly, the first and last on the edges, none further apart than the spray allows", () => {
    expect(passCount(200, 50, 30)).toBe(7);
    expect(passCount(210, 50, 0)).toBe(6);
    expect(passCount(0, 50, 30)).toBe(1);
    const all = passes(face());
    expect(all).toHaveLength(7);
    const ys = all.map((p) => p.from[1]);
    expect(ys[0]).toBe(0);
    expect(ys[6]).toBeCloseTo(200);
    for (let i = 1; i < ys.length; i++) {
      expect(ys[i] - ys[i - 1]).toBeCloseTo(200 / 6);
      expect(ys[i] - ys[i - 1]).toBeLessThanOrEqual(50 * 0.7 + 1e-9);
    }
  });

  it("goes past the edges both ways, turning about at each end", () => {
    const all = passes(face({ past: 40 }));
    all.forEach((p, i) => {
      const [a, b] = i % 2 ? [340, -40] : [-40, 340];
      expect(p.from[0]).toBe(a);
      expect(p.to[0]).toBe(b);
      expect(p.from[1]).toBe(p.to[1]);
    });
  });

  it("lays every other coat across, along Y", () => {
    const all = passes(face({ coats: 2, cross: true, length: 300, width: 200 }));
    const second = all.filter((p) => p.coat === 1);
    expect(second).toHaveLength(passCount(300, 50, 30));
    for (const p of second) {
      expect(p.from[0]).toBe(p.to[0]);
      expect(Math.abs(p.to[1] - p.from[1])).toBe(200 + 2 * FACE.past);
    }
    // The second coat starts where the first ended.
    expect(second[0].from[0]).toBe(0);
  });

  it("knows how far the gun goes before it is at its speed", () => {
    expect(runUp(150, 1000)).toBeCloseTo((Math.PI * 150 * 150) / 4000);
  });

  it("writes one move a pass with the gun on it, the gun square to the face", () => {
    const src = sprayProgram(face(), GUN, "Gun", elbot, sprayWords("en"));
    expect(src).toContain('useTool("Gun")');
    expect(src).toContain('useFrame("Panel")');
    expect(src).toContain("W180 U0 V0");
    const on = src.split("\n").filter((l) => l.includes(outWords(GUN)));
    expect(on).toHaveLength(7);
    expect(on[0]).toMatch(/^G01 X340 Y0 F\[#Paint_Speed\] A1000 OUT D0 S50 E0 ; pass 1$/);
    expect(src).toContain('assert(#Checked == 1 OR #robot0.Simulated == 1, "');
    expect(src.trim().endsWith("useFrame()")).toBe(true);
  });

  it("refuses what cannot be painted", () => {
    expect(faceProblem(face(), frames)).toBeNull();
    expect(faceProblem(face({ frame: null }), frames)).toBe("face.frame");
    expect(faceProblem(face({ frame: "Gone" }), frames)).toBe("face.frame");
    expect(faceProblem(face({ length: 0 }), frames)).toBe("face.size");
    expect(faceProblem(face({ spray: 0 }), frames)).toBe("face.spray");
    expect(faceProblem(face({ overlap: 95 }), frames)).toBe("face.overlap");
    expect(faceProblem(face({ coats: 0 }), frames)).toBe("face.coats");
    expect(gunProblem({ ...GUN, output: 300 })).toBe("gun.output");
    expect(gunProblem({ ...GUN, before: -1 })).toBe("gun.delay");
  });
});

describe("glue along a drawing", () => {
  it("reads the plate's outline, its hole and its slot, placed on the jig", async () => {
    const b = await bead();
    const strokes = placed(b);
    expect(strokes.length).toBeGreaterThanOrEqual(3);
    const xs = strokes.flat().map((p) => p[0]);
    expect(Math.min(...xs)).toBeCloseTo(90, 0);
    expect(Math.max(...xs)).toBeCloseTo(210, 0);
    const s = beadStats(b);
    expect(s.cut).toBe(0);
    expect(s.length).toBeGreaterThan(300);
  });

  it("turns the drawing about its centre", async () => {
    const b = await bead({ turn: 90 });
    const ys = placed(b).flat().map((p) => p[1]);
    expect(Math.max(...ys) - Math.min(...ys)).toBeCloseTo(120, 0);
  });

  it("lays the nearest stroke next, a stroke backwards when its end is nearer", () => {
    const out = ordered([
      [[10, 0], [20, 0]],
      [[5, 5], [1, 0]],
    ]);
    expect(out[0]).toEqual([[1, 0], [5, 5]]);
    expect(out[1]).toEqual([[10, 0], [20, 0]]);
  });

  it("cuts a stroke the arm cannot play in one path", () => {
    const long: Pt[] = Array.from({ length: 101 }, (_, i) => [i * 20, 0]);
    const parts = pieces(long, 20);
    expect(parts.length).toBe(2);
    expect(strokeLength(parts[0])).toBeLessThanOrEqual(20 * 50);
    expect(parts[1][0]).toEqual(parts[0][parts[0].length - 1]);
    const many: Pt[] = Array.from({ length: 12001 }, (_, i) => [i * 0.1, 0]);
    expect(pieces(many, 1000).every((p) => p.length <= 5001)).toBe(true);
  });

  it("writes a path a stroke with the gun on it", async () => {
    const b = await bead();
    const src = glueProgram(b, GUN, "Gun", elbot, glueWords("en"));
    const strokes = placed(b).length;
    expect(src.split("\n").filter((l) => l.startsWith("PATH BEGIN F[#Paint_Speed] OUT D0 S50 E0"))).toHaveLength(strokes);
    expect(src.split("\n").filter((l) => l === "PATH END")).toHaveLength(strokes);
    expect(src).toContain('useFrame("Jig")');
    expect(src.match(/W180 U0 V0/g)).toHaveLength(1);
  });

  it("refuses what cannot be glued", async () => {
    expect(beadProblem(await bead(), frames)).toBeNull();
    expect(beadProblem({ ...BEAD }, frames)).toBe("bead.file");
    expect(beadProblem(await bead({ frame: "Gone" }), frames)).toBe("bead.frame");
    expect(beadProblem(await bead({ speed: 0 }), frames)).toBe("bead.speed");
    expect(beadProblem(await bead({ clear: 0 }), frames)).toBe("bead.height");
  });
});

describe("the cell", () => {
  it("finds the panel leaning and the jig level", () => {
    expect(tilt(elbot.frames![0])).toBeCloseTo(0);
    expect(tilt(elbot.frames![1])).toBeCloseTo(30, 0);
    expect(toRobot(elbot.frames![0], [150, 100, 10])).toEqual([0, 700, 310]);
  });

  it("has the same words in both languages, in the same order", () => {
    expect(Object.keys(TEXT.vi)).toEqual(Object.keys(TEXT.en));
    expect(sprayProgram(face(), GUN, "Gun", elbot, sprayWords("vi"))).toContain("; Delta X Paint: sơn mặt 300 × 200 mm, 7 lượt, 1 lớp.");
  });

  it("is the fixture the core runs", async () => {
    const files: [string, string][] = [
      ["paint-face-elbot.gscript", sprayProgram(face(), GUN, "Gun", elbot, sprayWords("en"), true)],
      ["paint-glue-elbot.gscript", glueProgram(await bead(), GUN, "Gun", elbot, glueWords("en"), true)],
    ];
    interface Fs {
      readFileSync(path: URL, encoding: "utf8"): string;
      writeFileSync(path: URL, text: string): void;
      existsSync(path: URL): boolean;
    }
    // @ts-expect-error -- no Node type definitions in this project; this runs under vitest only
    const fs: Fs = await import("node:fs");
    const update = (globalThis as { process?: { env: Record<string, string | undefined> } }).process?.env.UPDATE_FIXTURES;
    for (const [name, text] of files) {
      const path = new URL(`../../../fixtures/plugins/${name}`, import.meta.url);
      if (update) fs.writeFileSync(path, text);
      expect(fs.existsSync(path) ? fs.readFileSync(path, "utf8") : "", "UPDATE_FIXTURES=1 npx vitest run plugins/paint").toBe(text);
    }
  });
});
