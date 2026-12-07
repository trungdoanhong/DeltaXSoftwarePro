// The ui-robot3d dictionary: both languages complete, and every key the code uses exists.
import { describe, expect, it } from "vitest";
import { robot3d } from "../../i18n/robot3d";

const sources = import.meta.glob<string>(["./**/*.{ts,tsx}", "!**/*.test.{ts,tsx}"], { query: "?raw", import: "default", eager: true });
const placeholders = (text: string) => [...text.matchAll(/\{(\w+)\}/g)].map((m) => m[1]).sort();

describe("ui-robot3d dictionary", () => {
  it("has the same keys, in the same order, in English and Vietnamese", () => {
    expect(Object.keys(robot3d.vi)).toEqual(Object.keys(robot3d.en));
  });

  it("has no empty text and the same placeholders in both languages", () => {
    for (const key of Object.keys(robot3d.en)) {
      expect(robot3d.en[key].trim(), key).not.toBe("");
      expect(robot3d.vi[key]?.trim(), key).not.toBe("");
      expect(placeholders(robot3d.vi[key] ?? ""), key).toEqual(placeholders(robot3d.en[key]));
    }
  });

  it("defines every key written out in the code, and uses every key it defines", () => {
    const used = new Set<string>();
    for (const text of Object.values(sources)) for (const match of text.matchAll(/"(robot3d\.[A-Za-z0-9_.]+)"/g)) used.add(match[1]);
    // The toggle and the loading note sit in the workspace panel, which belongs to ui-core.
    for (const key of ["robot3d.toggle", "robot3d.toggle.hint", "robot3d.loading"]) used.add(key);
    expect([...used].filter((key) => !(key in robot3d.en))).toEqual([]);
    expect(Object.keys(robot3d.en).filter((key) => !used.has(key))).toEqual([]);
  });
});
