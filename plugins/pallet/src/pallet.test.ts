// Delta X Pallet: the layer patterns, the order boxes go down, the pallet in the cell, and the
// programs. `fixtures/plugins/pallet-elbot.gscript` (a pallet in a work frame, tried),
// `pallet-resume-elbot.gscript` (the real program, going on from its count) and
// `pallet-tending-elbot.gscript` (tried) are programs this plugin writes; the core's tests run
// them on the simulated Elbot (`crates/deltax-core/tests/plugin_pallet.rs`).
// `UPDATE_FIXTURES=1 npx vitest run plugins/pallet` writes them again.

import { describe, expect, it } from "vitest";
import type { Robot } from "../../sdk";
import { familyOf, frameAxes, outsideReach, PLACEMENT, signalOff, signalOn, TOOL_LINES, toRobot } from "./cell";
import { DESIGN, firstLayer, footprint, freeSpot, layer, overlaps, placeOrder, problems, snap, stack, stats, type Design } from "./pattern";
import { countVar, MOVES, palletProgram, tables, writeProblem, type Job } from "./program";
import { TENDING, tendingProblem, tendingProgram } from "./tending";
import { programWords, TEXT, tendingWords } from "./text";
import { BOARDS_MM, palletScene, tendingScene } from "./scene";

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
  tools: [{ name: "Gripper", length: 120 }],
  toolName: "Gripper",
  frames: [{ name: "Pallet", origin: [-600, 250, 0], xPoint: [600, 250, 0], planePoint: [-600, 650, 0] }],
  frameName: null,
};

const design = (over: Partial<Design> = {}): Design => ({ ...DESIGN, ...over, pallet: { ...DESIGN.pallet, ...over.pallet }, box: { ...DESIGN.box, ...over.box } });

function noOverlap(d: Design, n: number) {
  const places = layer(d, n);
  places.forEach((a, i) => places.forEach((b, j) => j > i && expect(overlaps(d.box, a, b), `${i} ${j}`).toBe(false)));
}

function onPallet(d: Design, n: number) {
  for (const p of layer(d, n)) {
    const [fx, fy] = footprint(d.box, p.turned);
    expect(p.x - fx / 2).toBeGreaterThanOrEqual(-0.01);
    expect(p.y - fy / 2).toBeGreaterThanOrEqual(-0.01);
    expect(p.x + fx / 2).toBeLessThanOrEqual(d.pallet.length + 0.01);
    expect(p.y + fy / 2).toBeLessThanOrEqual(d.pallet.width + 0.01);
  }
}

