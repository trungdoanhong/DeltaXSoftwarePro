import { describe, expect, it } from "vitest";
import { DIAGNOSTICS_VI, diagnosticText } from "./diagnosticsVi";

// Written by crates/deltax-gscript/tests/analyzer_legacy.rs: every message of the checker.
const list = Object.values(import.meta.glob("../../fixtures/gscript/diagnostics.txt", { eager: true, query: "?raw", import: "default" }))[0] as string;
const messages = list
  .trim()
  .split(/\r?\n/)
  .map((line) => line.split("\t"))
  .map(([code, message]) => ({ code, message }));

describe("the checker's messages in Vietnamese", () => {
  it("cover each message the core can give", () => {
    expect(messages.length).toBeGreaterThan(60);
    const english = messages.filter((d) => diagnosticText(d, "vi") === d.message);
    expect(english).toEqual([]);
    for (const d of messages) expect(diagnosticText(d, "vi"), d.code).not.toMatch(/\{\d\}|undefined/);
  });

  it("have no code the checker does not know", () => {
    const known = new Set(messages.map((d) => d.code));
    expect(Object.keys(DIAGNOSTICS_VI).filter((code) => !known.has(code))).toEqual([]);
  });

  it("stay as the core wrote them in English, and for a wording nobody translated", () => {
    expect(diagnosticText(messages[0], "en")).toBe(messages[0].message);
    expect(diagnosticText({ code: "GS9999", message: "Something new." }, "vi")).toBe("Something new.");
    expect(diagnosticText({ code: "GS1101", message: "Another wording." }, "vi")).toBe("Another wording.");
  });
});
