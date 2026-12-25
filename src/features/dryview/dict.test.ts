// The ui-dryview dictionary: both languages complete, and every key the code uses exists.
import { describe, expect, it } from "vitest";
import { dryview } from "../../i18n/dryview";
import { program } from "../../i18n/program";
import type { DryRunObstacle, DryRunVerdict } from "../../api/types";

const sources = import.meta.glob<string>(["./**/*.{ts,tsx}", "../../../shared/robot3d/track.ts", "!**/*.test.{ts,tsx}"], { query: "?raw", import: "default", eager: true });

describe("ui-dryview dictionary", () => {
  it("defines every key written out in the code, and uses every key it defines", () => {
    const used = new Set<string>();
    for (const text of Object.values(sources)) for (const match of text.matchAll(/"(dryview\.[A-Za-z0-9_.]+)"/g)) used.add(match[1]);
    // The button that opens a dry run in 3D sits in the program panel's dry-run pane (ui-program).
    for (const key of ["dryview.open", "dryview.open.hint"]) used.add(key);
    // PluginFrame watches the selected simulated power source during a weld replay.
    used.add("dryview.weld.lost");
    // A count of one takes the ".one" form of the key.
    for (const key of [...used]) if (`${key}.one` in dryview.en) used.add(`${key}.one`);
    expect([...used].filter((key) => !(key in dryview.en))).toEqual([]);
    expect(Object.keys(dryview.en).filter((key) => !used.has(key))).toEqual([]);
  });

  it("finds the program panel's wording it borrows for verdicts and obstacles", () => {
    const verdicts: DryRunVerdict[] = ["completed", "failed", "faulted", "invalid", "timeLimit", "tooSlow"];
    const obstacles: DryRunObstacle[] = ["table", "keepOut", "binWall", "binFloor"];
    for (const lang of ["en", "vi"] as const) {
      for (const v of verdicts) expect(program[lang][`program.dry.verdict.${v}`], v).toBeTruthy();
      for (const o of obstacles) expect(program[lang][`program.dry.hit.${o}`], o).toBeTruthy();
    }
  });
});