describe("patterns", () => {
  it("lays a column pattern the way that fits more", () => {
    const d = design({ kind: "column", box: { length: 400, width: 300, height: 200, mass: 5 } });
    // 1200 × 800: 3 × 2 lengthwise (6), or 4 × 2 turned (8: 300 along X, 400 along Y).
    expect(firstLayer(d)).toHaveLength(8);
    expect(firstLayer(d).every((p) => p.turned)).toBe(true);
    noOverlap(d, 0);
    onPallet(d, 0);
  });

  it("interlocks a EUR pallet of 400 × 300 boxes with both ways and turns the next layer", () => {
    const d = design({ kind: "interlock", next: "turn180", box: { length: 400, width: 300, height: 200, mass: 5 } });
    const a = firstLayer(d);
    expect(a).toHaveLength(8);
    noOverlap(d, 0);
    noOverlap(d, 1);
    onPallet(d, 0);
    onPallet(d, 1);
    // A layer of boxes 600 × 400 on 1200 × 800 has both kinds when as many fit both ways.
    const big = design({ kind: "interlock", box: { length: 500, width: 300, height: 200, mass: 5 } });
    const places = firstLayer(big);
    expect(places.some((p) => p.turned) && places.some((p) => !p.turned)).toBe(true);
    noOverlap(big, 0);
    onPallet(big, 0);
    // The layer above is the first turned half a turn about the pallet's middle.
    const b = layer(big, 1);
    expect(b.map((p) => [p.x, p.y])).toEqual(places.map((p) => [1200 - p.x, 800 - p.y]));
  });

  it("lays a pinwheel of four blocks around the middle of a square pallet", () => {
    const d = design({ kind: "pinwheel", pallet: { length: 1100, width: 1100, overhang: 0 }, box: { length: 600, width: 250, height: 200, mass: 5 } });
    const a = firstLayer(d);
    // Blades of two boxes: 600 + 500 = 1100.
    expect(a).toHaveLength(8);
    expect(a.filter((p) => p.turned)).toHaveLength(4);
    noOverlap(d, 0);
    onPallet(d, 0);
  });

  it("finds the problems: no box, overlap, outside, bad sizes", () => {
    expect(problems(design({ box: { length: 2000, width: 1500, height: 200, mass: 1 } })).map((p) => p.key)).toEqual(["empty"]);
    expect(problems(design({ box: { length: 0, width: 300, height: 200, mass: 1 } })).map((p) => p.key)).toEqual(["box.size"]);
    expect(problems(design({ layers: 0 })).map((p) => p.key)).toEqual(["layers"]);
    const custom = [
      { x: 200, y: 150, turned: false },
      { x: 300, y: 150, turned: false },
      { x: 1150, y: 700, turned: false },
    ];
    const bad = problems(design({ custom }));
    expect(bad.find((p) => p.key === "overlap")?.boxes).toEqual([0, 1]);
    expect(bad.find((p) => p.key === "outside")?.boxes).toEqual([2]);
    expect(problems(design())).toEqual([]);
  });

  it("puts a layer down from the start corner outwards", () => {
    const d = design({ kind: "column", start: "x1y1", box: { length: 400, width: 300, height: 200, mass: 5 } });
    const order = placeOrder(d, firstLayer(d));
    // The first box is the one nearest the corner X 1200, Y 800; the last the farthest.
    expect(order[0]).toMatchObject({ x: 1050, y: 600 });
    expect(order.at(-1)).toMatchObject({ x: 150, y: 200 });
    const all = stack(d);
    expect(all).toHaveLength(8 * d.layers);
    expect(all[8]).toMatchObject({ layer: 1, top: 400 });
  });

  it("counts the pallet and snaps and adds boxes by hand", () => {
    const d = design({ kind: "column", layers: 4, box: { length: 400, width: 300, height: 200, mass: 5 } });
    expect(stats(d)).toEqual({ perLayer: 8, boxes: 32, height: 800, mass: 160, cover: 100 });
    expect(snap(d, { x: 1203, y: 12, turned: false })).toEqual({ x: 1000, y: 150, turned: false });
    const spot = freeSpot(d, [{ x: 200, y: 150, turned: false }], false);
    expect(spot).toEqual({ x: 600, y: 150, turned: false });
    expect(freeSpot(d, firstLayer(d), false)).toBeNull();
  });
});

describe("the cell", () => {
  it("knows the robots and their tool lines", () => {
    expect(familyOf(elbot)).toBe("arm");
    expect(familyOf({ model: "delta-x-3" })).toBe("x3");
    expect(familyOf({ model: "delta-x-s-d800" })).toBe("xs");
    expect(TOOL_LINES.x3).toEqual({ select: "M360 E0", on: "M03 D4", off: "M05" });
    expect(signalOn({ kind: "plc", index: 3, name: "" }, "robot0")).toBe("#PLC.In3 == 1");
    expect(signalOff({ kind: "robot", index: 2, name: "" }, "robot0")).toBe("#robot0.I2 == 0");
  });

  it("maps the pallet through a taught frame and through numbers", () => {
    const axes = frameAxes(elbot.frames![0])!;
    expect(axes[0]).toEqual([1, 0, 0]);
    expect(axes[2]).toEqual([0, 0, 1]);
    const map = toRobot({ ...PLACEMENT, frame: "pallet" }, elbot.frames!)!;
    expect(map([100, 50, 200])).toEqual([-500, 300, 200]);
    const turned = toRobot({ frame: null, x: 100, y: 200, z: -400, turn: 90 }, [])!;
    const p = turned([10, 0, 5]);
    expect(p[0]).toBeCloseTo(100);
    expect(p[1]).toBeCloseTo(210);
    expect(p[2]).toBe(-395);
    expect(toRobot({ ...PLACEMENT, frame: "Nope" }, elbot.frames!)).toBeNull();
    expect(outsideReach(elbot, [[0, 1200, 100], [0, 800, 100]])).toBe(1);
  });
});

