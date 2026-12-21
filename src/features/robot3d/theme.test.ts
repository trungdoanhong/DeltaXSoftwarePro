import { afterEach, expect, it, vi } from "vitest";
import { themeColour } from "./theme";

afterEach(() => { vi.unstubAllGlobals(); });

it.each(["#0af3", "#00aaff33", "rgba(0, 170, 255, .2)"])("preserves opacity in the 3D theme for %s", (value) => {
  vi.stubGlobal("getComputedStyle", () => ({ getPropertyValue: () => value }));
  const { colour, alpha } = themeColour({} as Element, "--border", "#fff");
  expect(colour.getHexString()).toBe("00aaff");
  expect(alpha).toBeCloseTo(.2);
});
