import { describe, expect, it } from "vitest";
import { dicts } from "../../i18n";
import { SETTINGS_SECTIONS } from "../../store/ui";

describe("the pages of Settings", () => {
  it("have a name in the dialog and in the command palette, in both languages", () => {
    for (const section of SETTINGS_SECTIONS) {
      for (const lang of ["en", "vi"] as const) {
        const missing = [`settings.${section}`, `palette.settings.${section}`].filter((key) => !(key in dicts[lang]));
        expect(missing, lang).toEqual([]);
      }
    }
  });
});
