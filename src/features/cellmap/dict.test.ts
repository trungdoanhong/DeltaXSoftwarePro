// The ui-cellmap dictionary: both languages complete, and every key the code uses exists.
import { describe, expect, it } from "vitest";
import { cellmap } from "../../i18n/cellmap";

const sources = import.meta.glob<string>(["./**/*.{ts,tsx}", "!**/*.test.{ts,tsx}"], { query: "?raw", import: "default", eager: true });
const placeholders = (text: string) => [...text.matchAll(/\{(\w+)\}/g)].map((m) => m[1]).sort();

describe("ui-cellmap dictionary", () => {
  it("has the same keys, in the same order, in English and Vietnamese", () => {
    expect(Object.keys(cellmap.vi)).toEqual(Object.keys(cellmap.en));
  });

  it("has no empty text and the same placeholders in both languages", () => {
    for (const key of Object.keys(cellmap.en)) {
      expect(cellmap.en[key].trim(), key).not.toBe("");
      expect(cellmap.vi[key]?.trim(), key).not.toBe("");
      expect(placeholders(cellmap.vi[key] ?? ""), key).toEqual(placeholders(cellmap.en[key]));
    }
  });

  it("defines every key written out in the code, and uses every key it defines", () => {
    const used = new Set<string>();
    for (const text of Object.values(sources)) for (const match of text.matchAll(/"(cellmap\.[A-Za-z0-9_.]+)"/g)) used.add(match[1]);
    // The toggle sits in the workspace panel, which belongs to ui-core.
    for (const key of ["cellmap.toggle", "cellmap.toggle.hint"]) used.add(key);
    expect([...used].filter((key) => !(key in cellmap.en))).toEqual([]);
    expect(Object.keys(cellmap.en).filter((key) => !used.has(key))).toEqual([]);
  });
});
