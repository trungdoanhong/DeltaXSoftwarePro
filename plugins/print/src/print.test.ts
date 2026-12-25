// Delta X Print: geometry, slicing, strategies, the program for each robot and tool, hooks,
// recipes. `fixtures/plugins/print-clay-xs.gscript`, `print-cream-x3.gscript` and
// `print-pla-x2.gscript` are programs this plugin writes; the core's tests run them on the simulated robots
// (`crates/deltax-core/tests/plugin_print.rs`). `UPDATE_FIXTURES=1 npx vitest run plugins/print`
// writes them again.

import { describe, expect, it } from "vitest";
import { offsetLoop, orient, roundCorners, signedArea, type Pt } from "./geom";
import { drawingForm, scaleForm, vesselForm, vesselRadius, VESSEL } from "./forms";
import { build, type RobotInfo } from "./job";
import { DIALECTS, familyOf, PLACEMENT } from "./machine";
import { beadArea, MATERIALS, materialProblems } from "./material";
import { merge, printProgram, splitBeforeEnd } from "./post";
import { hookRuns, liftBefore, stepLines, type Hook } from "./process";
import { preset, readRecipe, PRESETS } from "./recipe";
import { readStl, sliceMesh } from "./stl";
import { programTexts, TEXT } from "./text";
import { TOOL, toolProblems, type Tool } from "./tool";
import { fillLines, plan, STRATEGY, TEXTURE, type P3 } from "./toolpath";

const square = (s: number): Pt[] => [
  [-s, -s],
  [s, -s],
  [s, s],
  [-s, s],
];

function cubeStl(size: number): ArrayBuffer {
  // Twelve triangles, text STL.
  const v = (x: number, y: number, z: number) => `vertex ${x * size} ${y * size} ${z * size}`;
  const quads: [number, number, number][][] = [
    [[0, 0, 0], [1, 0, 0], [1, 1, 0], [0, 1, 0]],
    [[0, 0, 1], [1, 0, 1], [1, 1, 1], [0, 1, 1]],
    [[0, 0, 0], [1, 0, 0], [1, 0, 1], [0, 0, 1]],
    [[0, 1, 0], [1, 1, 0], [1, 1, 1], [0, 1, 1]],
    [[0, 0, 0], [0, 1, 0], [0, 1, 1], [0, 0, 1]],
    [[1, 0, 0], [1, 1, 0], [1, 1, 1], [1, 0, 1]],
  ];
  let text = "solid cube\n";
  for (const [a, b, c, d] of quads) {
    for (const tri of [[a, b, c], [a, c, d]]) text += `facet normal 0 0 0\nouter loop\n${tri.map((p) => v(...p)).join("\n")}\nendloop\nendfacet\n`;
  }
  text += "endsolid cube\n";
  return new TextEncoder().encode(text).buffer as ArrayBuffer;
}

const en = (vars: { n: number; h: string }) => programTexts("en", { name: "Test", robot: "robot0", ...vars });
const xs: RobotInfo = { id: "robot0", model: "delta-x-s-d400", simulated: true, workspace: { radius: 160, zMin: -751, zMax: -568 } };
const x3: RobotInfo = { id: "robot0", model: "delta-x-3", simulated: true, workspace: { radius: 170, zMin: -518, zMax: -300 } };
const x2: RobotInfo = { id: "robot0", model: "delta-x-2", simulated: true, workspace: { radius: 160, zMin: -450, zMax: -235 } };

