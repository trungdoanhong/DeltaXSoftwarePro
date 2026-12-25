// Delta X Touch: where the screen is, the script, the tests, the program and the report.
// `fixtures/plugins/touch-script.gscript` is a program this plugin writes; the core's tests
// run it on the simulated robot (`crates/deltax-core/tests/plugin_touch.rs`).
// `UPDATE_FIXTURES=1 npx vitest run plugins/touch` writes it again.

import { describe, expect, it } from "vitest";
import { validateGScript } from "../../../src/api/mock/programs/checker";
import { MOTION, ONE_DEVICE, deviceOffsets, motionProblems, reach, safeZ, touchProgram, type ProgramTexts, type TouchRequest, type Tray } from "./program";
import { applyAffine, fitAffine, gridReport, lineReport, parseLog, type Stroke } from "./report";
import { cornerPixels, screenFrom, screenProblems, shape, toRobot, type Mark, type Px } from "./screen";
import { NO_KEYBOARD, keyAt, stepPixels, stepProblems, touchCount, untypable, type Keyboard, type Step } from "./steps";
import { enduranceSteps, gridPoints, gridSteps, lineSteps, testLines } from "./tests";
import { TEXT, text } from "./text";
import RECORDER from "../recorder.html?raw";

const [W, H] = [1080, 2400];

/** A phone of 70 × 150 mm lying with its top towards +Y, a little tilted. */
const corners: Mark[] = [
  { px: [0, 0], at: { x: -35, y: 75, z: -400 } },
  { px: [W, 0], at: { x: 35, y: 75, z: -399 } },
  { px: [0, H], at: { x: -35, y: -75, z: -401 } },
];
const screen = screenFrom(corners, W, H)!;
const keyboard: Keyboard = { q: [60, 1700], p: [1020, 1700], space: [540, 2180], enter: null };
const reachX3 = { radius: 170, zMin: -518, zMax: -300 };

function texts(lang: "en" | "vi"): ProgramTexts {
  const t = TEXT[lang];
  const out: Record<string, string> = {};
  for (const key of Object.keys(t)) if (key.startsWith("program.") && !key.startsWith("program.title")) out[key.slice("program.".length)] = t[key as keyof typeof t];
  out.title = text(lang, "program.title.script", { n: script.length, device: "Phone A" });
  out.screen = text(lang, "program.screen", { w: W, h: H });
  return out as unknown as ProgramTexts;
}

const script: Step[] = [
  { kind: "tap", x: 540, y: 1200 },
  { kind: "doubleTap", x: 200, y: 400 },
  { kind: "longPress", x: 800, y: 600, ms: 300 },
  { kind: "swipe", x: 540, y: 1800, x2: 540, y2: 600, ms: 300 },
  { kind: "drag", x: 200, y: 2000, x2: 900, y2: 2000, hold: 200, ms: 400 },
  { kind: "wait", ms: 50 },
  { kind: "type", text: "hi a" },
  { kind: "repeat", times: 2 },
  { kind: "tap", x: 100, y: 100 },
  { kind: "end" },
];

function request(over: Partial<TouchRequest> = {}): TouchRequest {
  return { texts: texts("en"), screen, motion: MOTION, steps: script, keyboard, loops: 1, loopWait: 0, tray: ONE_DEVICE, simulator: "robot0", park: null, ...over };
}

