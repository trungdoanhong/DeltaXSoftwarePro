import { expect, it } from "vitest";
import { packing } from "../../i18n/packing";
import { answersProblem, DEFAULT_ANSWERS } from "../templates/plan";
import { trayPoints } from "../paths/tray";
import { packingGrid, packingProblem, standardPack, pouchCamera } from "../templates/packing";
import { lineFrame, readyLine, report, schedule, type Incident } from "../templates/packingRun";
import { packingCheck, packingIds, packingLessons, setupFor } from "./packingLessons";
import { decode, grade } from "./progress";

it("separates course marks and provides a reachable objective for every lesson", () => {
  expect(packingIds).toHaveLength(20);
  expect(Object.keys(packing.en)).toEqual(Object.keys(packing.vi));
  for (const l of packingLessons) {
    for (const key of ["title", "task", "why"]) {
      for (const lang of ["en","vi"] as const) expect(packing[lang]["pack." + l.id + "." + key]).toBeTruthy();
    }
    const p = setupFor(l, true);
    if (l.id === 18) p.incident = "normal";
    const run = schedule(p);
    const valid = report(run, run.duration).passed;
    expect(packingCheck(l, p, String(l.answer), valid, true), String(l.id)).toBe("ok");
    expect(packingCheck(l, p, "", valid, true)).not.toBe("ok");
    if (l.run) expect(packingCheck(l, p, String(l.answer), false, true)).not.toBe("ok");
  }
  const data = JSON.stringify(grade(decode(null), 20, "solo", 1));
  expect(decode(data).done).toEqual([]);
  expect(decode(data, packingIds).results[20]).toMatchObject({ independent: true, best: 90 });
});

it("keeps every simulated pocket distinct and moving with its own sensor edge", () => {
  const p = readyLine(standardPack);
  expect(pouchCamera("sim:belt", p).simParts?.parts[0].part).toBe("pouch:40");
  expect(packingProblem({ ...p, columns: 3 })).toBe("fit");
  const crowded = { ...DEFAULT_ANSWERS, packing: { ...p, columns: 3 } };
  expect(answersProblem("pack", crowded, null)).toBe("templates.pack.fit");
  expect(answersProblem("pack", DEFAULT_ANSWERS, null)).toBeNull();
  expect(packingProblem({ ...p, infeed: NaN })).toBe("range");
  const run = schedule(p);
  expect(trayPoints(packingGrid(p)).map(s => s.x)).toEqual([-78,-134]);
  expect(new Set(run.cycles.map(c => c.id)).size).toBe(4);
  expect(report(run, 0).passed).toBe(false);
  for (const c of run.cycles) {
    const taken = lineFrame(run, c.take), released = lineFrame(run, c.drop);
    expect(taken.held).toBe(true);
    expect(taken.bags.some(b => b.id === c.id)).toBe(false);
    expect(released.held).toBe(false);
    expect(released.tip.w).toBeCloseTo(0);
    expect(released.tip.x).toBeCloseTo(run.slots[c.slot].x + p.outfeed*c.drop - c.box*250);
    expect(released.placed.at(-1)!.x).toBeCloseTo(released.tip.x);
  }
  expect(report(run, run.duration)).toMatchObject({ full: 2, good: 4, short: 0, passed: true });
});

it("withholds exam credit for a reversal, lost input, bad tracking or invalid print", () => {
  const p = readyLine(standardPack);
  for (const incident of ["hidden","double","overlap","sensor","vacuum","reverse"] as Incident[]) {
    const run = schedule({ ...p, incident });
    const result = report(run, run.duration);
    expect(result.passed).toBe(false);
    if (incident === "reverse") expect(result.wrong).toBe(1);
    else if (incident === "sensor") expect(run.cycles).toHaveLength(0);
    else if (incident === "vacuum") expect(run.misses).toBe(1);
    else expect(run.cycles.every(c => c.id > 0)).toBe(true);
  }
  for (const flag of ["marked","follow","align"]) {
    const run = schedule({ ...p, [flag]: false });
    expect(report(run, run.duration).passed).toBe(false);
  }
  expect(packingCheck(packingLessons[17], p, "0", true, false)).toBe("recover");
  expect(packingCheck(packingLessons[19], { ...p, rows: 2 }, "2", true, true)).toBe("fail");
});
