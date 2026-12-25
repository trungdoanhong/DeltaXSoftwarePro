// Tests of the example's logic. Run them with `npm test`; write yours next to your modules.

import { describe, expect, it } from "vitest";
import { DEFAULTS, corners, mm, reachProblems, squareProgram, type ProgramTexts } from "./square";

const texts: ProgramTexts = {
  title: "Square",
  check: "Check it",
  workZ: "work",
  safeZ: "safe",
  speed: "mm/s",
  assert: "Check first",
  home: "home",
};

describe("the square path", () => {
  it("visits the corners from the near left one", () => {
    expect(corners({ ...DEFAULTS, size: 20, x: 10, y: -5 })).toEqual([
      [0, -15],
      [20, -15],
      [20, 5],
      [0, 5],
    ]);
  });

  it("says when it leaves the robot's reach", () => {
    const reach = { radius: 170, zMin: -518, zMax: -300 };
    expect(reachProblems(DEFAULTS, reach)).toEqual([]);
    expect(reachProblems({ ...DEFAULTS, x: 150 }, reach)).toEqual(["outside"]);
    expect(reachProblems({ ...DEFAULTS, z: -290 }, reach)).toEqual(["height"]);
    expect(reachProblems({ ...DEFAULTS, z: -320, lift: 30 }, reach)).toEqual(["height"]);
    expect(reachProblems({ ...DEFAULTS, x: 900 }, null)).toEqual([]);
  });

  it("writes numbers as GScript does", () => {
    expect(mm(-0.001)).toBe("0");
    expect(mm(12.3456)).toBe("12.35");
  });

  it("writes a program that stops until checked, except on a simulator", () => {
    const real = squareProgram(DEFAULTS, texts, null).split("\n");
    expect(real.some((l) => l.startsWith("#Checked ="))).toBe(false);
    expect(real).toContain('assert(#Checked == 1, "Check first")');
    expect(real.indexOf('assert(#Checked == 1, "Check first")')).toBeLessThan(real.findIndex((l) => l.startsWith("G28")));
    const sim = squareProgram(DEFAULTS, texts, "robot0");
    expect(sim).toContain('assert(#Checked == 1 OR #robot0.Simulated == 1, "Check first")');
    // An id that is not a plain name has no variables: the check stays.
    expect(squareProgram(DEFAULTS, texts, "robot-0")).toContain('assert(#Checked == 1, "Check first")');
  });

  it("goes down only over the square and comes back up", () => {
    const lines = squareProgram({ ...DEFAULTS, laps: 2 }, texts, null).trim().split("\n");
    expect(lines.filter((l) => l === "G01 Z[#Square_WorkZ]")).toHaveLength(1);
    expect(lines.at(-1)).toBe("G01 Z[#Square_SafeZ]");
    expect(lines.filter((l) => /^G01 X-?\d+ Y-?\d+$/.test(l))).toHaveLength(8);
  });
});
