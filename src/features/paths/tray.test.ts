import { describe, expect, it } from "vitest";
import { validateGScript } from "../../api/mock/programs/checker";
import { paths } from "../../i18n/paths";
import { program } from "../../i18n/program";
import { listPoints, outOfReach, parseCount, pitch, trayLoop, trayPoints, trayProblem, trayProgram, trayValue, type TraySpec } from "./tray";

const translator = (lang: "en" | "vi") => (key: string, vars?: Record<string, string | number>) => {
  let text = paths[lang][key] ?? program[lang][key];
  if (text === undefined) throw new Error(`missing ${lang} text: ${key}`);
  for (const [name, value] of Object.entries(vars ?? {})) text = text.replaceAll(`{${name}}`, String(value));
  return text;
};

/** A 4 × 6 tray, 20 mm between places, lying square to the robot. */
const tray: TraySpec = {
  first: { x: -50, y: 30, z: -380 },
  rowEnd: { x: 50, y: 30, z: -380 },
  lastRow: { x: -50, y: -30, z: -380 },
  rows: 4,
  columns: 6,
  order: "rows",
};
const workspace = { radius: 170, zMin: -518, zMax: -300, w: null, u: null, v: null };

describe("tray places", () => {
  it("a 4 × 6 tray has 24 places, row by row from the first corner", () => {
    const points = trayPoints(tray);
    expect(points).toHaveLength(24);
    expect(points[0]).toEqual(tray.first);
    expect(points[5]).toEqual(tray.rowEnd);
    expect(points[6]).toEqual({ x: -50, y: 10, z: -380 });
    expect(points[18]).toEqual(tray.lastRow);
    expect(points[23]).toEqual({ x: 50, y: -30, z: -380 });
    expect(points[1].x - points[0].x).toBe(20);
    expect(pitch(tray)).toEqual({ column: 20, row: 20 });
  });

  it("back and forth turns every other row around", () => {
    const points = trayPoints({ ...tray, order: "snake" });
    expect(points[5]).toEqual(tray.rowEnd);
    expect(points[6]).toEqual({ x: 50, y: 10, z: -380 });
    expect(points[11]).toEqual({ x: -50, y: 10, z: -380 });
    expect(points[12]).toEqual({ x: -50, y: -10, z: -380 });
    expect(new Set(points.map((p) => `${p.x},${p.y}`)).size).toBe(24);
  });

  it("follows a tray that is turned and not level", () => {
    const tilted: TraySpec = {
      first: { x: 0, y: 0, z: -400 },
      rowEnd: { x: 30, y: 30, z: -397 },
      lastRow: { x: -20, y: 20, z: -402 },
      rows: 3,
      columns: 4,
      order: "rows",
    };
    const points = trayPoints(tilted);
    expect(points[3]).toEqual(tilted.rowEnd);
    expect(points[8]).toEqual(tilted.lastRow);
    // The far corner is both steps added.
    expect(points[11]).toEqual({ x: 10, y: 50, z: -399 });
    expect(points[5]).toEqual({ x: 0, y: 20, z: -400 });
  });

  it("one row or one column needs only two corners", () => {
    const row = trayPoints({ ...tray, rows: 1, lastRow: tray.first });
    expect(row).toHaveLength(6);
    const column = trayPoints({ ...tray, columns: 1, rowEnd: tray.first });
    expect(column).toHaveLength(4);
    expect(column[3]).toEqual(tray.lastRow);
    expect(trayPoints({ ...tray, rows: 1, columns: 1 })).toEqual([tray.first]);
  });

  it("says what is wrong with corners and counts", () => {
    expect(trayProblem(tray)).toBeNull();
    expect(trayProblem({ ...tray, rows: 0 })).toBe("rows");
    expect(trayProblem({ ...tray, columns: 2.5 })).toBe("columns");
    expect(trayProblem({ ...tray, rows: 100, columns: 100 })).toBe("tooMany");
    expect(trayProblem({ ...tray, rowEnd: tray.first })).toBe("sameRow");
    expect(trayProblem({ ...tray, lastRow: tray.first })).toBe("sameColumn");
    expect(trayProblem({ ...tray, lastRow: { x: 0, y: 30, z: -380 } })).toBe("line");
    expect(trayPoints({ ...tray, rowEnd: tray.first })).toEqual([]);
    expect(parseCount(" 6 ")).toBe(6);
    expect(parseCount("0")).toBeNull();
    expect(parseCount("2.5")).toBeNull();
    expect(parseCount("201")).toBeNull();
  });

  it("counts the places the robot cannot reach, the lift included", () => {
    const points = trayPoints(tray);
    expect(outOfReach(points, workspace)).toBe(0);
    expect(outOfReach(points, null)).toBe(0);
    expect(outOfReach(trayPoints({ ...tray, rowEnd: { x: 200, y: 30, z: -380 } }), workspace)).toBeGreaterThan(0);
    expect(outOfReach(points, workspace, 100)).toBe(24);
  });

  it("is stored as a list of points and read back", () => {
    const value = trayValue(trayPoints(tray));
    expect(value.type).toBe("list");
    expect(listPoints(value)).toHaveLength(24);
    expect(listPoints({ type: "number", value: 1 })).toBeNull();
    expect(listPoints({ type: "list", value: [{ type: "number", value: 1 }] })).toBeNull();
  });
});

describe("tray program text", () => {
  const text = { list: "Tray", rows: 4, columns: 6, lift: 20 };

  it("is valid GScript in both languages", () => {
    for (const lang of ["en", "vi"] as const) {
      for (const source of [trayLoop(translator(lang), text), trayProgram(translator(lang), text)]) {
        expect(validateGScript(source).diagnostics, source).toEqual([]);
      }
    }
  });

  it("walks the list and stops until it is checked", () => {
    const source = trayProgram(translator("en"), text);
    expect(source).toContain("#Checked = 0");
    expect(source).toContain('assert(#Checked == 1, "');
    expect(source).toContain("FOR EACH #Place IN #Tray");
    expect(source).toContain("G01 X[#Place_current_X] Y[#Place_current_Y] Z[#Place_current_Z + #Lift] F[#Speed]");
    expect(source.indexOf("G28")).toBeLessThan(source.indexOf("FOR EACH"));
    // The loop alone carries no speed of its own: it goes into a program that has one.
    expect(trayLoop(translator("en"), text)).not.toContain("F[");
  });
});
