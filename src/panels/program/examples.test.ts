import { describe, expect, it } from "vitest";
import type { OutputLevel, VarValue } from "../../api/types";
import { validateGScript } from "../../api/mock/programs/checker";
import { ToyRunner, type RunnerHost } from "../../api/mock/programs/runner";
import { mockDetect, visionMock } from "../../api/mock/vision";
import { SCENE_ITEMS } from "../../api/mock/vision/scene";
import { program } from "../../i18n/program";
import { EXAMPLES, exampleSource, pickPositions, vacuumLines, visionBeltExample, visionBinExample, visionExample, type ExampleRobot } from "./examples";
import { deviceUse } from "./runGate";

const languages = ["en", "vi"] as const;

const translator = (lang: (typeof languages)[number]) => (key: string, vars?: Record<string, string | number>) => {
  let text = program[lang][key];
  if (text === undefined) throw new Error(`missing ${lang} text: ${key}`);
  for (const [name, value] of Object.entries(vars ?? {})) text = text.replaceAll(`{${name}}`, String(value));
  return text;
};

const workspace = { radius: 170, zMin: -420, zMax: -230, w: null, u: null, v: null };
/** A robot the app knows nothing special about: its vacuum is the plain `M03` / `M05`. */
const robot: ExampleRobot = { workspace, tools: [] };

/** The Delta X 3 of `profiles/delta-x-3.toml`: what the saved copies are written for. */
const deltaX3: ExampleRobot = {
  workspace: { radius: 170, zMin: -518, zMax: -300, w: null, u: null, v: null },
  tools: [{ kind: "vacuum", on: "M03 D4", onValue: null, off: "M05", level: null }],
};

const savedExamples = import.meta.glob<string>("../../../fixtures/gscript/app-examples/*.gscript", {
  query: "?raw",
  import: "default",
  eager: true,
});

async function run(source: string, extra: Partial<RunnerHost> = {}) {
  // The app starts a program that asks for a check only once it has one.
  const vars = new Map<string, VarValue>([["Checked", { type: "number", value: 1 }]]);
  const output: { level: OutputLevel; text: string }[] = [];
  const sent: string[] = [];
  const host: RunnerHost = {
    getVar: (name) => vars.get(name),
    setVar: (name, value) => void vars.set(name, value),
    varNames: () => vars.keys(),
    output: (level, _line, text) => void output.push({ level, text }),
    state: () => undefined,
    send: async (_device, text) => {
      sent.push(text);
      return "Ok";
    },
    ...extra,
  };
  const result = await new ToyRunner(source, host, { stepDelayMs: 0 }).run();
  return { result, vars, output, sent };
}

/** Run as if nobody had ticked the program: its own `assert` stops it. */
const notChecked: Partial<RunnerHost> = { getVar: () => undefined };

