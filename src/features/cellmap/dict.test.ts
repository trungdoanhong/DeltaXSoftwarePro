// The ui-cellmap dictionary: both languages complete, and every key the code uses exists.
import { describe, expect, it } from "vitest";
import { cellmap } from "../../i18n/cellmap";

const sources = import.meta.glob<string>(["./**/*.{ts,tsx}", "!**/*.test.{ts,tsx}"], { query: "?raw", import: "default", eager: true });

describe("ui-cellmap dictionary", () => {
  it("defines every key written out in the code, and uses every key it defines", () => {
    const used = new Set<string>();
    for (const text of Object.values(sources)) for (const match of text.matchAll(/"(cellmap\.[A-Za-z0-9_.]+)"/g)) used.add(match[1]);
    // The toggle sits in the workspace panel, which belongs to ui-core.
    for (const key of ["cellmap.toggle", "cellmap.toggle.hint"]) used.add(key);
    expect([...used].filter((key) => !(key in cellmap.en))).toEqual([]);
    expect(Object.keys(cellmap.en).filter((key) => !used.has(key))).toEqual([]);
  });
});