describe("geometry", () => {
  it("moves a loop into the material, and drops one that closes up", () => {
    const inner = offsetLoop(square(10), 1)!;
    expect(Math.abs(signedArea(inner))).toBeCloseTo(18 * 18, 3);
    expect(offsetLoop(square(10), 11)).toBeNull();
  });

  it("walks outer loops counter-clockwise and holes clockwise", () => {
    const [outer, hole] = orient([[...square(10)].reverse(), square(3)]);
    expect(signedArea(outer)).toBeGreaterThan(0);
    expect(signedArea(hole)).toBeLessThan(0);
    // A hole moved into the material grows.
    expect(Math.abs(signedArea(offsetLoop(hole, 1)!))).toBeCloseTo(8 * 8, 3);
  });

  it("fills a square with lines a bead apart, and leaves a hole empty", () => {
    expect(fillLines([square(10)], 2, 0)).toHaveLength(10);
    const lines = fillLines(orient([square(10), square(3)]), 2, 0);
    expect(lines.every(([a, b]) => !(Math.abs((a[0] + b[0]) / 2) < 3 && Math.abs(a[1]) < 3))).toBe(true);
  });

  it("rounds corners", () => {
    const r = roundCorners({ points: square(10), closed: true }, 3);
    expect(r.points.length).toBeGreaterThan(4);
    expect(Math.max(...r.points.map(([x, y]) => Math.hypot(x, y)))).toBeLessThan(Math.hypot(10, 10) - 1);
  });
});

describe("forms", () => {
  it("cuts an STL cube into one square", () => {
    const mesh = readStl(cubeStl(20));
    expect(mesh.bounds).toEqual([
      [0, 0, 0],
      [20, 20, 20],
    ]);
    const loops = sliceMesh(mesh, 10);
    expect(loops).toHaveLength(1);
    expect(Math.abs(signedArea(loops[0]))).toBeCloseTo(400, 6);
    expect(() => readStl(new TextEncoder().encode("hello").buffer as ArrayBuffer)).toThrow();
  });

  it("makes a vessel widest where it bellies", () => {
    const v = { ...VESSEL, bottom: 30, top: 30, belly: 10, bellyAt: 0.5 };
    expect(vesselRadius(v, 0.5)).toBeCloseTo(40);
    expect(vesselRadius(v, 0)).toBeCloseTo(30);
    const [loop] = vesselForm(v).slice(v.height / 2);
    expect(Math.max(...loop.points.map(([x, y]) => Math.hypot(x, y)))).toBeCloseTo(40, 1);
  });

  it("prints a part that shrinks larger", () => {
    const f = scaleForm(vesselForm({ ...VESSEL, bottom: 30, top: 30, belly: 0 }), 1 / (1 - 0.12));
    expect(f.height).toBeCloseTo(VESSEL.height / 0.88);
    expect(Math.hypot(...f.slice(10)[0].points[0])).toBeCloseTo(30 / 0.88, 1);
  });

  it("stacks a drawing's strokes into walls", () => {
    const f = drawingForm([[[0, 0], [10, 0], [10, 10], [0, 0]], [[20, 0], [30, 0]]], 5);
    const [closed, open] = f.slice(2);
    expect(closed.closed).toBe(true);
    expect(open.closed).toBe(false);
  });
});

describe("strategies", () => {
  const bead = { width: 3.6, layer: 1.8, first: 1.5, firstFlow: 1.2 };
  const form = vesselForm({ ...VESSEL, height: 20, bottom: 30, top: 30, belly: 0 });

  it("spirals: solid bottom layers, then one stroke that only goes up", () => {
    const tp = plan(form, { ...STRATEGY, kind: "spiral", bottom: 2 }, bead, []);
    expect(tp.layers[0].runs.some((r) => r.kind === "fill")).toBe(true);
    const spiral = tp.layers.filter((l) => l.runs[0]?.kind === "spiral");
    expect(spiral.length).toBeGreaterThan(5);
    const zs = spiral.flatMap((l) => l.runs[0].points.map((p) => p[2]));
    expect(zs.every((z, i) => i === 0 || z >= zs[i - 1] - 1e-9)).toBe(true);
    expect(spiral.slice(1).every((l) => l.runs[0].joined)).toBe(true);
    expect(tp.layers[0].flow).toBe(1.2);
  });

  it("lays level layers with two walls and a zig-zag bottom", () => {
    const tp = plan(form, { ...STRATEGY, kind: "layers", walls: 2, bottom: 1 }, bead, []);
    expect(tp.layers[0].runs.filter((r) => r.kind === "wall")).toHaveLength(2);
    expect(tp.layers[0].runs.some((r) => r.kind === "fill")).toBe(true);
    expect(tp.layers[1].runs.every((r) => r.kind === "wall")).toBe(true);
    // The second wall starts a bead from the first: the layer is one stroke.
    expect(tp.layers[1].runs[1].joined).toBe(true);
  });

  it("puts a texture on the wall, from its height up", () => {
    const tex = { ...TEXTURE, amplitude: 2, waves: 12, from: 5 };
    const tp = plan(form, { ...STRATEGY, kind: "layers", walls: 1, bottom: 0 }, bead, [tex]);
    const radii = (i: number) => tp.layers[i].runs[0].points.map((p) => Math.hypot(p[0], p[1]));
    const spread = (r: number[]) => Math.max(...r) - Math.min(...r);
    expect(spread(radii(0))).toBeLessThan(0.1);
    expect(spread(radii(5))).toBeGreaterThan(3.5);
  });
});

