import { expect, it } from "vitest";
// @ts-expect-error -- no Node type definitions in the browser project
import { readFileSync } from "node:fs";

const css: string = readFileSync(new URL("./tokens.css", import.meta.url), "utf8");

function luminance(hex: string) {
  const [r, g, b] = [1, 3, 5].map((i) => {
    const c = parseInt(hex.slice(i, i + 2), 16) / 255;
    return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

it("keeps secondary text and log metadata legible on all three surfaces in each theme", () => {
  const themes = css.split("}").filter((block) => block.includes("--text-3:"));
  expect(themes).toHaveLength(3);
  for (const block of themes) {
    const colors = Object.fromEntries([...block.matchAll(/--([\w-]+):\s*(#[\da-f]{6});/gi)].map(([, name, hex]) => [name, luminance(hex)]));
    for (const text of ["text-2", "text-3", "meta"]) {
      for (const bg of ["bg", "bg-elev", "bg-sunken"]) {
        const light = Math.max(colors[text], colors[bg]);
        const dark = Math.min(colors[text], colors[bg]);
        expect((light + 0.05) / (dark + 0.05)).toBeGreaterThanOrEqual(4.5);
      }
    }
  }
});
