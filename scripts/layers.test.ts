import { describe, expect, it } from "vitest";
// @ts-expect-error -- a plain script, without types
import * as script from "./layers.mjs";

const { against, violations } = script as {
  violations(edges: [string, string][]): { upward: string[]; mutual: string[]; unknown: string[] };
  against(found: object, listed: { upward: string[]; mutual: string[] }): string[];
};
const none = { upward: [], mutual: [] };

describe("the order of the folders", () => {
  it("lets a file import its own layer and lower ones", () => {
    expect(violations([
      ["src/App.tsx", "src/screens/start/StartScreen.tsx"],
      ["src/screens/start/StartScreen.tsx", "src/panels/control/guard.ts"],
      ["src/panels/index.ts", "src/panels/control/ControlPanel.tsx"],
      ["src/features/paths/makers.tsx", "src/features/plugins/catalog.ts"],
      ["src/components/Dialog.tsx", "src/store/app.ts"],
      ["src/store/app.ts", "src/api/types.ts"],
      ["src/api/armPose.ts", "shared/robot3d/track.ts"],
    ])).toEqual({ ...none, unknown: [] });
  });

  it("finds an import from above, two folders that need each other, and a folder without a place", () => {
    const found = violations([
      ["src/api/errors.ts", "src/i18n/index.ts"],
      ["src/features/a/x.ts", "src/features/b/y.ts"],
      ["src/features/b/z.ts", "src/features/a/x.ts"],
      ["src/tools/new.ts", "src/api/types.ts"],
    ]);
    expect(found).toEqual({ upward: ["src/api/errors.ts -> src/i18n/index.ts"], mutual: ["src/features/a <-> src/features/b"], unknown: ["src/tools/new.ts"] });
    expect(against(found, none)).toHaveLength(3);
    expect(against({ ...found, unknown: [] }, found)).toEqual([]);
  });

  it("wants a listed line gone once it no longer happens", () => {
    expect(against({ ...none, unknown: [] }, { upward: ["src/api/a.ts -> src/store/b.ts"], mutual: [] })[0]).toMatch(/remove it/);
  });
});
