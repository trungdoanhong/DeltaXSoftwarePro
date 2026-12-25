// Delta X Paint, painting taught by hand: a recording becomes strokes and a program.
// `fixtures/plugins/paint-hand-elbot.gscript` is the program of `recording()` below; the
// core's tests try it on the simulated Elbot (`crates/deltax-core/tests/plugin_paint.rs`).
// `UPDATE_FIXTURES=1 npx vitest run plugins/paint` writes it again.

import { describe, expect, it } from "vitest";
import { recordingTarget } from "../../../src/features/phone/motion";
import type { Robot, WorkFrame } from "../../sdk";
import { GUN } from "./common";
import { HAND, handProblem, handProgram, handStats, pack, pieces, unpack, sprayRuns, strokesOf, thin, toolAxis, wrap, type Pose, type Recording, type Sample, type V3 } from "./hand";
import { handWords, TEXT } from "./text";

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
  frames: [],
  frameName: null,
};

/**
 * A hand painting over a part on the table (Z 300), the gun 150 mm above it pointing down,
 * sampled 30 times a second with a 0.4 mm tremble: moves to the start, a 200 mm stroke along
 * X at 100 mm/s with the gun turning 30° about Z, a move, then a half circle of radius 60 at
 * 60 mm/s with the gun leaning 10° about X past W 180 (to −170).
 */
export function recording(): Recording {
  const samples: Sample[] = [];
  let t = 0;
  const shake = (i: number): V3 => [0.4 * Math.sin(i * 1.7), 0.4 * Math.cos(i * 2.3), 0.3 * Math.sin(i * 3.1)];
  const add = (p: V3, turn: V3, spray: boolean) => {
    const s = shake(samples.length);
    samples.push({ t: Math.round(t), p: [p[0] + s[0], p[1] + s[1], p[2] + s[2]], turn, spray });
    t += 1000 / 30;
  };
  const dt = 1 / 30;
  // To the start, not spraying.
  for (let i = 0; i <= 30; i++) add([-100 * (i / 30), 700, 450 + 50 * (1 - i / 30)], [180, 0, 0], false);
  // Stroke 1: X −100 → 100 at 100 mm/s, the gun turning 0 → 30° about Z.
  const n1 = Math.round(2 / dt);
  for (let i = 0; i <= n1; i++) add([-100 + (200 * i) / n1, 700, 450], [180, 0, (30 * i) / n1], true);
  // A move between, not spraying.
  for (let i = 1; i <= 20; i++) add([100 - (40 * i) / 20, 700 + (60 * i) / 20, 450], [180, 0, 30 - (30 * i) / 20], false);
  // Stroke 2: a half circle about (0, 760), radius 60, at 60 mm/s; W 180 → 190 (−170).
  const n2 = Math.round((Math.PI * 60) / 60 / dt);
  for (let i = 0; i <= n2; i++) {
    const a = (Math.PI * i) / n2;
    add([60 * Math.cos(a), 760 + 60 * Math.sin(a), 450], [wrap(180 + (10 * i) / n2), 0, 0], true);
  }
  // Away.
  for (let i = 1; i <= 10; i++) add([-60, 760, 450 + 5 * i], [-170, 0, 0], false);
  return { robot: "robot0", tool: "Gun", frame: null, at: Date.UTC(2026, 11, 13, 9, 30), samples };
}

const dist = (a: V3, b: V3) => Math.hypot(a[0] - b[0], a[1] - b[1], a[2] - b[2]);