const job = (over: Partial<Job> = {}): Job => ({
  name: "Cartons",
  key: "A",
  design: design({ kind: "interlock", layers: 3, box: { length: 500, width: 300, height: 200, mass: 5 }, start: "x1y1" }),
  placement: { ...PLACEMENT, frame: "Pallet" },
  toolName: "Gripper",
  tool: TOOL_LINES.arm,
  turnAxis: "none",
  source: { kind: "fixed", point: "PalletPick", ready: { kind: "robot", index: 0, name: "" }, job: "", list: "" },
  moves: { ...MOVES, clear: 750, travelZ: 850 },
  full: { signal: { kind: "plc", index: 2, name: "" }, newPallet: { kind: "none", index: 0, name: "" }, then: "wait" },
  ...over,
});

const points = [{ name: "PalletPick" }, { name: "PalletRaw" }, { name: "PalletChuck" }];

describe("the palletizing program", () => {
  it("is refused while something it needs is missing", () => {
    expect(writeProblem(job(), null, [], points)).toBe("noRobot");
    expect(writeProblem(job(), elbot, elbot.frames!, [])).toBe("point");
    expect(writeProblem(job({ placement: { ...PLACEMENT, frame: "Other" } }), elbot, elbot.frames!, points)).toBe("frame");
    const x3: Robot = { ...elbot, model: "delta-x-3", arm: false, frames: [] };
    expect(writeProblem(job({ placement: PLACEMENT }), x3, [], points)).toBe("turn");
    expect(writeProblem(job({ placement: PLACEMENT, turnAxis: "W" }), x3, [], points)).toBeNull();
    expect(writeProblem(job({ key: "A-1" }), elbot, elbot.frames!, points)).toBe("key");
    expect(writeProblem(job(), elbot, elbot.frames!, points)).toBeNull();
  });

  it("writes the table of places, the count kept over a restart, and the waits", () => {
    const j = job();
    const w = palletProgram(j, elbot, programWords("en"));
    const src = w.source;
    expect(countVar(j)).toBe("PalletA_Done");
    expect(src).toContain('assert(#Checked == 1 OR #robot0.Simulated == 1, "Check the program first, then tick Checked next to Run")');
    expect(src).toMatch(/G07 [^\n]+\nPosition\nAngle\nuseTool\("Gripper"\)/);
    expect(src).toContain('useFrame("Pallet")');
    expect(src).toContain("#PalletA_Box = #PalletA_Done");
    expect(src).toContain("#PalletA_Done = #PalletA_Box + 1");
    expect(src).toContain("WHILE #robot0.I0 == 0");
    expect(src).toContain("#PLC.Out2 = 1");
    expect(src).toContain("WHILE #PalletA_Done >= #PalletA_Total");
    // Both layers in the table, the second turned half a turn.
    const [a, b] = tables(j.design);
    expect(a.length).toBeGreaterThanOrEqual(5);
    expect(src).toContain(`CASE ${a.length - 1}`);
    expect(src).toContain("IF #PalletA_Layer % 2 == 0");
    expect(b[0]).not.toEqual(a[0]);
    expect(src).toContain("G01 X[#PalletA_X] Y[#PalletA_Y] Z[#PalletA_Z]" + " W180 U0 V[#PalletA_PlaceTurn + #PalletA_T] F[#PalletA_Slow]");
    // Each place, its approach and the clear height over it, on 3 layers.
    expect(w.places).toHaveLength(3 * 3 * a.length);
    // The trial: no waits, from 0, ends when full.
    const trial = palletProgram(j, elbot, programWords("en"), true).source;
    expect(trial).toContain("#PalletA_Try = 0");
    expect(trial).not.toContain("WHILE #robot0.I0 == 0");
    expect(trial).toContain("    BREAK");
    expect(trial).not.toContain("#PalletA_Done");
  });

  it("places by numbers on a Delta X 3 with axis W turning boxes", () => {
    const x3: Robot = { ...elbot, id: "robot1", model: "delta-x-3", arm: false, frames: [], workspace: { radius: 170, zMin: -518, zMax: -300 } };
    const j = job({
      design: design({ kind: "column", pallet: { length: 200, width: 120, overhang: 0 }, box: { length: 60, width: 40, height: 20, mass: 0.1 }, layers: 2 }),
      placement: { frame: null, x: -100, y: -60, z: -480, turn: 0 },
      toolName: null,
      tool: TOOL_LINES.x3,
      turnAxis: "W",
      source: { kind: "vision", point: "PalletPick", ready: { kind: "none", index: 0, name: "" }, job: "Belt", list: "Boxes" },
    });
    const src = palletProgram(j, x3, programWords("vi")).source;
    expect(src).toContain("M360 E0");
    expect(src).toContain("#PalletA_RX = #PalletA_PalX + #PalletA_X * #cos(#PalletA_PalTurn) - #PalletA_Y * #sin(#PalletA_PalTurn)");
    expect(src).toContain('detect("Belt", ');
    expect(src).toContain("W[#PalletA_PlaceTurn + #PalletA_PalTurn + #PalletA_T]");
    expect(src).not.toContain("useFrame");
    expect(src).toContain("; Delta X Pallet: Cartons, 2 lớp");
  });

  it("is the fixture the core runs", async () => {
    const src = palletProgram(job(), elbot, programWords("en"), true).source;
    const tend = tendingProgram({ ...TENDING, name: "Lathe", tray: { ...TENDING.tray, columns: 3, rows: 1 } }, elbot, tendingWords("en"), true);
    const resume = palletProgram(
      job({ source: { ...job().source, ready: { kind: "none", index: 0, name: "" } }, full: { signal: { kind: "none", index: 0, name: "" }, newPallet: { kind: "none", index: 0, name: "" }, then: "stop" } }),
      elbot,
      programWords("en"),
    ).source;
    const files: [string, string][] = [
      ["pallet-elbot.gscript", src],
      ["pallet-resume-elbot.gscript", resume],
      ["pallet-tending-elbot.gscript", tend],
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
      expect(fs.existsSync(path) ? fs.readFileSync(path, "utf8") : "", "UPDATE_FIXTURES=1 npx vitest run plugins/pallet").toBe(text);
    }
  });
});

