import { describe, expect, it } from "vitest";
import { readRust } from "../../../testing/rust";
import { validateGScript } from "./checker";
import { PRIMITIVES } from "./reference";
import { SEED_PROGRAMS } from "./seed";
import { legacyExamples } from "./testFixtures";

const codes = (source: string) => validateGScript(source).diagnostics.map((d) => d.code);
const errors = (source: string) => validateGScript(source).diagnostics.filter((d) => d.severity === "error");

describe("mock GScript checker", () => {
  it("accepts the seeded programs without any diagnostic", () => {
    for (const program of SEED_PROGRAMS) {
      expect(validateGScript(program.source), program.name).toEqual({ ok: true, diagnostics: [] });
    }
  });

  it("finds the fixture files", () => {
    expect(Object.keys(legacyExamples).length).toBeGreaterThan(15);
    expect(legacyExamples["gscript-command-tour/00-language.gcode"]).toContain("FOR EACH");
  });

  it("reports no error in the legacy example programs", () => {
    for (const [name, source] of Object.entries(legacyExamples)) {
      const found = errors(source);
      // 13-plugin calls a primitive that only a test plugin registers, and the drafts use
      // commands that were never built: both must be reported, everything else must pass.
      if (name.endsWith("13-plugin.gcode") || name.endsWith(".gscript-draft")) {
        expect(found.every((d) => d.code === "GS1702"), name).toBe(true);
        continue;
      }
      expect(found, name).toEqual([]);
    }
  });

  it("flags the unregistered plugin primitive as an undefined M98 target", () => {
    expect(codes(legacyExamples["gscript-command-tour/13-plugin.gcode"])).toContain("GS1702");
  });

  it("reports unbalanced brackets with the column of the bracket", () => {
    const open = validateGScript("G01 X[#a + 1 F200");
    expect(open.ok).toBe(false);
    expect(open.diagnostics[0]).toMatchObject({ code: "GS1001", line: 1, column: 6, endColumn: 7, severity: "error" });
    expect(codes("G01 X#a + 1] F200")).toEqual(["GS1002"]);
    expect(codes('logMessage("oops)')).toContain("GS1003");
    // Brackets inside text and comments do not count.
    expect(codes('logMessage("[") ; ]')).toEqual([]);
  });

  it("reports blocks that are not closed, at the line that opened them", () => {
    const result = validateGScript("#a = 1\nIF #a > 0\n    FOR #i = 1 TO 3\n        #a = #a + 1\n");
    expect(result.ok).toBe(false);
    expect(result.diagnostics.map((d) => [d.code, d.line])).toEqual([
      ["GS1004", 2],
      ["GS1004", 3],
    ]);
    expect(result.diagnostics[1].message).toContain("ENDFOR");
    expect(codes("WHILE #a < 3\n#a = #a + 1")).toEqual(["GS1004"]);
    expect(codes("FUNCTION F(x)\nRETURN #x")).toEqual(["GS1004"]);
  });

  it("reports closers without an opener and misplaced branches", () => {
    expect(codes("ENDIF")).toEqual(["GS1205"]);
    expect(codes("ENDFOR")).toEqual(["GS1302"]);
    expect(codes("ENDWHILE")).toEqual(["GS1311"]);
    expect(codes("ELSE")).toEqual(["GS1202"]);
    expect(codes("IF #a\nELSE\nELSE\nENDIF")).toEqual(["GS1203"]);
    expect(codes("BREAK")).toEqual(["GS1312"]);
    expect(codes("CASE 1")).toEqual(["GS1321"]);
  });

  it("does not open a block for the one-line IF", () => {
    expect(codes("#a = 1\nIF #a == 1 THEN #a = 2")).toEqual([]);
    expect(codes("WHILE #a < 5\nIF #a == 3 THEN BREAK\n#a = #a + 1\nENDWHILE")).toEqual([]);
  });

  it("reports unknown block keywords with a suggestion", () => {
    const result = validateGScript("IF #a > 1\n#b = 1\nELSEIF #a > 0\n#b = 2\nENDIF");
    expect(result.diagnostics).toHaveLength(1);
    expect(result.diagnostics[0]).toMatchObject({ code: "GS1005", line: 3, column: 1, endColumn: 7 });
    expect(result.diagnostics[0].message).toContain("ELIF");
    expect(codes("WHILE #a\nENDWHLE")).toContain("GS1005");
    expect(codes("FOR #i = 1 TO 2\nENDLOOP")).toContain("GS1005");
    expect(codes("THEN #a = 1")).toEqual(["GS1006"]);
  });

  it("only warns about words that may be device text", () => {
    const result = validateGScript("Position\nEmergency:Stop\nSpin 5");
    expect(result.ok).toBe(true);
    expect(result.diagnostics.map((d) => [d.code, d.line, d.severity])).toEqual([["GS2002", 3, "warning"]]);
  });

  it("reports undefined labels, line numbers and subprograms", () => {
    const label = validateGScript("LABEL TOP\nJUMP BOTTOM");
    expect(label.diagnostics[0]).toMatchObject({ code: "GS1504", line: 2, column: 6, endColumn: 12 });
    expect(codes("LABEL TOP\nJUMP TOP")).toEqual([]);
    expect(codes("JUMP LATER\nLABEL LATER")).toEqual([]);
    expect(codes("IF 1 THEN JUMP NOWHERE")).toEqual(["GS1504"]);
    expect(codes("GOTO 100")).toEqual(["GS1602"]);
    expect(codes("N100 G28\nGOTO 100")).toEqual([]);
    expect(codes("M98 P2000")).toEqual(["GS1702"]);
    expect(codes("LABEL A\nLABEL A")).toEqual(["GS1502"]);
  });

  it("checks the arguments of built-in commands", () => {
    expect(codes("assert()")).toEqual(["GS1914"]);
    expect(codes("M98 Pdelay(1, 2)")).toEqual(["GS1912"]);
    expect(codes('send(robot0, "G28")')).toEqual([]);
    expect(codes("delay(100")).toContain("GS1001");
  });

  it("refuses unknown commands and warns about those this preview cannot run", () => {
    const unknown = validateGScript("asert(#a == 1)");
    expect(unknown.ok).toBe(false);
    expect(unknown.diagnostics[0]).toMatchObject({ code: "GS1922", severity: "error" });
    expect(unknown.diagnostics[0].message).toContain("assert");
    expect(codes("captureAndDetect(0)")).toEqual(["GS2920"]);
    // A user function may be called before it is defined.
    expect(codes("Twice(2)\nFUNCTION Twice(x)\nRETURN #x * 2\nENDFUNCTION")).toEqual([]);
  });

  it("knows the commands the core knows, no more and no fewer", () => {
    const list = (file: string, from: RegExp, word: RegExp) => {
      const text = readRust(file).text;
      const start = from.exec(text)!;
      const at = start.index + start[0].length;
      return [...text.slice(at, text.indexOf("];", at)).matchAll(word)].map((m) => m[1]);
    };
    const core = [
      ...list("crates/deltax-gscript/src/syntax.rs", /static PRIMITIVES: [^=]*=\s*\[/, /primitive!\(\s*"(\w+)"/g),
      ...list("crates/deltax-core/src/vision_ext.rs", /const VISION_NAMES: [^=]*=\s*&?\[/, /"(\w+)"/g),
      ...list("crates/deltax-core/src/tracking_ext.rs", /const NAMES: [^=]*=\s*&?\[/, /"(\w+)"/g),
      ...list("crates/deltax-core/src/arm_ext.rs", /const NAMES: [^=]*=\s*&?\[/, /"(\w+)"/g),
    ];
    expect(PRIMITIVES.map((p) => p.key).sort()).toEqual([...new Set(core)].sort());
  });

  it("reports assignments without a value and device words without a number", () => {
    expect(codes("#a =")).toEqual(["GS1901"]);
    expect(codes("#a")).toEqual(["GS1902"]);
    expect(codes("robot G01 X1")).toEqual(["GS1802"]);
    expect(codes("SELECT robot")).toEqual(["GS1801"]);
    expect(codes("N10 G28\nN10 G28")).toContain("GS1101");
  });

  it("sorts diagnostics by line and warns about an empty program", () => {
    const result = validateGScript("ENDIF\n#a = [1\nJUMP X");
    expect(result.diagnostics.map((d) => d.line)).toEqual([1, 2, 3]);
    expect(validateGScript("").diagnostics).toEqual([]);
    expect(codes("; only a comment")).toEqual(["GS2001"]);
  });
});