describe("the program", () => {
  const points: P3[] = [
    [0, 0, 1],
    [0.01, 0, 1],
    [0.02, 0, 1],
    [10, 0, 1],
  ];

  it("merges steps too short for the axis and cuts the flow before the end", () => {
    expect(merge(points, 1)).toEqual([points[0], points[3]]);
    const { flow, dry } = splitBeforeEnd([[0, 0, 0], [10, 0, 0]], 3);
    expect(flow[flow.length - 1][0]).toBeCloseTo(7);
    expect(dry[dry.length - 1][0]).toBe(10);
  });

  it("switches outputs the way each robot does", () => {
    const valve: Tool = { ...TOOL, kind: "valve", valve: 2 };
    const r = preset("cream", "Star");
    const on = (robot: RobotInfo) => build({ recipe: { ...r, tool: valve }, placement: { ...PLACEMENT, bedZ: robot.workspace!.zMin + 10 }, robot, mesh: null, strokes: null, texts: en });
    expect(on(x3).printed!.source).toMatch(/\nM03 D2\n/);
    expect(on(x3).printed!.source).toMatch(/\nM05 D2\n/);
    expect(on(xs).printed!.source).toMatch(/\nM03 D2 W1\n/);
    const twoOnX2 = on(x2);
    expect(twoOnX2.problems.map((p) => p.key)).toContain("problem.valveNumber");
  });

  it("moves an extruder axis with the path on a Delta X S, and homes after preparing a Delta X 2", () => {
    const clay = build({ recipe: preset("clay", "Vase"), placement: { ...PLACEMENT, bedZ: -745 }, robot: xs, mesh: null, strokes: null, texts: en });
    expect(clay.problems).toEqual([]);
    expect(clay.printed!.source).toMatch(/W\[#Print_E0 \+ [\d.]+ \* #Print_Flow\] F\[#Print_F\]/);
    const pla = build({ recipe: preset("pla", "Box"), placement: { ...PLACEMENT, bedZ: -445 }, robot: x2, mesh: null, strokes: null, texts: en });
    expect(pla.problems).toEqual([]);
    const s = pla.printed!.source;
    expect(s.indexOf("M360 E4")).toBeLessThan(s.indexOf("G28"));
    expect(s).toContain("M109 S205");
    expect(s).toContain("M104 S0");
    // An axis tool on a Delta X 3 is refused: its W is a servo.
    const onX3 = build({ recipe: preset("clay", "Vase"), placement: PLACEMENT, robot: x3, mesh: null, strokes: null, texts: en });
    expect(onX3.problems.map((p) => p.key)).toContain("problem.noAxis");
  });

  it("refuses a part the robot does not reach", () => {
    const r = build({ recipe: preset("clay", "Vase"), placement: { ...PLACEMENT, x: 150, bedZ: -745 }, robot: xs, mesh: null, strokes: null, texts: en });
    expect(r.problems.map((p) => p.key)).toContain("problem.outside");
    const tall = build({ recipe: { ...preset("clay", "Vase"), vessel: { ...VESSEL, height: 300 } }, placement: { ...PLACEMENT, bedZ: -745 }, robot: xs, mesh: null, strokes: null, texts: en });
    expect(tall.problems.map((p) => p.key)).toContain("problem.high");
  });

  it("stops until checked, except on the simulated robot it was written for", () => {
    const r = build({ recipe: preset("cream", "Star"), placement: { ...PLACEMENT, bedZ: -500 }, robot: x3, mesh: null, strokes: null, texts: en });
    expect(r.printed!.source).toContain("assert(#Checked == 1 OR #robot0.Simulated == 1,");
    const real = build({ recipe: preset("cream", "Star"), placement: { ...PLACEMENT, bedZ: -500 }, robot: { ...x3, simulated: false }, mesh: null, strokes: null, texts: en });
    expect(real.printed!.source).toContain("assert(#Checked == 1,");
  });

  it("checks tools against the robot", () => {
    expect(toolProblems({ ...TOOL, kind: "pwm", valve: null, pwm: 3 }, "x3")).toContain("pwmNumber");
    expect(toolProblems({ ...TOOL, kind: "axis" }, "x3")).toContain("noAxis");
    expect(toolProblems({ ...TOOL, kind: "valve", valve: 7 }, "xs")).toEqual([]);
    expect(toolProblems({ ...TOOL, kind: "custom", lines: { start: "M03 {nozzle}" } }, "xs")).toContain("placeholder");
    expect(familyOf("delta-x-s-d800")).toBe("xs");
  });
});

describe("hooks", () => {
  const lift: Hook = { at: "layerEnd", every: 10, from: 10, enabled: true, steps: [{ kind: "lift", device: "slider0", mm: 50, start: 0 }] };

  it("run every few layers, and lifting lowers the bed for the layers after", () => {
    expect(hookRuns(lift, 10)).toBe(true);
    expect(hookRuns(lift, 15)).toBe(false);
    expect(liftBefore([lift], 10)).toBe(0);
    expect(liftBefore([lift], 11)).toBe(50);
    expect(liftBefore([lift], 21)).toBe(100);
    const lines = stepLines(lift.steps[0], DIALECTS.xs, "robot0", en({ n: 1, h: "1" }));
    expect(lines).toContain("slider0 M322 [#LiftAt]");
    expect(lines).toContain("#BedZ = #BedZ - 50");
  });

  it("keep the names the user's steps write, and mean ours where a name is ours", () => {
    const tp = plan(vesselForm({ ...VESSEL, height: 3 }), { ...STRATEGY, kind: "layers", walls: 1, bottom: 0 }, { width: 2, layer: 1, first: 1, firstFlow: 1 }, []);
    const hook: Hook = {
      at: "layerEnd", every: 1, from: 1, enabled: true,
      steps: [{ kind: "set", name: "TellTheOther", value: "1" }, { kind: "set", name: "SpeedScale", value: "0.5" }, { kind: "gscript", text: "#PLC.Out3 = 1" }],
    };
    const { source } = printProgram({ texts: en({ n: 3, h: "3" }), toolpath: tp, material: MATERIALS.cream, tool: TOOL, family: "xs", robot: "robot0", simulated: false, placement: PLACEMENT, hooks: [hook], workspace: null });
    expect(source).toMatch(/^#TellTheOther = 1$/m);
    expect(source).toMatch(/^#Print_SpeedScale = 0.5$/m);
    expect(source).toMatch(/^#PLC.Out3 = 1$/m);
  });

  it("wait for an input the robot's way", () => {
    const lines = stepLines({ kind: "input", pin: 1, value: 1, timeout: 30 }, DIALECTS.x3, "robot0", en({ n: 1, h: "1" }));
    expect(lines).toContain("M07 I1");
    expect(lines).toContain("WHILE #robot0.I1 != 1");
  });

  it("stop a spiral's flow around a step that waits", () => {
    const r = preset("clay", "Vase");
    const wait: Hook = { at: "layerEnd", every: 5, from: 5, enabled: true, steps: [{ kind: "wait", seconds: 10 }] };
    const plain = build({ recipe: r, placement: { ...PLACEMENT, bedZ: -745 }, robot: xs, mesh: null, strokes: null, texts: en });
    const waiting = build({ recipe: { ...r, hooks: [wait] }, placement: { ...PLACEMENT, bedZ: -745 }, robot: xs, mesh: null, strokes: null, texts: en });
    const travels = (s: string) => s.split("\n").filter((l) => /F\[#Print_Travel\]/.test(l)).length;
    expect(travels(waiting.printed!.source)).toBeGreaterThan(travels(plain.printed!.source));
    expect(waiting.printed!.source).toContain("G04 P10000");
  });
});

describe("recipes and words", () => {
  it("has every preset, and reads back what it copies", () => {
    for (const id of PRESETS) expect(preset(id, id).name).toBe(id);
    const r = preset("mortar", "Column");
    expect(readRecipe(JSON.stringify(r), "x")).toEqual(r);
    expect(() => readRecipe("{}", "x")).toThrow();
  });

  it("knows the bead and the materials' ranges", () => {
    expect(beadArea(4, 2)).toBeCloseTo(2 * 2 + Math.PI);
    for (const m of Object.values(MATERIALS)) expect(materialProblems(m)).toEqual([]);
  });

  it("has the same words in both languages", () => {
    expect(Object.keys(TEXT.vi)).toEqual(Object.keys(TEXT.en));
  });
});

describe("fixtures", () => {
  const fixtures: [string, ReturnType<typeof build>][] = [
    ["print-clay-xs.gscript", build({ recipe: { ...preset("clay", "Vase"), vessel: { ...preset("clay", "Vase").vessel, height: 12, top: 41, belly: 0 } }, placement: { ...PLACEMENT, bedZ: -745 }, robot: xs, mesh: null, strokes: null, texts: en })],
    ["print-cream-x3.gscript", build({ recipe: preset("cream", "Star"), placement: { ...PLACEMENT, x: 20, bedZ: -500 }, robot: x3, mesh: null, strokes: null, texts: en })],
    ["print-pla-x2.gscript", build({ recipe: { ...preset("pla", "Box"), vessel: { ...preset("pla", "Box").vessel, height: 1 } }, placement: { ...PLACEMENT, y: -10, bedZ: -390 }, robot: x2, mesh: null, strokes: null, texts: en })],
  ];
  for (const [name, result] of fixtures) {
    it(`is the fixture ${name} the core runs on the simulated robot`, async () => {
      expect(result.problems).toEqual([]);
      interface Fs {
        readFileSync(path: URL, encoding: "utf8"): string;
        writeFileSync(path: URL, text: string): void;
        existsSync(path: URL): boolean;
      }
      // @ts-expect-error -- no Node type definitions in this project; this runs under vitest only
      const fs: Fs = await import("node:fs");
      const path = new URL(`../../../fixtures/plugins/${name}`, import.meta.url);
      const source = result.printed!.source;
      const update = (globalThis as { process?: { env: Record<string, string | undefined> } }).process?.env.UPDATE_FIXTURES;
      if (update) fs.writeFileSync(path, source);
      expect(fs.existsSync(path) ? fs.readFileSync(path, "utf8") : "", "UPDATE_FIXTURES=1 npx vitest run plugins/print").toBe(source);
    });
  }

  it("writes a program for a plain toolpath without a robot's reach", () => {
    const tp = plan(vesselForm({ ...VESSEL, height: 3 }), { ...STRATEGY, kind: "layers", walls: 1, bottom: 0 }, { width: 2, layer: 1, first: 1, firstFlow: 1 }, []);
    const out = printProgram({ texts: en({ n: 3, h: "3" }), toolpath: tp, material: MATERIALS.cream, tool: TOOL, family: "xs", robot: "robot0", simulated: false, placement: PLACEMENT, hooks: [], workspace: null });
    expect(out.reach.outside).toBe(0);
    expect(out.source).toContain("G01 Z[#Print_BedZ + ");
  });
});