describe("the screen on the robot", () => {
  it("goes through its three corners and follows the tilt", () => {
    expect(screen.a).toEqual({ x: -35, y: 75, z: -400 });
    expect(screen.b).toEqual({ x: 35, y: 75, z: -399 });
    expect(screen.c).toEqual({ x: -35, y: -75, z: -401 });
    const middle = toRobot(screen, [W / 2, H / 2]);
    expect(middle.x).toBeCloseTo(0);
    expect(middle.y).toBeCloseTo(0);
    expect(middle.z).toBeCloseTo(-400);
    expect(toRobot(screen, [W, H]).z).toBeCloseTo(-400);
    const k = shape(screen);
    expect(k.widthMm).toBeCloseTo(70);
    expect(k.heightMm).toBeCloseTo(150);
    expect(k.mirrored).toBe(false);
    expect(k.top - k.bottom).toBeCloseTo(2);
    expect(screenProblems(corners, W, H)).toEqual([]);
  });

  it("is the same from three touches anywhere on it", () => {
    const pixels: Px[] = [[100, 200], [950, 300], [300, 2100]];
    const marks = pixels.map((px) => ({ px, at: toRobot(screen, px) }));
    const again = screenFrom(marks, W, H)!;
    for (const key of ["a", "b", "c"] as const) {
      expect(again[key].x).toBeCloseTo(screen[key].x, 1);
      expect(again[key].y).toBeCloseTo(screen[key].y, 1);
      expect(again[key].z).toBeCloseTo(screen[key].z, 1);
    }
  });

  it("says what cannot be right", () => {
    expect(screenProblems([corners[0], corners[1], { px: [0, H], at: null }], W, H)).toEqual(["missing"]);
    const line: Mark[] = [corners[0], corners[1], { px: [W / 2, 0], at: { x: 0, y: 75, z: -400 } }];
    expect(screenProblems(line, W, H)).toEqual(["line"]);
    // Spots 2 and 3 swapped: the screen comes out mirrored and stretched.
    const swapped: Mark[] = [corners[0], { px: [W, 0], at: corners[2].at }, { px: [0, H], at: corners[1].at }];
    expect(screenProblems(swapped, W, H)).toContain("mirrored");
    const skewed: Mark[] = [corners[0], corners[1], { px: [0, H], at: { x: -15, y: -75, z: -401 } }];
    expect(screenProblems(skewed, W, H)).toContain("skew");
    expect(cornerPixels(W, H)).toEqual([[0, 0], [W, 0], [0, H]]);
  });
});

describe("a touch script", () => {
  it("lays the keys out from q, p and the space bar", () => {
    expect(keyAt(keyboard, "q")).toEqual([60, 1700]);
    expect(keyAt(keyboard, "p")).toEqual([1020, 1700]);
    expect(keyAt(keyboard, " ")).toEqual([540, 2180]);
    // The second row starts half a key to the right, a row lower.
    expect(keyAt(keyboard, "a")).toEqual([113, 1860]);
    expect(keyAt(keyboard, "Z")).toEqual([220, 2020]);
    expect(keyAt(keyboard, "5")).toBeNull();
    expect(keyAt(keyboard, "\n")).toBeNull();
    expect(untypable(keyboard, "hi 5!")).toEqual(["5", "!"]);
    expect(keyAt(NO_KEYBOARD, "a")).toBeNull();
  });

  it("finds what cannot be written", () => {
    expect(stepProblems(script, keyboard, W, H)).toEqual([]);
    const bad: Step[] = [
      { kind: "tap", x: 2000, y: 10 },
      { kind: "swipe", x: 1, y: 1, x2: 2, y2: 2, ms: 0 },
      { kind: "type", text: "ok 7" },
      { kind: "check", job: "", expect: "text", text: "", onFail: "stop", log: false },
      { kind: "end" },
      { kind: "repeat", times: 0 },
    ];
    expect(stepProblems(bad, keyboard, W, H).map((p) => `${p.index}:${p.problem}`)).toEqual(["0:offScreen", "1:time", "2:untypable", "3:noJob", "3:noText", "4:strayEnd", "5:times", "5:unclosed"]);
    expect(stepProblems([{ kind: "type", text: "a" }], NO_KEYBOARD, W, H)[0].problem).toBe("noKeyboard");
  });

  it("counts the touches of a run", () => {
    // tap 1, double 2, long 1, swipe 1, drag 1, "hi a" 4, twice a tap 2.
    expect(touchCount(script, keyboard)).toBe(12);
    expect(stepPixels(script[6], keyboard)).toHaveLength(4);
  });
});

