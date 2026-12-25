import { describe, expect, it } from "vitest";
import { validateGScript } from "../../api/mock/programs/checker";
import { paths } from "../../i18n/paths";
import { program } from "../../i18n/program";
import { MAX_POINTS, coord, drawingKind, drawingProgram, drawingReach, drawingSeconds, drawingStats, parseDrawing, type DrawOptions } from "./drawing";
import { boundsOf, naturalSize, placeDrawing, type Placement, type Pt } from "./geometry";
import { programPath } from "./programPath";
import { trayPoints, trayProgram, trayValue } from "./tray";

const translator = (lang: "en" | "vi") => (key: string, vars?: Record<string, string | number>) => {
  let text = paths[lang][key] ?? program[lang][key];
  if (text === undefined) throw new Error(`missing ${lang} text: ${key}`);
  for (const [name, value] of Object.entries(vars ?? {})) text = text.replaceAll(`{${name}}`, String(value));
  return text;
};

const files = import.meta.glob<string>("../../../fixtures/paths/*", { query: "?raw", import: "default", eager: true });
const fixture = (name: string) => {
  const found = Object.entries(files).find(([path]) => path.endsWith(`/${name}`))?.[1];
  if (found === undefined) throw new Error(`missing fixture ${name}`);
  return found;
};

/** The Delta X 3 of `profiles/delta-x-3.toml`: what the saved programs are written for. */
const workspace = { radius: 170, zMin: -518, zMax: -300, w: null, u: null, v: null };
const place: Placement = { width: 80, centerX: 0, centerY: 0, rotation: 0, detail: 0.2 };
const options: DrawOptions = { source: "logo.svg", drawZ: -387, travelZ: -377, drawSpeed: 40, travelSpeed: 120, tool: null, belt: null };

const logo = () => placeDrawing(parseDrawing("svg", fixture("logo.svg")), place);
const plate = () => placeDrawing(parseDrawing("dxf", fixture("plate.dxf")), { ...place, width: 60, centerY: -40 });

/** The programs kept as files, so the core's tests can run what this app writes. */
const saved: Record<string, () => string> = {
  "logo.gscript": () => drawingProgram(translator("en"), logo(), options),
  "logo-glue-belt.gscript": () =>
    drawingProgram(translator("en"), logo(), { ...options, tool: { on: "M03 D4", off: "M05" }, belt: { x: 0, y: 3 } }),
  "plate.gscript": () => drawingProgram(translator("vi"), plate(), { ...options, source: "plate.dxf" }),
  "tray.gscript": () => trayProgram(translator("en"), { list: "Tray", rows: 4, columns: 6, lift: 20 }),
  "tray.json": () =>
    `${JSON.stringify(
      trayValue(
        trayPoints({
          first: { x: -50, y: 30, z: -380 },
          rowEnd: { x: 50, y: 30, z: -380 },
          lastRow: { x: -50, y: -30, z: -380 },
          rows: 4,
          columns: 6,
          order: "snake",
        }),
      ),
    )}\n`,
};

describe("drawing files", () => {
  it("are told apart by name, then by how they start", () => {
    expect(drawingKind("Logo.SVG", "")).toBe("svg");
    expect(drawingKind("part.dxf", "")).toBe("dxf");
    expect(drawingKind("noname", '<?xml version="1.0"?><svg viewBox="0 0 1 1"/>')).toBe("svg");
    expect(drawingKind("noname", "  0\nSECTION\n  2\nHEADER\n")).toBe("dxf");
    expect(drawingKind("notes.txt", "hello")).toBeNull();
  });

  it("the sample SVG is read at its size, without its text", () => {
    const drawing = parseDrawing("svg", fixture("logo.svg"));
    expect(drawing.skipped).toEqual({ text: 1 });
    expect(drawing.paths).toHaveLength(5);
    const size = naturalSize(drawing)!;
    expect(size.width).toBeCloseTo(76, 1);
    expect(size.height).toBeCloseTo(56, 1);
    const strokes = logo();
    expect(strokes).toHaveLength(5);
    const b = boundsOf(strokes)!;
    expect([b.minX, b.maxX]).toEqual([-40, 40]);
    expect(b.maxY - b.minY).toBeCloseTo(80 * (56 / 76), 1);
  });

  it("the sample DXF is read in millimetres, without its text", () => {
    const drawing = parseDrawing("dxf", fixture("plate.dxf"));
    expect(drawing.skipped).toEqual({ text: 1 });
    expect(drawing.paths).toHaveLength(5);
    expect(naturalSize(drawing)).toEqual({ width: 60, height: 40 });
  });
});

