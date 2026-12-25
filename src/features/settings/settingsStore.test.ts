import ts from "typescript";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { api } from "../../api";
import type { Settings } from "../../api/types";
import { useApp } from "../../store/app";
import { patchSettings } from "./settingsStore";

// No page to paint here.
vi.mock("../../store/eventLoop", () => ({ applyAppearance: () => undefined }));

const step = (value: number) => (s: Settings): Settings => ({ ...s, jog: { ...s.jog, step: value } });
const stamps = (value: boolean) => (s: Settings): Settings => ({ ...s, console: { ...s.console, timestamps: value } });

describe("the one writer of the settings", () => {
  beforeEach(async () => {
    useApp.setState({ settings: await api.getSettings() });
  });
  afterEach(() => {
    vi.restoreAllMocks();
  });

  it("keeps two changes made faster than the core answers", async () => {
    const before = useApp.getState().settings!;
    const both = [patchSettings(step(7)), patchSettings(stamps(!before.console.timestamps))];
    // Shown at once.
    expect(useApp.getState().settings).toMatchObject({ jog: { step: 7 }, console: { timestamps: !before.console.timestamps } });
    expect(await Promise.all(both)).toEqual([true, true]);
    for (const held of [useApp.getState().settings, await api.getSettings()]) {
      expect(held).toMatchObject({ jog: { step: 7 }, console: { timestamps: !before.console.timestamps } });
    }
  });

  it("shows what the core holds after a refused change", async () => {
    await patchSettings(step(3));
    vi.spyOn(api, "setSettings").mockRejectedValueOnce({ code: "permissionDenied", message: "no" });
    expect(await patchSettings(step(9))).toBe(false);
    expect(useApp.getState().settings!.jog.step).toBe(3);
  });

  it("is the only one", () => {
    const files = ts.sys.readDirectory("src", [".ts", ".tsx"]).filter((f) => !/\.test\.|src\/api\//.test(f));
    const writers = files.filter((f) => ts.sys.readFile(f)!.includes(".setSettings("));
    expect(writers.map((f) => f.split("/").pop())).toEqual(["settingsStore.ts"]);
  });
});