describe("example programs", () => {
  it("have a name and a hint in both languages", () => {
    for (const lang of languages) {
      const t = translator(lang);
      for (const example of EXAMPLES) {
        expect(t(example.titleKey)).not.toBe("");
        expect(t(example.hintKey)).not.toBe("");
        expect(t(example.nameKey)).toMatch(/^[^\\/:*?"<>|.]+$/);
      }
    }
  });

  it("keep double quotes out of the texts placed inside strings", () => {
    for (const lang of languages) {
      for (const [key, text] of Object.entries(program[lang])) {
        if (key.startsWith("program.example.")) expect(text, `${lang} ${key}`).not.toContain('"');
      }
    }
  });

  it("pass the checker without a single problem, in both languages", () => {
    for (const lang of languages) {
      for (const example of EXAMPLES) {
        for (const space of [null, robot, deltaX3]) {
          const source = exampleSource(example.id, translator(lang), space);
          expect(validateGScript(source).diagnostics, `${lang} ${example.id}`).toEqual([]);
        }
      }
    }
  });

  it("are the copies that the core's tests check and run", async () => {
    // `crates/deltax-core/tests/e2e.rs` validates these files with the real analyzer and runs
    // them on the simulated robot. After changing an example, regenerate them with
    //   UPDATE_FIXTURES=1 npx vitest run src/panels/program/examples.test.ts
    const env = (globalThis as { process?: { env: Record<string, string | undefined> } }).process?.env ?? {};
    if (env.UPDATE_FIXTURES) {
      // @ts-expect-error -- no Node type definitions in this project; this runs under vitest only
      const { mkdirSync, writeFileSync } = await import("node:fs");
      const dir = new URL("../../../fixtures/gscript/app-examples/", import.meta.url);
      mkdirSync(dir, { recursive: true });
      for (const lang of languages) {
        for (const example of EXAMPLES) {
          writeFileSync(new URL(`${example.id}.${lang}.gscript`, dir), exampleSource(example.id, translator(lang), deltaX3));
        }
      }
      return;
    }
    for (const lang of languages) {
      for (const example of EXAMPLES) {
        const name = `${example.id}.${lang}.gscript`;
        const saved = Object.entries(savedExamples).find(([path]) => path.endsWith(`/${name}`))?.[1];
        expect(saved, name).toBe(exampleSource(example.id, translator(lang), deltaX3));
      }
    }
  });

  it("say truthfully whether they move a robot", () => {
    const t = translator("en");
    for (const example of EXAMPLES) {
      expect(deviceUse(exampleSource(example.id, t, robot)).needsDefault, example.id).toBe(example.moves);
    }
  });

  it("the counting loop runs to the end without a device", async () => {
    const source = exampleSource("count", translator("en")).replace("delay(150)", "delay(0)");
    const { result, vars, output, sent } = await run(source);
    expect(result).toEqual({ outcome: "completed" });
    expect(sent).toEqual([]);
    expect(vars.get("Example_Tray.Count")).toEqual({ type: "number", value: 12 });
    expect(output.filter((entry) => entry.level === "print")).toHaveLength(4);
  });

  it("the pick-and-place example stops before it sends anything until it was checked", async () => {
    for (const lang of languages) {
      const { result, sent } = await run(exampleSource("pick", translator(lang), robot), notChecked);
      expect(result.outcome).toBe("failed");
      expect(sent).toEqual([]);
    }
  });

  it("the pick-and-place example moves once the user confirmed the positions", async () => {
    const source = exampleSource("pick", translator("en"), robot);
    const { result, sent } = await run(source);
    expect(result).toEqual({ outcome: "completed" });
    expect(sent[0]).toBe("G28");
    expect(sent).toContain("M03");
    expect(sent).toContain("M05");
    // Every expression was replaced by a number before the line went out.
    expect(sent.every((text) => !/[#[\]]/.test(text))).toBe(true);
  });
});

describe("the smooth-path example", () => {
  it("stops before it sends anything until the wave is checked", async () => {
    for (const lang of languages) {
      const { result, sent } = await run(exampleSource("smooth", translator(lang), robot), notChecked);
      expect(result.outcome).toBe("failed");
      expect(sent).toEqual([]);
    }
  });

  it("runs the wave twice through many short steps once checked", async () => {
    const source = exampleSource("smooth", translator("en"), robot);
    const { result, sent } = await run(source);
    expect(result).toEqual({ outcome: "completed" });
    expect(sent.every((text) => !/[#[\]]/.test(text))).toBe(true);

    const point = /^G01 X(-?[\d.]+) Y(-?[\d.]+) F([\d.]+)$/;
    const steps = sent.map((text) => point.exec(text)).filter((m): m is RegExpExecArray => m !== null);
    const n = steps.length / 2;
    expect(n).toBeGreaterThan(50);
    const first = steps.slice(0, n);
    const second = steps.slice(n);

    // Every step is short: about 1 mm across, a little more where the wave is steep.
    const all = [[...sent].reverse().find((text) => text.startsWith("G01 X") && text.includes("Z"))!, ...steps.map((m) => m[0])];
    const xy = all.map((text) => [Number(/X(-?[\d.]+)/.exec(text)![1]), Number(/Y(-?[\d.]+)/.exec(text)![1])]);
    for (let i = 1; i < xy.length; i++) {
      expect(Math.hypot(xy[i][0] - xy[i - 1][0], xy[i][1] - xy[i - 1][1])).toBeLessThan(3);
    }

    // The usual way: every step at full speed with a low start/end speed.
    expect(first.every((m) => m[3] === "100")).toBe(true);
    expect(sent.indexOf("M205 S20")).toBeLessThan(sent.indexOf(first[0][0]));

    // The smooth way: start/end speed at the full speed, then only G01 lines, with F rising from
    // slow to full speed and back down.
    const begin = sent.indexOf(second[0][0]);
    const finish = sent.indexOf(second[n - 1][0]);
    expect(sent[begin - 1]).toBe("M205 S100");
    expect(sent.slice(begin, finish + 1).every((text) => text.startsWith("G01 "))).toBe(true);
    const feeds = second.map((m) => Number(m[3]));
    expect(feeds[0]).toBe(15);
    expect(feeds.at(-1)).toBe(10);
    expect(Math.max(...feeds)).toBe(100);
    for (let i = 1; i < feeds.length; i++) expect(Math.abs(feeds[i] - feeds[i - 1])).toBeLessThanOrEqual(5);
    expect(sent.at(-1)).toBe("M205 S20");
  });
});

describe("the glue-on-a-belt example", () => {
  it("stops before it sends anything until the shape is checked", async () => {
    for (const lang of languages) {
      const { result, sent } = await run(exampleSource("glue", translator(lang), robot), notChecked);
      expect(result.outcome).toBe("failed");
      expect(sent).toEqual([]);
    }
  });

  it("follows the belt while it glues, then lets the robot go", async () => {
    const source = exampleSource("glue", translator("en"), robot);
    const { result, sent } = await run(source);
    expect(result).toEqual({ outcome: "completed" });
    expect(sent.every((text) => !/[#[\]]/.test(text))).toBe(true);
    const on = sent.indexOf("SYNC (0, 20, 0)");
    const off = sent.indexOf("SYNC OFF");
    expect(on).toBeGreaterThan(sent.indexOf("G28"));
    // Glue on and off, and the whole rectangle, happen while the robot follows the belt.
    expect(sent.indexOf("M03")).toBeGreaterThan(on);
    expect(sent.indexOf("M05")).toBeLessThan(off);
    expect(sent.slice(sent.indexOf("M03") + 1, sent.indexOf("M05"))).toEqual(["G01 X15", "G01 Y-45", "G01 X-15", "G01 Y-60"]);
    // Released once, by the program itself.
    expect(sent.filter((text) => text === "SYNC OFF")).toHaveLength(1);
    expect(sent.at(-1)).toBe("SYNC OFF");
  });
});

describe("vacuumLines", () => {
  it("uses the lines of the robot's own vacuum", () => {
    expect(vacuumLines(deltaX3.tools)).toEqual({ on: "M03 D4", off: "M05" });
    expect(vacuumLines([])).toEqual({ on: "M03", off: "M05" });
    const source = exampleSource("pick", translator("en"), deltaX3);
    expect(source).toContain("M03 D4");
  });
});

describe("pickPositions", () => {
  it("stays well inside the robot's reach", () => {
    const p = pickPositions(workspace);
    expect(p.x).toBeGreaterThan(0);
    expect(p.x).toBeLessThan(workspace.radius * 0.6);
    expect(p.x % 5).toBe(0);
    expect(p.safeZ).toBeLessThan(workspace.zMax);
    expect(p.partZ).toBeLessThan(p.safeZ);
    expect(p.partZ).toBeGreaterThan(workspace.zMin);
  });

  it("uses zeros when the robot is not known", () => {
    expect(pickPositions(null)).toEqual({ x: 0, safeZ: 0, partZ: 0 });
    expect(pickPositions({ ...workspace, zMax: workspace.zMin })).toEqual({ x: 0, safeZ: 0, partZ: 0 });
  });
});

describe("dictionary", () => {
  it("has every key in both languages, in the same order", () => {
    expect(Object.keys(program.vi)).toEqual(Object.keys(program.en));
  });

  it("has no empty text and keeps the placeholders", () => {
    const holes = (text: string) => (text.match(/\{\w+\}/g) ?? []).sort();
    for (const [key, en] of Object.entries(program.en)) {
      const vi = program.vi[key];
      expect(en.trim(), key).not.toBe("");
      expect(vi.trim(), key).not.toBe("");
      expect(holes(vi), key).toEqual(holes(en));
    }
  });

  it("names both panels", () => {
    for (const lang of languages) {
      expect(program[lang]["panel.program.title"]).toBeTruthy();
      expect(program[lang]["panel.variables.title"]).toBeTruthy();
    }
  });
});

describe("the pick-what-the-camera-sees example", () => {
  const camera: Partial<RunnerHost> = { detect: async (job) => mockDetect(job) };

  it("stops before it takes a picture or sends anything until the positions are checked", async () => {
    await visionMock.visionPractice();
    for (const lang of languages) {
      const { result, sent, vars } = await run(exampleSource("vision", translator(lang), robot), { ...camera, ...notChecked });
      expect(result.outcome).toBe("failed");
      expect(sent).toEqual([]);
      expect(vars.has("VisionLists.Parts")).toBe(false);
    }
  });

  it("goes to every part the practice camera shows, then to the place spot", async () => {
    await visionMock.visionPractice();
    // Without the pauses that let the vacuum grip: 22 of them would take seconds.
    const source = exampleSource("vision", translator("en"), robot)
      .replaceAll("G04 P300", "G04 P0");
    const { result, sent, vars } = await run(source, camera);
    expect(result).toEqual({ outcome: "completed" });
    expect(vars.get("Example_Count")).toEqual({ type: "number", value: 11 });
    expect(sent.every((text) => !/[#[\]]/.test(text))).toBe(true);
    expect(sent.filter((text) => text === "M03")).toHaveLength(11);
    expect(sent.filter((text) => text === "M05")).toHaveLength(11);

    // Each pick is over a part that is really on the table, and no part is picked twice.
    const place = "G01 X0 Y-100";
    const picks = sent
      .filter((text) => /^G01 X\S+ Y\S+$/.test(text) && text !== place)
      .map((text) => [Number(/X(-?[\d.]+)/.exec(text)![1]), Number(/Y(-?[\d.]+)/.exec(text)![1])]);
    expect(picks).toHaveLength(11);
    const clear = SCENE_ITEMS.filter((item) => !item.touching);
    const hit = new Set(picks.map(([x, y]) => clear.findIndex((item) => Math.hypot(item.x - x, item.y - y) < 0.05)));
    expect(hit.has(-1)).toBe(false);
    expect(hit.size).toBe(11);
    expect(sent.filter((text) => text === place)).toHaveLength(11);
  });

  it("asks the job and list it was written for", () => {
    const source = visionExample(translator("en"), robot, { job: "Bolts", list: "Found" });
    expect(source).toContain('detect("Bolts", "Found")');
    expect(source).toContain("#Example_Count = #VisionLists.Found.Count");
    expect(source).toContain('readDetection("Found", #Example_I, "P")');
    expect(validateGScript(source).diagnostics).toEqual([]);
  });

  it("fails with the reason when the job does not exist", async () => {
    const source = visionExample(translator("en"), robot, { job: "Nowhere", list: "Parts" });
    const { result, sent } = await run(source, camera);
    expect(result.outcome).toBe("failed");
    expect(sent).not.toContain("M03");
  });
});

describe("the pick-from-a-moving-belt example", () => {
  /** A camera over a belt at 30 mm/s along X that sees two new parts, already in the window, then nothing. */
  function beltCamera() {
    let pictures = 0;
    const camera: Partial<RunnerHost> = {
      detect: async () => {
        pictures++;
        const part = (x: number, y: number) => ({
          part: 1, name: "Disc", u: 0, v: 0, width: 80, length: 80, angle: null, score: 1, unclear: null,
          x, y, widthMm: 20, lengthMm: 20, angleRobot: null,
        });
        return {
          job: "job-1", list: "BeltParts", frameId: pictures, capturedMs: Date.now(), unclear: 0,
          parts: pictures === 1 ? [part(10, 5), part(-20, -15)] : [],
          time: Date.now() / 1000, belt: [30, 0] as [number, number],
        };
      },
    };
    return camera;
  }

  it("stops before it takes a picture or sends anything until the positions are checked", async () => {
    for (const lang of languages) {
      const { result, sent } = await run(exampleSource("visionBelt", translator(lang), robot), { ...beltCamera(), ...notChecked });
      expect(result.outcome).toBe("failed");
      expect(sent).toEqual([]);
    }
  });

  it("follows each part from the moment of its picture and lets go before placing it", async () => {
    const source = exampleSource("visionBelt", translator("en"), robot)
      .replace("#Example_Parts = 6", "#Example_Parts = 2");
    const { result, sent, vars } = await run(source, beltCamera());
    expect(result).toEqual({ outcome: "completed" });
    expect(vars.get("Example_Picked")).toEqual({ type: "number", value: 2 });
    const syncs = sent.filter((text) => text.startsWith("SYNC"));
    expect(syncs).toHaveLength(4);
    expect(syncs[0]).toMatch(/^SYNC \(30, 0, 0\) AT \d+\.\d{4}$/);
    expect(syncs[1]).toBe("SYNC OFF");
    // The part is reached where waitForPart last saw it (X 10 at the picture, a few
    // milliseconds of 30 mm/s later), at the moment SYNC … AT names: the robot adds the rest.
    const after = sent[sent.indexOf(syncs[0]) + 1];
    const x = Number(/^G01 X([\d.]+) Y5 Z/.exec(after)?.[1]);
    expect(x).toBeGreaterThanOrEqual(10);
    expect(x).toBeLessThan(13);
  });

  it("waits along the axis and window it was written for", () => {
    const source = visionBeltExample(translator("en"), robot, {
      job: "Line 2",
      list: "OnBelt",
      window: { axis: "Y", from: 80, to: -30 },
    });
    expect(source).toContain('detect("Line 2", "OnBelt")');
    expect(source).toContain("#Example_From = 80");
    expect(source).toContain('waitForPart("P", "Y", #Example_From, #Example_To)');
    expect(validateGScript(source).diagnostics).toEqual([]);
  });
});

describe("the pick-from-a-bin example", () => {
  /** A camera over a bin of three boxes: each picture gives the highest one left, then none. */
  function binCamera() {
    const tops = [
      { x: 12, y: -8, z: -355 },
      { x: -30, y: 20, z: -370 },
      { x: 40, y: 35, z: -385 },
    ];
    let pictures = 0;
    const camera: Partial<RunnerHost> = {
      detect: async () => {
        pictures++;
        const top = tops.shift();
        return {
          job: "job-1", list: "Bin", frameId: pictures, capturedMs: Date.now(), unclear: top ? 0 : 1,
          parts: top
            ? [{ part: 1, name: "Box", u: 0, v: 0, width: 100, length: 160, angle: 0, score: 1, unclear: null, x: top.x, y: top.y, z: top.z, widthMm: 25, lengthMm: 40, angleRobot: 0 }]
            : [],
        };
      },
    };
    return camera;
  }

  it("stops before it takes a picture or sends anything until the positions are checked", async () => {
    for (const lang of languages) {
      const source = visionBinExample(translator(lang), robot, { job: "Bin practice", list: "Bin", safeZ: -320 });
      expect(validateGScript(source).diagnostics).toEqual([]);
      const { result, sent } = await run(source, { ...binCamera(), ...notChecked });
      expect(result.outcome).toBe("failed");
      expect(sent).toEqual([]);
    }
  });

  it("takes a new picture for each part, comes down above its top, then onto it, and back over the walls", async () => {
    const source = visionBinExample(translator("en"), robot, { job: "Bin practice", list: "Bin", safeZ: -320 })
      .replaceAll("G04 P300", "G04 P0");
    const { result, sent, vars } = await run(source, binCamera());
    expect(result).toEqual({ outcome: "completed" });
    expect(vars.get("Example_Picked")).toEqual({ type: "number", value: 3 });
    expect(sent.filter((text) => text === "M03")).toHaveLength(3);
    // Over the first box, 20 mm above its top, onto it, then back up above the walls.
    const over = sent.indexOf("G01 X12 Y-8");
    expect(sent.slice(over, over + 5)).toEqual(["G01 X12 Y-8", "G01 Z-335", "G01 Z-355", "M03", "G01 Z-320"]);
    // Every move sideways is made at the travel height.
    let z = Number.NaN;
    for (const text of sent) {
      const down = /^G01 Z(-?[\d.]+)/.exec(text);
      if (down) z = Number(down[1]);
      if (/^G01 X/.test(text)) expect(z).toBe(-320);
    }
  });
});