describe("drawing numbers", () => {
  const strokes: Pt[][] = [
    [
      [0, 0],
      [30, 0],
      [30, 40],
    ],
    [
      [30, 50],
      [0, 50],
    ],
  ];

  it("adds up what is drawn and what is travelled", () => {
    const stats = drawingStats(strokes);
    expect(stats).toEqual({ strokes: 2, points: 5, drawn: 100, travel: 10 });
    // 100 mm at 50 mm/s, 10 mm plus two lifts of 5 mm up and down at 100 mm/s.
    expect(drawingSeconds(stats, 50, 100, 5)).toBeCloseTo(2 + 0.3);
    expect(drawingSeconds(stats, 0, 100, 5)).toBe(0);
  });

  it("checks the reach of the robot", () => {
    expect(drawingReach(strokes, workspace, -387, -377)).toEqual({ outside: 0, height: false });
    expect(drawingReach([[[160, 60], [10, 10]]], workspace, -387, -377).outside).toBe(1);
    expect(drawingReach(strokes, workspace, -387, -290).height).toBe(true);
    expect(drawingReach(strokes, workspace, -520, -377).height).toBe(true);
    expect(drawingReach(strokes, null, 0, 0)).toEqual({ outside: 0, height: false });
  });

  it("writes coordinates short", () => {
    expect([coord(12), coord(12.5), coord(-0.254), coord(-0.001), coord(1e-9)]).toEqual(["12", "12.5", "-0.25", "0", "0"]);
  });
});

describe("drawing program", () => {
  it("is valid GScript in both languages, with a tool and on a belt too", () => {
    for (const lang of ["en", "vi"] as const) {
      for (const extra of [{}, { tool: { on: "M03 D4", off: "M05" } }, { belt: { x: 0, y: 15 } }]) {
        const source = drawingProgram(translator(lang), logo(), { ...options, ...extra });
        expect(validateGScript(source).diagnostics, source).toEqual([]);
      }
    }
  });

  it("stops until it is checked, then homes, draws each stroke and lifts between them", () => {
    const strokes = logo();
    const source = drawingProgram(translator("en"), strokes, options);
    const lines = source.split("\n");
    expect(lines.findIndex((l) => l.startsWith("assert(#Checked == 1"))).toBeLessThan(lines.findIndex((l) => l.startsWith("G28")));
    expect(lines.findIndex((l) => l.startsWith("assert("))).toBeLessThan(lines.findIndex((l) => l.startsWith("G28")));
    expect(lines.filter((l) => l === "G01 Z[#Draw_DrawZ] F[#Draw_DrawF]")).toHaveLength(strokes.length);
    expect(lines.filter((l) => l === "G01 Z[#Draw_TravelZ] F[#Draw_TravelF]")).toHaveLength(strokes.length);
    expect(source).not.toContain("M03");
    expect(source).not.toContain("SYNC");
    expect(lines.length).toBeLessThan(MAX_POINTS);
  });

  it("its moves are the strokes: nothing is drawn on the way between them", () => {
    const strokes = logo();
    const path = programPath(drawingProgram(translator("en"), strokes, options));
    expect(path.unknown).toBe(0);
    const down = path.moves.filter((m) => m.from && m.from.z === -387 && m.to.z === -387);
    expect(down).toHaveLength(strokes.reduce((n, s) => n + s.length - 1, 0));
    const drawn = down.map((m) => [m.to.x, m.to.y]);
    expect(drawn).toEqual(strokes.flatMap((s) => s.slice(1)));
    // Every move that changes X or Y above the paper is at the travel height.
    for (const m of path.moves) {
      if (!m.from || (m.from.x === m.to.x && m.from.y === m.to.y)) continue;
      expect(m.to.z === -387 || (m.from.z === -377 && m.to.z === -377)).toBe(true);
    }
  });

  it("switches the tool for each stroke and follows the belt from the first stroke to the last", () => {
    const strokes = logo();
    const source = drawingProgram(translator("en"), strokes, { ...options, tool: { on: "M03 D4", off: "M05" }, belt: { x: 0, y: 15 } });
    const lines = source.split("\n").map((l) => l.split(";")[0].trim());
    expect(lines.filter((l) => l === "M03 D4")).toHaveLength(strokes.length);
    expect(lines.filter((l) => l === "M05")).toHaveLength(strokes.length);
    const sync = lines.indexOf("SYNC (#Draw_Belt.X, #Draw_Belt.Y, 0)");
    const off = lines.indexOf("SYNC OFF");
    expect(sync).toBeGreaterThan(lines.findIndex((l) => l.startsWith("G28")));
    expect(sync).toBeLessThan(lines.indexOf("G01 Z[#Draw_DrawZ] F[#Draw_DrawF]"));
    expect(off).toBeGreaterThan(lines.lastIndexOf("M05"));
    // The tool goes on only when it is down, and off before it lifts.
    lines.forEach((l, i) => {
      if (l === "M03 D4") expect(lines[i - 1]).toBe("G01 Z[#Draw_DrawZ] F[#Draw_DrawF]");
      if (l === "M05") expect(lines[i + 1]).toBe("G01 Z[#Draw_TravelZ] F[#Draw_TravelF]");
    });
  });

  it("matches the saved programs the core's tests run", async () => {
    // `crates/deltax-core/tests/paths.rs` runs these files on the simulated robot. After
    // changing what the path tools write, regenerate them with
    //   UPDATE_FIXTURES=1 npx vitest run src/features/paths/drawing.test.ts
    const env = (globalThis as { process?: { env: Record<string, string | undefined> } }).process?.env ?? {};
    if (env.UPDATE_FIXTURES) {
      // @ts-expect-error -- no Node type definitions in this project; this runs under vitest only
      const { writeFileSync } = await import("node:fs");
      const dir = new URL("../../../fixtures/paths/", import.meta.url);
      for (const [name, write] of Object.entries(saved)) writeFileSync(new URL(name, dir), write());
      return;
    }
    for (const [name, write] of Object.entries(saved)) expect(fixture(name), name).toBe(write());
  });
});