describe("the ready-made tests", () => {
  it("taps a grid row by row, back and forth", () => {
    const points = gridPoints(3, 2, 100, W, H);
    expect(points).toEqual([[100, 100], [540, 100], [980, 100], [980, 2300], [540, 2300], [100, 2300]]);
    expect(gridPoints(1, 1, 0, W, H)).toEqual([[540, 1200]]);
    expect(stepProblems(gridSteps(points), NO_KEYBOARD, W, H)).toEqual([]);
  });

  it("draws lines both ways and the diagonals", () => {
    const lines = testLines(2, 100, W, H);
    expect(lines).toHaveLength(6);
    expect(lines[0]).toEqual({ from: [100, 100], to: [980, 100] });
    expect(lines[1]).toEqual({ from: [980, 2300], to: [100, 2300] });
    expect(lines[5]).toEqual({ from: [980, 100], to: [100, 2300] });
    expect(stepProblems(lineSteps(lines, 1000), NO_KEYBOARD, W, H)).toEqual([]);
  });

  it("taps one spot many times", () => {
    const steps = enduranceSteps([540, 1200], 500, 100);
    expect(steps.map((s) => s.kind)).toEqual(["repeat", "tap", "wait", "end"]);
    expect(touchCount(steps, NO_KEYBOARD)).toBe(500);
  });
});

describe("the program", () => {
  it("passes the app's GScript check in both languages, with a tray and camera checks", () => {
    const tray: Tray = { cols: 2, rows: 2, col: { x: 80, y: 0, z: 0.5 }, row: { x: 0, y: -20, z: 0 } };
    const checks: Step[] = [
      ...script,
      { kind: "check", job: "Home screen", expect: "found", text: "", onFail: "stop", log: true },
      { kind: "check", job: "Label", expect: "text", text: "OK", onFail: "count", log: false },
      { kind: "check", job: "Label", expect: "pass", text: "", onFail: "count", log: false },
    ];
    for (const lang of ["en", "vi"] as const) {
      for (const over of [{}, { tray, steps: checks, park: "TouchPark", loops: 3, loopWait: 500, simulator: null }]) {
        const source = touchProgram(request({ texts: texts(lang), ...over }), -300);
        expect(validateGScript(source).diagnostics, `${lang}\n${source}`).toEqual([]);
      }
    }
  });

  it("stops until checked, except on a simulator, and never pushes deep", () => {
    const lines = touchProgram(request()).split("\n");
    expect(lines.some((l) => l.startsWith("#Checked ="))).toBe(false);
    expect(lines.some((l) => l.startsWith('assert(#Checked == 1 OR #robot0.Simulated == 1, "'))).toBe(true);
    expect(lines.some((l) => l.startsWith('assert(#Touch_Press >= 0 AND #Touch_Press <= 1, "'))).toBe(true);
    expect(lines.findIndex((l) => l.startsWith("assert(#Checked == 1"))).toBeLessThan(lines.findIndex((l) => l.startsWith("G28")));
    const real = touchProgram(request({ simulator: null }));
    expect(real).toContain('assert(#Checked == 1, "');
    expect(touchProgram(request({ simulator: "robot-0" }))).toContain('assert(#Checked == 1, "');
    expect(motionProblems({ ...MOTION, press: 1.5, hover: 1 })).toEqual(["hover", "press"]);
  });

  it("keeps the steps in the screen's pixels", () => {
    const source = touchProgram(request());
    for (const line of ["Tap(540, 1200)", "DoubleTap(200, 400)", "LongPress(800, 600, 300)", "Swipe(540, 1800, 540, 600, 300)", "Drag(200, 2000, 900, 2000, 200, 400)", "G04 P50", "FOR #Touch_Again8 = 1 TO 2", "ENDFOR"]) {
      expect(source.split("\n").map((l) => l.trim())).toContain(line);
    }
    // "hi a": four taps on the keys.
    expect(source).toContain(`; type: "hi a"`);
    expect(source).toContain("#Touch_AX = -35\n#Touch_AY = 75\n#Touch_AZ = -400");
    expect(source.trimEnd().split("\n").slice(-2)[0]).toBe("Away()");
  });

  it("travels above every screen and checks the reach of every device", () => {
    const tray: Tray = { cols: 2, rows: 1, col: { x: 80, y: 0, z: 3 }, row: { x: 0, y: 0, z: 0 } };
    expect(deviceOffsets(tray)).toEqual([{ x: 0, y: 0, z: 0 }, { x: 80, y: 0, z: 3 }]);
    // Highest corner -399, the second device 3 mm higher, hover 5, clearance 20.
    expect(safeZ(screen, tray, MOTION, -300)).toBe(-371);
    expect(safeZ(screen, tray, MOTION, -380)).toBe(-380);
    const base = { screen, motion: MOTION, steps: script, keyboard };
    expect(reach({ ...base, tray: ONE_DEVICE }, reachX3)).toEqual({ outside: 0, height: false });
    expect(reach({ ...base, tray: { ...tray, col: { x: 150, y: 0, z: 0 } } }, reachX3).outside).toBeGreaterThan(0);
    expect(reach({ ...base, tray: ONE_DEVICE }, { ...reachX3, zMax: -398 }).height).toBe(true);
    expect(reach({ ...base, tray: ONE_DEVICE }, null)).toEqual({ outside: 0, height: false });
  });

  it("is the fixture the core runs on the simulated robot", async () => {
    interface Fs {
      readFileSync(path: URL, encoding: "utf8"): string;
      writeFileSync(path: URL, text: string): void;
      existsSync(path: URL): boolean;
    }
    // @ts-expect-error -- no Node type definitions in this project; this runs under vitest only
    const fs: Fs = await import("node:fs");
    const path = new URL("../../../fixtures/plugins/touch-script.gscript", import.meta.url);
    const tray: Tray = { cols: 2, rows: 1, col: { x: 80, y: 0, z: 0.5 }, row: { x: 0, y: 0, z: 0 } };
    const source = touchProgram(request({ tray }), reachX3.zMax);
    const update = (globalThis as { process?: { env: Record<string, string | undefined> } }).process?.env.UPDATE_FIXTURES;
    if (update) fs.writeFileSync(path, source);
    expect(fs.existsSync(path) ? fs.readFileSync(path, "utf8") : "", "UPDATE_FIXTURES=1 npx vitest run plugins/touch").toBe(source);
  });
});