describe("machine tending", () => {
  it("unloads the finished part before it loads the raw one, and keeps its place", () => {
    expect(tendingProblem(TENDING, elbot, points)).toBeNull();
    expect(tendingProblem(TENDING, { ...elbot, arm: false, model: "delta-x-3" }, points)).toBe("notArm");
    expect(tendingProblem({ ...TENDING, start: { kind: "none", index: 0 } }, elbot, points)).toBe("output");
    const src = tendingProgram(TENDING, elbot, tendingWords("en"));
    expect(src).toContain("IF #TendA_InMachine == 1");
    expect(src.indexOf("IF #TendA_InMachine == 1")).toBeLessThan(src.indexOf("; take a raw part"));
    expect(src).toContain("M03 D5 W1");
    expect(src).toContain("WHILE #robot0.I0 == 0");
    expect(src).toContain("#TendA_Slot = #TendA_Slot + 1");
    expect(src).toContain("W180 U0 V0");
  });
});

describe("the scene shown with a try", () => {
  it("puts the boards under the pallet, where the program puts it", () => {
    const j = job({ placement: { frame: null, x: -600, y: 250, z: 0, turn: 90 }, moves: { ...MOVES, pickTurn: 30, placeTurn: 10 } });
    const scene = palletScene(j, [])!;
    const [boards] = scene.boxes!;
    // The pallet's middle, 1200 × 800 turned a quarter turn from the corner.
    expect([boards.x, boards.y, boards.z].map(Math.round)).toEqual([-1000, 850, -BOARDS_MM]);
    expect(boards.size).toEqual([1200, 800, BOARDS_MM]);
    expect(boards.turn).toBe(90);
    expect(scene.carried).toEqual({ size: [500, 300, 200], turn: 20, look: "part" });
    expect(palletScene(job(), [])).toBeNull();
  });

  it("fills the tray of a machine tended with its raw parts", () => {
    const t = { ...TENDING, tray: { ...TENDING.tray, columns: 2, rows: 2, pitchX: 50, pitchY: -60 } };
    const scene = tendingScene(t, [{ name: "PalletRaw", x: 400, y: 100, z: 120 }])!;
    expect(scene.parts!.map((p) => [p.x, p.y, p.z])).toEqual([
      [400, 100, 80],
      [450, 100, 80],
      [400, 40, 80],
      [450, 40, 80],
    ]);
    expect(scene.boxes![0].size).toEqual([100, 120, 15]);
    expect(tendingScene(t, [])).toBeNull();
  });
});

describe("words", () => {
  it("has every key in both languages, in the same order", () => {
    expect(Object.keys(TEXT.vi)).toEqual(Object.keys(TEXT.en));
    for (const [k, v] of Object.entries(TEXT.vi)) expect(v, k).not.toBe("");
  });
});
