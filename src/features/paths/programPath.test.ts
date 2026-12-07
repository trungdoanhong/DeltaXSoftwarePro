import { describe, expect, it } from "vitest";
import type { VarEntry, VarValue } from "../../api/types";
import { evaluate, programPath, projectLists, projectNumbers, workHeight } from "./programPath";

const entry = (name: string, value: VarValue): VarEntry => ({ name, value, persistent: true, updatedAt: 0 });
const vars = (...entries: VarEntry[]) => Object.fromEntries(entries.map((e) => [e.name, e]));
const ends = (source: string, ...rest: Parameters<typeof programPath> extends [string, ...infer R] ? R : never) =>
  programPath(source, ...rest).moves.map((m) => [m.to.x, m.to.y, m.to.z]);

describe("expressions", () => {
  const env = new Map([
    ["A", 2],
    ["Part.X", -15],
  ]);
  it("adds, multiplies and reads variables", () => {
    expect(evaluate("1 + 2 * 3", env)).toBe(7);
    expect(evaluate("(1 + 2) * 3", env)).toBe(9);
    expect(evaluate("#Part.X + #A * 10", env)).toBe(5);
    expect(evaluate("-#A", env)).toBe(-2);
    expect(evaluate("#round(2.6) + #min(4, #A) + #sin(90)", env)).toBeCloseTo(6);
    expect(evaluate("1e1 / 4", env)).toBe(2.5);
  });
  it("gives nothing for what it does not know", () => {
    expect(evaluate("#Unknown + 1", env)).toBeNull();
    // Names are matched as written, like the app does.
    expect(evaluate("#a", env)).toBeNull();
    expect(evaluate("#robot0.X", env)).toBeNull();
    expect(evaluate("1 +", env)).toBeNull();
    expect(evaluate("readInput(1)", env)).toBeNull();
    expect(evaluate("1 / 0", env)).toBeNull();
    expect(evaluate("", env)).toBeNull();
  });
});

describe("the path of a program", () => {
  it("follows moves with numbers and with variables set above", () => {
    const path = programPath(["#SafeZ = -340", "G28", "G01 X10 Y-5.5 Z[#SafeZ] F100 ; go", "G1 Z[#SafeZ - 20]", "G00 X[20]"].join("\n"));
    expect(path.unknown).toBe(0);
    expect(path.moves).toEqual([
      { from: null, to: { x: 10, y: -5.5, z: -340 } },
      { from: { x: 10, y: -5.5, z: -340 }, to: { x: 10, y: -5.5, z: -360 } },
      { from: { x: 10, y: -5.5, z: -360 }, to: { x: 20, y: -5.5, z: -360 } },
    ]);
    expect(workHeight(path.moves)).toBe(-360);
    expect(workHeight([])).toBeNull();
  });

  it("starts only once all three coordinates are known, and again after homing", () => {
    expect(ends("G01 X10\nG01 Y5\nG01 Z-300\nG01 X20")).toEqual([
      [10, 5, -300],
      [20, 5, -300],
    ]);
    const path = programPath("G01 X1 Y1 Z-300\nG28\nG01 X5\nG01 X2 Y2 Z-310");
    expect(path.moves).toHaveLength(2);
    expect(path.moves[1].from).toBeNull();
  });

  it("reads taught points and numbers of the project", () => {
    const project = vars(entry("P1", { type: "point3", value: { x: 10, y: 20, z: -350 } }), entry("Lift", { type: "number", value: 15 }));
    expect(ends("G01 X[#P1.X] Y[#P1.y] Z[#P1.Z + #Lift]", projectNumbers(project))).toEqual([[10, 20, -335]]);
  });

  it("walks FOR loops and FOR EACH over a list of points", () => {
    const counted = ["#Z = -300", "FOR #K = 0 TO 2", "    G01 X[#K * 10] Y0 Z[#Z]", "ENDFOR", "FOR #K = 4 TO 0 STEP -2", "    G01 X[#K]", "ENDFOR"];
    expect(ends(counted.join("\n")).map((p) => p[0])).toEqual([0, 10, 20, 4, 2, 0]);

    const project = vars(
      entry("Tray", {
        type: "list",
        value: [
          { type: "point3", value: { x: 0, y: 0, z: -380 } },
          { type: "point3", value: { x: 20, y: 0, z: -380 } },
        ],
      }),
    );
    const each = ["#Lift = 20", "FOR EACH #Place IN #Tray", "    G01 X[#Place_current_X] Y[#Place_current_Y] Z[#Place_current_Z + #Lift]", "    G01 Z[#Place_current_Z]", "ENDFOR"];
    expect(ends(each.join("\n"), projectNumbers(project), projectLists(project))).toEqual([
      [0, 0, -360],
      [0, 0, -380],
      [20, 0, -360],
      [20, 0, -380],
    ]);
    // A list filled while the program runs: its moves are counted, not drawn.
    const unknown = programPath(each.join("\n"));
    expect(unknown.moves).toEqual([]);
    expect(unknown.unknown).toBe(2);
  });

  it("counts what it cannot read and breaks the line there", () => {
    const path = programPath(["G01 X0 Y0 Z-300", "G01 X[#robot0.X + 5]", "G01 X10", "G02 X20 Y0 I5 J0", "G01 X30"].join("\n"));
    expect(path.unknown).toBe(2);
    expect(path.moves.map((m) => [m.from?.x ?? null, m.to.x])).toEqual([
      [null, 0],
      [null, 10],
      [null, 20],
      [20, 30],
    ]);
  });

  it("follows relative moves", () => {
    expect(ends("G01 X0 Y0 Z-300\nG91\nG01 X5\nG01 X5 Z-2\nG90\nG01 X1")).toEqual([
      [0, 0, -300],
      [5, 0, -300],
      [10, 0, -302],
      [1, 0, -302],
    ]);
  });

  it("stops at its limit instead of hanging", () => {
    const path = programPath("G01 X0 Y0 Z0\nFOR #K = 1 TO 1000000\n    G01 X[#K]\nENDFOR");
    expect(path.cut).toBe(true);
    expect(path.moves.length).toBeLessThanOrEqual(20000);
  });

  it("ignores comments, other commands and words that only look like moves", () => {
    expect(ends("; G01 X1 Y1 Z1\nM03\nG04 P300\n#G01 = 5\nlogMessage(\"G01 X9 Y9 Z9\")\nG01 X1 Y2 Z3 ; G01 X7")).toEqual([[1, 2, 3]]);
  });
});