describe("the report", () => {
  const plan = gridPoints(4, 6, 100, W, H);
  const pitch = { x: 70 / W, y: 150 / H };
  const tap = (p: Px): Stroke => ({ points: [p] });

  it("reads the recorder's log, a plain CSV and getevent", () => {
    const recorder = parseLog("type,x,y,t\ndown,100,200,1\nmove,110,210,2\nup,120,220,3\ndown,500,600,9\nup,500,600,10\n")!;
    expect(recorder.format).toBe("recorder");
    expect(recorder.strokes).toEqual([{ points: [[100, 200], [110, 210], [120, 220]] }, { points: [[500, 600], [500, 600]] }]);
    const csv = parseLog("100;200\n300;400\n", 2, 0.5)!;
    expect(csv.format).toBe("csv");
    expect(csv.strokes).toEqual([{ points: [[200, 100]] }, { points: [[600, 200]] }]);
    expect(parseLog("x,y\n10,20\n")!.strokes).toEqual([{ points: [[10, 20]] }]);
    const getevent = parseLog(
      [
        "[ 1.0] /dev/input/event2: EV_ABS ABS_MT_TRACKING_ID 00000001",
        "[ 1.0] /dev/input/event2: EV_ABS ABS_MT_POSITION_X 00000064",
        "[ 1.0] /dev/input/event2: EV_ABS ABS_MT_POSITION_Y 000000c8",
        "[ 1.0] /dev/input/event2: EV_SYN SYN_REPORT 00000000",
        "[ 1.1] /dev/input/event2: EV_ABS ABS_MT_POSITION_X 0000006e",
        "[ 1.1] /dev/input/event2: EV_SYN SYN_REPORT 00000000",
        "[ 1.2] /dev/input/event2: EV_ABS ABS_MT_TRACKING_ID ffffffff",
        "[ 1.2] /dev/input/event2: EV_SYN SYN_REPORT 00000000",
      ].join("\n"),
    )!;
    expect(getevent.format).toBe("getevent");
    expect(getevent.strokes).toEqual([{ points: [[100, 200], [110, 200]] }]);
    expect(parseLog("hello\nworld\n")).toBeNull();
    expect(parseLog("")).toBeNull();
  });

  it("reads what the recorder page writes", () => {
    // The page's header and the names it gives a touch going down, moving and coming up.
    expect(RECORDER).toContain('"type,x,y,t\\n"');
    const types = [...RECORDER.matchAll(/note\("(\w+)"/g)].map((m) => m[1]);
    expect(types).toEqual(["down", "move", "up"]);
    const log = parseLog(`type,x,y,t\n${types.map((type, i) => `${type},${100 + i},200,${i}`).join("\n")}\n`);
    expect(log?.format).toBe("recorder");
    expect(log?.strokes).toEqual([{ points: [[100, 200], [101, 200], [102, 200]] }]);
  });

  it("finds the best fit between two sets of points", () => {
    const from: Px[] = [[0, 0], [100, 0], [0, 100], [100, 100]];
    const to = from.map(([x, y]): Px => [x * 1.01 + 5, y * 0.99 - 3]);
    const fit = fitAffine(from, to)!;
    const [x, y] = applyAffine(fit, [50, 50]);
    expect(x).toBeCloseTo(55.5);
    expect(y).toBeCloseTo(46.5);
    expect(fitAffine(from.slice(0, 2), to.slice(0, 2))).toBeNull();
  });

  it("takes out the error of teaching the screen and keeps the panel's own", () => {
    // Every touch 8 px right and 5 px down (the screen taught a little off), one spot 12 px out.
    const felt = plan.map(([x, y], i): Px => [x + 8 + (i === 7 ? 12 : 0), y + 5]);
    const r = gridReport(plan, felt.map(tap), pitch, 0.4, 90, true);
    expect(r.missed).toBe(0);
    expect(r.extra).toBe(0);
    expect(r.raw!.mean).toBeGreaterThan(0.5);
    expect(r.residual!.max).toBeGreaterThan(0.6);
    expect(r.residual!.mean).toBeLessThan(0.15);
    expect(r.pass).toBe(false);
    const even = gridReport(plan, plan.map(([x, y]) => tap([x + 8, y + 5])), pitch, 0.4, 90, true);
    expect(even.residual!.max).toBeLessThan(0.001);
    expect(even.pass).toBe(true);
    // Judged as measured, the same touches are 0.6 mm off: too far.
    expect(gridReport(plan, plan.map(([x, y]) => tap([x + 8, y + 5])), pitch, 0.4, 90, false).pass).toBe(false);
  });

  it("counts touches not felt and touches felt without a touch", () => {
    const felt = plan.filter((_, i) => i !== 3).map(tap);
    felt.push(tap([540, 1300]));
    const r = gridReport(plan, felt, pitch, 1, 60, true);
    expect(r.missed).toBe(1);
    expect(r.extra).toBe(1);
    expect(r.taps[3].got).toBeNull();
    expect(r.pass).toBe(false);
  });

  it("measures how far a line strays and where it broke", () => {
    const lines = testLines(1, 100, W, H);
    const along = (from: Px, to: Px, bend: number, parts = 20): Px[] =>
      Array.from({ length: parts + 1 }, (_, i) => [from[0] + ((to[0] - from[0]) * i) / parts, from[1] + ((to[1] - from[1]) * i) / parts + (i === parts / 2 ? bend : 0)]);
    const good = lines.map((l) => ({ points: along(l.from, l.to, 0) }));
    const straight = lineReport(lines, good, pitch, 0.5, 90);
    expect(straight.pass).toBe(true);
    expect(straight.worst).toBeLessThan(0.001);
    expect(straight.lines.every((l) => l.pieces === 1 && l.covered > 0.99)).toBe(true);
    // The first line (across) bends 16 px in its middle: 1 mm.
    const bent = [{ points: along(lines[0].from, lines[0].to, 16) }, ...good.slice(1)];
    const strayed = lineReport(lines, bent, pitch, 0.5, 90);
    expect(strayed.lines[0].deviation).toBeCloseTo(1, 1);
    expect(strayed.pass).toBe(false);
    // The same line felt in two pieces, and a touch along no line.
    const pieces = along(lines[0].from, lines[0].to, 0);
    const broken = [{ points: pieces.slice(0, 9) }, { points: pieces.slice(12) }, ...good.slice(1), { points: [[300, 700]] as Px[] }];
    const split = lineReport(lines, broken, pitch, 0.5, 30);
    expect(split.lines[0].pieces).toBe(2);
    expect(split.extra).toBe(1);
    expect(split.pass).toBe(false);
  });
});

describe("the words", () => {
  it("are in English and Vietnamese, with the same keys in the same order", () => {
    expect(Object.keys(TEXT.vi)).toEqual(Object.keys(TEXT.en));
  });
});
