import { describe, expect, it } from "vitest";
import type { OutputLevel, VarValue, WorkerState } from "../../types";
import { evaluate, parseExpression, ScriptError, type Value } from "./expr";
import { ToyRunner, type RunnerHost, type RunnerOptions } from "./runner";
import routes from "../../../../fixtures/gscript/routes.json";
import { SEED_PROGRAMS } from "./seed";
import { legacyExamples } from "./testFixtures";

interface Harness {
  host: RunnerHost;
  vars: Map<string, VarValue>;
  output: { level: OutputLevel; line: number | null; text: string }[];
  sent: { device: string | null; text: string }[];
  states: { state: WorkerState; line: number | null }[];
}

function harness(reply: (device: string | null, text: string) => Promise<string> | string = () => "Ok"): Harness {
  const h: Harness = {
    vars: new Map(),
    output: [],
    sent: [],
    states: [],
    host: {
      getVar: (name) => h.vars.get(name),
      setVar: (name, value) => void h.vars.set(name, value),
      varNames: () => h.vars.keys(),
      output: (level, line, text) => void h.output.push({ level, line, text }),
      state: (state, line) => void h.states.push({ state, line }),
      send: async (device, text) => {
        h.sent.push({ device, text });
        return reply(device, text);
      },
    },
  };
  return h;
}

async function run(source: string, h = harness(), options: RunnerOptions = {}) {
  const result = await new ToyRunner(source, h.host, options).run();
  return { result, ...h };
}

const number = (h: Harness, name: string) => {
  const v = h.vars.get(name);
  return v?.type === "number" ? v.value : undefined;
};

const calc = (text: string, vars: Record<string, Value> = {}) =>
  evaluate(parseExpression(text), {
    getVar: (name) => vars[name],
    call: async (name) => {
      throw new ScriptError("GSR1401", `Unknown function '#${name}'.`);
    },
  });

describe("expressions", () => {
  it("follows the usual precedence, left to right", async () => {
    expect(await calc("6 * 7 + 8 / 2 - 3")).toBe(43);
    expect(await calc("12 / 2 * 3")).toBe(18);
    expect(await calc("10 - 4 - 2")).toBe(4);
    expect(await calc("17 % 5")).toBe(2);
    expect(await calc("[2 + 3] * (4 - 1)")).toBe(15);
    expect(await calc("-2 < -1 OR 0")).toBe(1);
    expect(await calc("2 <= 2 AND 3 > 2")).toBe(1);
    expect(await calc("1 XOR 1")).toBe(0);
    expect(await calc("2 EQ 2")).toBe(1);
    expect(await calc("NOT 0")).toBe(1);
  });

  it("reads variables, text and functions", async () => {
    expect(await calc("#a + 1", { a: 2 })).toBe(3);
    expect(await calc('#name == "ready"', { name: "ready" })).toBe(1);
    expect(await calc('#name != ""', { name: "" })).toBe(0);
    expect(await calc("#sin(90)")).toBeCloseTo(1);
    expect(await calc("#atan2(1,1)")).toBeCloseTo(45);
    expect(await calc("#max(-335, #min(-315, #z - 80))", { z: -220 })).toBe(-315);
    expect(await calc("(2, 3, -300)")).toEqual({ type: "point3", value: { x: 2, y: 3, z: -300 } });
  });

  it("turns arithmetic faults into errors instead of a silent 0", async () => {
    await expect(calc("1 / 0")).rejects.toMatchObject({ code: "GSR1201" });
    await expect(calc("#sqrt(-1)")).rejects.toMatchObject({ code: "GSR1201" });
    await expect(calc("#log(0)")).rejects.toMatchObject({ code: "GSR1201" });
    await expect(calc("#missing + 1")).rejects.toMatchObject({ code: "GSR1101" });
    await expect(calc('"abc" * 2')).rejects.toMatchObject({ code: "GSR1102" });
    await expect(calc("#nope(1)")).rejects.toMatchObject({ code: "GSR1401" });
    expect(() => parseExpression("1 +")).toThrow(ScriptError);
  });
});

