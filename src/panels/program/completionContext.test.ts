import { describe, expect, it } from "vitest";
import type { ReferenceItem, VarEntry } from "../../api/types";
import { findVariable, referenceAt } from "./completion";
import { completionSpot, documentNames, normalizeCode } from "./completionContext";

describe("completionSpot", () => {
  it("offers statements at the start of a line", () => {
    expect(completionSpot("")).toMatchObject({ kind: "statement", from: 0, prefix: "" });
    expect(completionSpot("  de")).toMatchObject({ kind: "statement", from: 2, prefix: "de" });
    expect(completionSpot("N10 G")).toMatchObject({ kind: "statement", from: 4, prefix: "G" });
    expect(completionSpot("IF #a > 1 THEN lo")).toMatchObject({ kind: "statement", prefix: "lo" });
  });

  it("offers variables after #", () => {
    expect(completionSpot("#")).toMatchObject({ kind: "variable", from: 0, prefix: "" });
    expect(completionSpot("G01 X[#Pick.")).toMatchObject({ kind: "variable", from: 6, prefix: "Pick." });
    expect(completionSpot("#Count = #Cou")).toMatchObject({ kind: "variable", from: 9, prefix: "Cou" });
  });

  it("knows the special places", () => {
    expect(completionSpot("M98 Plog")).toMatchObject({ kind: "macro", from: 4, prefix: "log" });
    expect(completionSpot("JUMP ag")).toMatchObject({ kind: "label", prefix: "ag" });
    expect(completionSpot("IF #a THEN JUMP ")).toMatchObject({ kind: "label", prefix: "" });
    expect(completionSpot("SELECT ro")).toMatchObject({ kind: "device", prefix: "ro" });
    expect(completionSpot("robot0 G")).toMatchObject({ kind: "deviceCommand", from: 7, prefix: "G" });
    expect(completionSpot("IF #a > 1 A")).toMatchObject({ kind: "expression", prefix: "A", statement: "IF" });
    expect(completionSpot("FOR #i = 1 T")).toMatchObject({ kind: "expression", statement: "FOR" });
  });

  it("stays quiet where a suggestion would be noise", () => {
    expect(completionSpot("; a comment wi").kind).toBe("none");
    expect(completionSpot('logMessage("he').kind).toBe("none");
    expect(completionSpot('logMessage("hello"').kind).toBe("none");
    expect(completionSpot("G01 X10 Y").kind).toBe("none");
    expect(completionSpot("LABEL na").kind).toBe("none");
    expect(completionSpot("FUNCTION Na").kind).toBe("none");
    expect(completionSpot("#a = 10ab").kind).toBe("none");
  });
});

describe("documentNames", () => {
  it("collects what a program defines", () => {
    const names = documentNames(
      ["#Count = 0", "FOR EACH #part IN #Parts", "LABEL AGAIN", "FUNCTION Double(x)", "  RETURN #x * 2", "ENDFUNCTION", "JUMP AGAIN ; #NotAVariable"].join("\n"),
    );
    expect(names.variables).toEqual(["Count", "part", "Parts", "x"]);
    expect(names.labels).toEqual(["AGAIN"]);
    expect(names.functions).toEqual(["Double"]);
  });
});

describe("looking words up", () => {
  const item = (name: string, category: ReferenceItem["category"]): ReferenceItem => ({
    name,
    category,
    signature: name,
    summary: `about ${name}`,
    example: null,
    profile: null,
  });
  const data = {
    reference: [item("IF", "keyword"), item("G01", "deviceCommand"), item("delay", "primitive"), item("sin", "function"), item("Position", "deviceCommand")],
  };

  it("normalizes G and M words", () => {
    expect(normalizeCode("g1")).toBe("G01");
    expect(normalizeCode("G001")).toBe("G01");
    expect(normalizeCode("M204")).toBe("M204");
    expect(normalizeCode("delay")).toBe("delay");
  });

  it("finds the reference entry under the cursor", () => {
    expect(referenceAt(data, "if #a > 1", 0)?.name).toBe("IF");
    expect(referenceAt(data, "G1 X10", 1)?.name).toBe("G01");
    expect(referenceAt(data, "  delay(100)", 4)?.name).toBe("delay");
    expect(referenceAt(data, "M98 Pdelay(100)", 6)?.name).toBe("delay");
    expect(referenceAt(data, "#y = #sin(90)", 6)?.name).toBe("sin");
    expect(referenceAt(data, "Position", 3)?.name).toBe("Position");
    expect(referenceAt(data, "G01 X10", 5)).toBeUndefined();
    expect(referenceAt(data, "; IF in a comment", 3)).toBeUndefined();
  });

  it("finds the stored variable a dotted word reads", () => {
    const entry = (name: string): VarEntry => ({ name, value: { type: "number", value: 1 }, persistent: false, updatedAt: 0 });
    const vars = { "Pick.Point": entry("Pick.Point"), Speed: entry("Speed") };
    expect(findVariable(vars, "#Pick.Point.X")?.name).toBe("Pick.Point");
    expect(findVariable(vars, "#Speed")?.name).toBe("Speed");
    expect(findVariable(vars, "#Unknown.X")).toBeUndefined();
  });
});
