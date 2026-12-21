import { expect, it } from "vitest";
import type { PracticeWorld } from "../../api/types";
import { academy } from "../../i18n/academy";
import { shared } from "../../i18n/shared";
import { guide } from "../../i18n/guide";
import { defaultTray, feederSlots } from "../templates/feeder";
import { chapters, course, incidents, shuffle } from "./curriculum";
import { classify, correct, incident, verifyCycle, type Remedy } from "./drills";
import { inspectTray } from "./inspection";
import { decode, grade } from "./progress";
import { replay } from "./replay";

it("links every skill to evidence, both translations and a finite replay", () => {
  expect(new Set(course.map(row => row.skill)).size).toBe(15);
  expect(new Set(course.map(row => row.chapter))).toEqual(new Set(chapters));
  for (const lesson of course) {
    const frames = replay(lesson.id);
    expect(frames.length).toBeGreaterThan(50);
    expect(frames.length).toBeLessThan(1200);
    for (const lang of ["en", "vi"] as const) {
      const dict = { ...shared[lang], ...academy[lang], ...guide[lang] };
      const labels = new Set(frames.map(frame => frame.caption));
      for (const key of [...labels, "learn.concept." + lesson.id, "learn.objective." + lesson.id])
        expect(dict[key], key).toBeTruthy();
    }
    expect(frames.every(f => Object.values(f.lab.tip).every(Number.isFinite))).toBe(true);
  }
  const frames = replay(12);
  expect(frames.some(f => f.lab.queue[0]?.phase === "shake" && f.lab.placed.length === 3)).toBe(true);
  expect(frames.at(-1)?.lab.placed).toHaveLength(6);
  expect(replay(10).at(-1)?.lab.placed).toHaveLength(3);
});

it("keeps old local marks and separates independent passes from guided attempts", () => {
  const old = decode('{"step":5,"done":[2,2,31],"results":{"2":{"best":1000,"attempts":-2}}}');
  expect(old.results[2].attempts).toBe(0);
  expect(old.done).toEqual([2]);
  const first = grade(old, 5, "guided", 2);
  expect(first.results[5]).toMatchObject({ best: 80, independent: false });
  const second = grade(first, 5, "solo", 4);
  expect(second.done).toEqual([2, 5]);
  expect(second.results[5]).toEqual({ best: 80, mistakes: 6, attempts: 2, independent: true });
  expect(decode(JSON.stringify(second))).toEqual(second);
  expect(decode("null").done).toEqual([]);
  expect(decode('{"examPassed":"false"}').examPassed).toBe(false);
  expect(decode('{"examPassed":true}')).toMatchObject({ examPassed: true, done: [] });
  expect(shuffle(["yes", "no"], () => 0)).toEqual(["no", "yes"]);
});

it("rejects a duplicate, a missing slot and incorrect angles even with six releases", () => {
  const tray = { ...defaultTray, rows: 2 };
  const bars = feederSlots(tray).map(p => [p.x, p.y, 180] as [number, number, number]);
  const world = { feeder: bars, holding: [], taken: 6, putDown: 6 } as unknown as PracticeWorld;
  expect(inspectTray(world, tray).passed).toBe(true);
  bars[5] = bars[2];
  bars[0][2] = -12;
  expect(inspectTray(world, tray)).toEqual({ passed: false, cells: ["angle", "ok", "duplicate", "ok", "ok", "missing"] });
});

it("requires a correction, a new measurement and a verified release in every incident", () => {
  const fixes: Remedy[] = ["align", "home", "teach", "isolate", "calibrate", "refill", "exchange"];
  incidents.forEach((kind, i) => {
    const state = incident(kind);
    expect(verifyCycle(correct(state, "inspect")).released).toBe(0);
    const fixed = correct(state, fixes[i]);
    expect(verifyCycle(fixed).released).toBe(0);
    const after = verifyCycle(correct(fixed, "inspect"));
    expect(after).toMatchObject({ released: 1, stock: 2, capacity: 2 });
    expect(verifyCycle(after)).toBe(after);
  });
});

it("rejects both overfitting and false positives in the size lab", () => {
  expect(classify(0, 0).passed).toBe(false);
  expect(classify(0, 1).passed).toBe(true);
  expect(classify(0, 5).falsePositives).toBe(1);
  expect(classify(3, 1).passed).toBe(false);
});