describe("toy runner", () => {
  it("loads a virtual batch only through the practice host, without a device command", async () => {
    const h = harness();
    const batches: boolean[] = [];
    h.host.practiceFeed = keep => { batches.push(keep); };
    expect((await run("practiceFeed()", h)).result.outcome).toBe("completed");
    expect((await run("practiceFeed(1)", h)).result.outcome).toBe("failed");
    expect((await run("practiceFeed()")).result.outcome).toBe("failed");
    expect((await run('practiceFeed("keep")', h)).result.outcome).toBe("completed");
    expect((await run('practiceFeed("other")', h)).result.outcome).toBe("failed");
    expect(batches).toEqual([false, true]);
    expect(h.sent).toEqual([]);
  });

  it("gathers a path's moves and sends them at PATH END", async () => {
    const source = [
      "G01 X0 Y600 Z400 F100",
      "PATH BEGIN F40 OUT D2",
      "FOR #i = 1 TO 2",
      "G01 X[#i * 10]",
      "ENDFOR",
      "PATH END",
      "G01 Z450",
    ].join("\n");
    const { result, sent } = await run(source);
    expect(result).toEqual({ outcome: "completed" });
    expect(sent.map((s) => s.text)).toEqual(["G01 X0 Y600 Z400 F100", "G01 X10", "G01 X20", "G01 Z450"]);
    const open = await run("PATH BEGIN F40\nG01 X10");
    expect(open.result).toMatchObject({ outcome: "failed", error: { line: 1 } });
    expect(open.sent).toEqual([]);
    const wait = await run("PATH BEGIN F40\nG04 P10\nPATH END");
    expect(wait.result).toMatchObject({ outcome: "failed", error: { line: 2 } });
  });

  it("walks a list of points with FOR EACH and reads an item by a counter", async () => {
    const h = harness();
    h.vars.set("Tray", {
      type: "list",
      value: [
        { type: "point3", value: { x: 10, y: 20, z: -300 } },
        { type: "point3", value: { x: 30, y: 40, z: -310 } },
      ],
    });
    const source = [
      "FOR EACH #Place IN #Tray",
      "G01 X[#Place_current_X] Y[#Place_current_Y] Z[#Place_current_Z + 5]",
      "ENDFOR",
      "#N = 1",
      "#Second = #Tray.#N.X + #Tray.Count",
    ].join("\n");
    const { result, sent } = await run(source, h);
    expect(result).toEqual({ outcome: "completed" });
    expect(sent.map((s) => s.text)).toEqual(["G01 X10 Y20 Z-295", "G01 X30 Y40 Z-305"]);
    expect(number(h, "Second")).toBe(32);
  });

  it("runs the seeded counting loop to the end", async () => {
    const { result, vars, output, sent, states } = await run(SEED_PROGRAMS[1].source);
    expect(result).toEqual({ outcome: "completed" });
    expect(vars.get("Tray.Count")).toEqual({ type: "number", value: 12 });
    expect(vars.get("Tray.X")).toEqual({ type: "number", value: 75 });
    expect(output.filter((o) => o.text === "Row finished")).toHaveLength(3);
    expect(output[output.length - 1]).toMatchObject({ level: "print", text: "Every place was visited" });
    expect(sent).toEqual([]);
    expect(states.some((s) => s.state === "waitingForTimer")).toBe(true);
    // The running line is reported, 1-based.
    expect(states[0]).toEqual({ state: "running", line: 3 });
  });

  it("runs the seeded pick and place, sending device lines with values filled in", async () => {
    const { result, sent, output } = await run(SEED_PROGRAMS[0].source);
    expect(result).toEqual({ outcome: "completed" });
    expect(sent.map((s) => s.text)).toEqual([
      "G28",
      "G01 Z-300 F200",
      "G01 X-60 Y0",
      "G01 Z-330",
      "M03",
      "G01 Z-300",
      "G01 X60 Y0",
      "G01 Z-330",
      "M05",
      "G01 Z-300",
    ]);
    expect(sent.every((s) => s.device === null)).toBe(true);
    expect(output.map((o) => o.text)).toEqual(["Pick and place finished"]);
  });

  it("passes the legacy language and math conformance programs", async () => {
    const language = await run(legacyExamples["gscript-command-tour/00-language.gcode"]);
    expect(language.result).toEqual({ outcome: "completed" });
    expect(number(language, "Examples.LanguagePassed")).toBe(1);
    expect(number(language, "Examples.Function")).toBe(6);
    expect(number(language, "Examples.Subprogram")).toBe(42);
    expect(language.output.map((o) => o.text)).toEqual(["PASS language"]);

    const math = await run(legacyExamples["gscript-command-tour/01-math.gcode"]);
    expect(math.result).toEqual({ outcome: "completed" });
    expect(number(math, "Examples.MathPassed")).toBe(1);
  });

  it("stops at a failed check and never reaches the next line", async () => {
    const failed = await run(legacyExamples["gscript-command-tour/90-expected-assert-failure.gcode"]);
    expect(failed.result).toMatchObject({ outcome: "failed", error: { code: "GSR1301", line: 2, severity: "error" } });
    expect(failed.vars.has("Examples.Unreachable")).toBe(false);

    const timeout = await run(legacyExamples["gscript-command-tour/91-expected-wait-timeout.gcode"]);
    expect(timeout.result).toMatchObject({ outcome: "failed", error: { code: "GSR1302", line: 2 } });
    expect(timeout.vars.has("Examples.Unreachable")).toBe(false);
  });

  it("reports the line of a runtime error", async () => {
    const { result } = await run("#a = 4\n#b = 0\n\n#c = #a / #b\n#d = 1");
    expect(result).toMatchObject({ outcome: "failed", error: { code: "GSR1201", line: 4, message: "Division by zero." } });
    const missing = await run("G01 X[#Nowhere]");
    expect(missing.result).toMatchObject({ outcome: "failed", error: { code: "GSR1101", line: 1 } });
    expect(missing.sent).toEqual([]);
  });

  it("routes device prefixes, SELECT and send()", async () => {
    const h = harness((_, text) => (text === "Position" ? "31.00,43.00,-291.00" : "Ok"));
    const { result, sent, vars } = await run(
      'robot1 G01 X[10 + 5] F200\nSELECT conveyor0\nM311 50\nsend(robot0, "Position", #Pos, 3000)\n#Z = #Pos.Z\nG04 P5',
      h,
    );
    expect(result).toEqual({ outcome: "completed" });
    expect(sent).toEqual([
      { device: "robot1", text: "G01 X15 F200" },
      { device: "conveyor0", text: "M311 50" },
      { device: "robot0", text: "Position" },
    ]);
    expect(vars.get("Pos")).toEqual({ type: "point3", value: { x: 31, y: 43, z: -291 } });
    expect(vars.get("Z")).toEqual({ type: "number", value: -291 });
  });

  it("reads TO and STEP as keywords only, not inside variable names", async () => {
    const source = "#Path.Steps = 4\n#Sum = 0\nFOR #Path.Step = 1 TO #Path.Steps\n#Sum = #Sum + #Path.Step\nENDFOR\n#Odd = 0\nFOR #To = 1 TO 5 STEP 2\n#Odd = #Odd + 1\nENDFOR";
    const { result, ...h } = await run(source);
    expect(result).toEqual({ outcome: "completed" });
    expect(number(h, "Sum")).toBe(10);
    expect(number(h, "Odd")).toBe(3);
  });

  it("handles SWITCH without fall-through and inline IF", async () => {
    const source = "#k = 2\nSWITCH #k\nCASE 1\n#r = 10\nCASE 2\n#r = 20\nDEFAULT\n#r = 30\nENDSWITCH\nIF #r == 20 THEN #ok = 1";
    const { result, vars } = await run(source);
    expect(result).toEqual({ outcome: "completed" });
    expect(vars.get("r")).toEqual({ type: "number", value: 20 });
    expect(vars.get("ok")).toEqual({ type: "number", value: 1 });
  });

  it("stops an endless loop when asked", async () => {
    const h = harness();
    const runner = new ToyRunner("#n = 0\nWHILE 1\n#n = #n + 1\nENDWHILE\n#after = 1", h.host);
    const pending = runner.run();
    await new Promise((resolve) => setTimeout(resolve, 20));
    runner.stop();
    const result = await pending;
    expect(result.outcome).toBe("stopped");
    expect(number(h, "n")).toBeGreaterThan(10);
    expect(h.vars.has("after")).toBe(false);
  });

  it("stops while waiting for a device", async () => {
    const h = harness(() => new Promise<string>(() => {}));
    const runner = new ToyRunner("G28\n#after = 1", h.host);
    const pending = runner.run();
    await new Promise((resolve) => setTimeout(resolve, 10));
    expect(h.states[h.states.length - 1]).toEqual({ state: "waitingForDevice", line: 1 });
    runner.stop();
    expect(await pending).toEqual({ outcome: "stopped", line: 1 });
  });

  it("ends as faulted on a device timeout and as failed when the device refuses", async () => {
    const timeout = await run("G28\nG01 X1", harness(() => Promise.reject({ code: "timeout", message: "robot0 did not answer" })));
    expect(timeout.result).toMatchObject({ outcome: "faulted", error: { code: "GSR1503", line: 1, message: "robot0 did not answer" } });
    const refused = await run("G28\nG01 X999", harness((_, text) => (text === "G28" ? "Ok" : Promise.reject({ code: "outOfWorkspace", message: "X999 is out of reach" }))));
    expect(refused.result).toMatchObject({ outcome: "failed", error: { code: "GSR1502", line: 2 } });
  });

  it("starts from a given line", async () => {
    const { result, vars } = await run("#a = 1\n#b = 2\n#c = 3", harness(), { fromLine: 2 });
    expect(result).toEqual({ outcome: "completed" });
    expect(vars.has("a")).toBe(false);
    expect(vars.get("c")).toEqual({ type: "number", value: 3 });
  });

  it("reports commands that need the desktop app", async () => {
    const { result } = await run("captureAndDetect(0)");
    expect(result).toMatchObject({ outcome: "failed", error: { code: "GSR1402", line: 1 } });
    const unknown = await run("asert(1)");
    expect(unknown.result).toMatchObject({ outcome: "failed", error: { code: "GSR1401" } });
  });

  it("does not throw on any legacy example", async () => {
    for (const [name, source] of Object.entries(legacyExamples)) {
      const h = harness();
      const runner = new ToyRunner(source, h.host);
      const pending = runner.run();
      setTimeout(() => runner.stop(), 50);
      const result = await pending;
      expect(["completed", "stopped", "failed", "faulted"], name).toContain(result.outcome);
    }
  });
});

describe("which device gets a line", () => {
  // crates/deltax-gscript/tests/runtime_fakes.rs plays the same file on the core.
  it.each(routes)("$about", async ({ device, lines }) => {
    const { sent, result } = await run(lines.map(([line]) => line).join("\n"), harness(), { device });
    expect(result).toEqual({ outcome: "completed" });
    expect(sent.map((s) => s.device ?? device ?? "robot0")).toEqual(lines.flatMap(([, to]) => (to ? [to] : [])));
  });
});