describe("painting taught by hand", () => {
  it("finds the strokes where Spray was held", () => {
    const rec = recording();
    expect(sprayRuns(rec.samples)).toHaveLength(2);
    const s = { t: 0, p: [0, 0, 0] as V3, turn: null, spray: true };
    // A single sample of Spray is not a stroke; one held to the end is.
    expect(sprayRuns([{ ...s, spray: false }, s, { ...s, spray: false }])).toEqual([]);
    expect(sprayRuns([{ ...s, spray: false }, s, s])).toEqual([[1, 2]]);
  });

  it("smooths the tremble, keeps the shape, and takes the hand's speed", () => {
    const [line, arc] = strokesOf(recording(), HAND);
    // A straight stroke thins to a few points, every one near the line Y 700, Z 450.
    expect(line.poses.length).toBeLessThan(12);
    for (const q of line.poses) {
      expect(Math.abs(q.p[1] - 700)).toBeLessThan(0.6);
      expect(Math.abs(q.p[2] - 450)).toBeLessThan(0.6);
    }
    expect(line.length).toBeGreaterThan(198);
    expect(line.length).toBeLessThan(212);
    expect(line.speed).toBeGreaterThan(95);
    expect(line.speed).toBeLessThan(108);
    // The turn is kept: about 0° at the start, 30° at the end.
    expect(Math.abs(line.poses[0].turn![2])).toBeLessThan(1.5);
    expect(Math.abs(line.poses[line.poses.length - 1].turn![2] - 30)).toBeLessThan(1.5);
    // The half circle keeps enough points to stay within the tolerance, and its radius.
    expect(arc.poses.length).toBeGreaterThan(8);
    for (const q of arc.poses) expect(Math.abs(Math.hypot(q.p[0], q.p[1] - 760) - 60)).toBeLessThan(1.2);
    expect(arc.speed).toBeGreaterThan(55);
    expect(arc.speed).toBeLessThan(65);
    // Past W 180 the turn goes on (unwrapped): 180 → 190, not 180 → −170 the long way.
    expect(arc.poses[arc.poses.length - 1].turn![0]).toBeGreaterThan(188);
  });

  it("keeps a point where only the tool turns", () => {
    const poses: Pose[] = [0, 1, 2, 3, 4].map((i) => ({ p: [i * 10, 0, 0] as V3, turn: [180, 0, i === 2 ? 20 : 0] as V3 }));
    expect(thin(poses, 1).some((q) => q.turn![2] === 20)).toBe(true);
    expect(thin(poses.map((q) => ({ ...q, turn: null })), 1)).toHaveLength(2);
  });

  it("cuts a stroke longer than one path", () => {
    const poses: Pose[] = Array.from({ length: 101 }, (_, i) => ({ p: [i * 10, 0, 0] as V3, turn: null }));
    const parts = pieces({ poses, length: 1000, seconds: 100, speed: 10 });
    expect(parts.length).toBe(3);
    expect(parts[1].poses[0]).toEqual(parts[0].poses[parts[0].poses.length - 1]);
    for (const p of parts) expect(p.length / p.speed).toBeLessThanOrEqual(50);
  });

  it("points the tool's axis as the Elbot turns it", () => {
    const near = (a: V3, b: V3) => expect(dist(a, b)).toBeLessThan(1e-9);
    near(toolAxis([180, 0, 0]), [0, 0, -1]);
    near(toolAxis(null), [0, 0, -1]);
    // Leaning 90° about Y from straight down points it along −X… then V turns that about Z.
    near(toolAxis([180, 90, 0]), [-1, 0, 0]);
    near(toolAxis([180, 90, 90]), [0, -1, 0]);
  });

  it("writes one path a stroke, at the hand's speed, the gun backing off between", () => {
    const rec = recording();
    const text = handProgram(rec, HAND, GUN, elbot, handWords("en"), "2026-12-13 09:30");
    expect(text.match(/^PATH BEGIN /gm)).toHaveLength(2);
    expect(text).toMatch(/^PATH BEGIN F\[\d+(\.\d+)? \* #Paint_Pace \/ 100\] OUT D0 S50 E0$/m);
    expect(text).toContain('useTool("Gun")');
    expect(text).not.toMatch(/#Checked = /);
    expect(text).toContain("G07 X0 Y0 Z0 W0 U-90 R0");
    // Straight down: backing off is up, Z + #Lift, before and after each stroke.
    expect(text).toMatch(/^G01 X-?\d+(\.\d+)? Y\d+(\.\d+)? Z\[\d+(\.\d+)? \+ #Paint_Lift\] W180 U0 V-?\d+(\.\d+)? F\[#Paint_Travel\]$/m);
    // Every turn is written in (−180, 180].
    for (const m of text.matchAll(/ W(-?\d+(?:\.\d+)?)/g)) expect(Math.abs(Number(m[1]))).toBeLessThanOrEqual(180);
    // No F inside a path, and every move of a path is a G01 with all six words.
    const inside = text.split("PATH BEGIN").slice(1).map((p) => p.split("PATH END")[0].split("\n").slice(1).filter(Boolean));
    for (const lines of inside) for (const l of lines) expect(l).toMatch(/^G01 X\S+ Y\S+ Z\S+ W\S+ U\S+ V\S+$/);
  });

  it("says what is missing", () => {
    expect(handProblem(null, HAND, elbot)).toBe("hand.none");
    const rec = recording();
    expect(handProblem(rec, HAND, elbot)).toBeNull();
    expect(handProblem({ ...rec, robot: "robot1" }, HAND, elbot)).toBe("hand.robot");
    expect(handProblem(rec, { ...HAND, pace: 0 }, elbot)).toBe("hand.numbers");
    expect(handProblem({ ...rec, samples: rec.samples.map((s) => ({ ...s, spray: false })) }, HAND, elbot)).toBe("hand.none");
    const stats = handStats(rec, HAND);
    expect(stats.strokes).toBe(2);
    expect(stats.samples).toBe(rec.samples.length);
  });

  it("keeps a recording small and reads it back", () => {
    const rec = recording();
    const back = unpack(JSON.parse(JSON.stringify(pack(rec))))!;
    expect(back.samples).toHaveLength(rec.samples.length);
    expect(dist(back.samples[40].p, rec.samples[40].p)).toBeLessThan(0.01);
    expect(back.samples[40].spray).toBe(true);
    expect(back.samples[0].turn).toEqual([180, 0, 0]);
    // Five minutes at 30 a second fit in the 1 MB the page keeps.
    const long = { ...rec, samples: Array.from({ length: 9000 }, (_, i) => ({ t: i * 33, p: [-123.45, 678.9, 456.78] as V3, turn: [-179.12, 12.34, -98.76] as V3, spray: true })) };
    expect(JSON.stringify(pack(long)).length).toBeLessThan(700_000);
    expect(unpack(null)).toBeNull();
  });

  it("has its words in both languages", () => {
    expect(Object.keys(TEXT.vi)).toEqual(Object.keys(TEXT.en));
    expect(handProgram(recording(), HAND, GUN, elbot, handWords("vi"), "09:30")).toContain("; Delta X Paint: sơn dạy bằng tay lúc 09:30, 2 nét");
  });

  it("keeps old robot samples in robot coordinates and refuses a missing work frame", () => {
    const rec = { ...recording(), frame: "Panel" };
    const saved = pack(rec);
    expect(unpack({ ...saved, local: undefined })?.frame).toBeNull();
    expect(unpack(saved)?.frame).toBe("Panel");
    expect(handProblem(rec, HAND, elbot)).toBe("hand.frame");
  });

  it("is the fixture the core runs", async () => {
    const text = handProgram(recording(), HAND, GUN, elbot, handWords("en"), "2026-12-13 09:30", true);
    interface Fs {
      readFileSync(path: URL, encoding: "utf8"): string;
      writeFileSync(path: URL, text: string): void;
      existsSync(path: URL): boolean;
    }
    // @ts-expect-error -- no Node type definitions in this project; this runs under vitest only
    const fs: Fs = await import("node:fs");
    const update = (globalThis as { process?: { env: Record<string, string | undefined> } }).process?.env.UPDATE_FIXTURES;
    const path = new URL("../../../fixtures/plugins/paint-hand-elbot.gscript", import.meta.url);
    // The same robot poses written in a tilted, translated sheet frame. Both programs
    // must paint the same strokes in robot space on the simulated arm.
    const frame: WorkFrame = { name: "Panel", origin: [-150, 700, 250], xPoint: [250, 700, 250], planePoint: [-150, 873.2, 350] };
    const rec = recording();
    rec.frame = frame.name;
    for (const sample of rec.samples) {
      const [x, y, z] = sample.p;
      const local = recordingTarget({ x, y, z, turn: sample.turn! }, frame, null)!;
      sample.p = [local.x, local.y, local.z];
      sample.turn = local.turn!;
    }
    const framed = handProgram(unpack(pack(rec))!, HAND, GUN, { ...elbot, frames: [frame] }, handWords("en"), "2026-12-13 09:30", true);
    expect(framed).toContain('useFrame("Panel")');
    const panel = new URL("paint-hand-sheet-elbot.gscript", path);
    if (update) fs.writeFileSync(panel, framed);
    expect(fs.existsSync(panel) ? fs.readFileSync(panel, "utf8") : "").toBe(framed);
    if (update) fs.writeFileSync(path, text);
    expect(fs.existsSync(path) ? fs.readFileSync(path, "utf8") : "", "UPDATE_FIXTURES=1 npx vitest run plugins/paint").toBe(text);
  });
});
