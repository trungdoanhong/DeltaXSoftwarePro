import { describe, expect, it } from "vitest";
import type { OutputLevel, VarValue } from "../../api/types";
import { validateGScript } from "../../api/mock/programs/checker";
import { ToyRunner, type RunnerHost } from "../../api/mock/programs/runner";
import { program } from "../../i18n/program";
import { EXAMPLES, exampleSource, pickPositions, vacuumLines, type ExampleRobot } from "./examples";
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

async function run(source: string) {
  const vars = new Map<string, VarValue>();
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
  };
  const result = await new ToyRunner(source, host, { stepDelayMs: 0 }).run();
  return { result, vars, output, sent };
}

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
    expect(vars.get("Tray.Count")).toEqual({ type: "number", value: 12 });
    expect(output.filter((entry) => entry.level === "print")).toHaveLength(4);
  });

  it("the pick-and-place example stops before it sends anything", async () => {
    for (const lang of languages) {
      const { result, sent } = await run(exampleSource("pick", translator(lang), robot));
      expect(result.outcome).toBe("failed");
      expect(sent).toEqual([]);
    }
  });

  it("the pick-and-place example moves once the user confirmed the positions", async () => {
    const source = exampleSource("pick", translator("en"), robot).replace("#Checked = 0", "#Checked = 1");
    const { result, sent } = await run(source);
    expect(result).toEqual({ outcome: "completed" });
    expect(sent[0]).toBe("G28");
    expect(sent).toContain("M03");
    expect(sent).toContain("M05");
    // Every expression was replaced by a number before the line went out.
    expect(sent.every((text) => !/[#[\]]/.test(text))).toBe(true);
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
