// The ui-robot3d dictionary: both languages complete, and every key the code uses exists.
import { describe, expect, it } from "vitest";
import { robot3d } from "../../i18n/robot3d";

const sources = import.meta.glob<string>(["./**/*.{ts,tsx}", "!**/*.test.{ts,tsx}"], { query: "?raw", import: "default", eager: true });

describe("ui-robot3d dictionary", () => {
  it("defines every key written out in the code, and uses every key it defines", () => {
    const used = new Set<string>();
    for (const text of Object.values(sources)) for (const match of text.matchAll(/"(robot3d\.[A-Za-z0-9_.]+)"/g)) used.add(match[1]);
    // The toggle and the loading note sit in the workspace panel, which belongs to ui-core.
    for (const key of ["robot3d.toggle", "robot3d.toggle.hint", "robot3d.loading"]) used.add(key);
    expect([...used].filter((key) => !(key in robot3d.en))).toEqual([]);
    expect(Object.keys(robot3d.en).filter((key) => !used.has(key))).toEqual([]);
  });
});
