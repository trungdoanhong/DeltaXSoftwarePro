// The workspace dictionary: both languages complete, and every key the shell asks for exists.
import { describe, expect, it } from "vitest";
import { shared } from "../i18n/shared";
import { workspace } from "../i18n/workspace";
import { SETTINGS_SECTIONS } from "../store/ui";

/** Source of every non-test file this module owns, by path. */
const sources = import.meta.glob(["./**/*.{ts,tsx}", "../components/**/*.{ts,tsx}", "../screens/workbench/**/*.{ts,tsx}", "!**/*.test.ts"], {
  query: "?raw",
  import: "default",
  eager: true,
}) as Record<string, string>;

const PREFIX = "(?:wb|stop|project|dock|rail|device|fault|palette|settings|ai|about|update|safety|model)";
const KEY_LITERAL = new RegExp(`"(${PREFIX}\\.[A-Za-z0-9.]+)"`, "g");

/** Keys built at run time: `t(\`ai.status.\${state}\`)` and friends. */
const DYNAMIC: Record<string, readonly string[]> = {
  "ai.status.": ["off", "starting", "running", "error"],
  "settings.error.": ["notNumber", "notWhole", "tooSmall", "tooLarge", "atLeast", "atMost", "duplicate", "tooMany", "lastOne"],
  "settings.": SETTINGS_SECTIONS,
  "palette.settings.": SETTINGS_SECTIONS,
  "device.modbus.parity.": ["none", "even", "odd"],
  "palette.language.": ["en", "vi"],
  "palette.theme.": ["light", "dark", "system"],
  "dock.panel.": ["control", "program", "console", "variables"],
};
/** Defined here for the other modules' palette actions. */
const FOR_OTHERS = ["palette.group.device", "palette.group.program"];

/** String literals that look like keys but are action ids, plugin calls or permissions. */
function notKeys(): Set<string> {
  const out = new Set<string>(["project.info", "project.read"]);
  for (const text of Object.values(sources)) {
    for (const m of text.matchAll(/\bid: "([^"]+)"/g)) out.add(m[1]);
  }
  return out;
}

function usedKeys(): Set<string> {
  const skip = notKeys();
  const used = new Set<string>();
  for (const text of Object.values(sources)) {
    for (const m of text.matchAll(KEY_LITERAL)) if (!skip.has(m[1])) used.add(m[1]);
  }
  for (const [stem, tails] of Object.entries(DYNAMIC)) tails.forEach((tail) => used.add(stem + tail));
  return used;
}

const placeholders = (text: string) => [...text.matchAll(/\{(\w+)\}/g)].map((m) => m[1]).sort();

describe("workspace dictionary", () => {
  it("reads the module's sources", () => {
    const paths = Object.keys(sources);
    expect(paths.length).toBeGreaterThan(30);
    expect(paths.some((p) => p.endsWith("/Workbench.tsx"))).toBe(true);
    expect(paths.some((p) => p.endsWith(".test.ts"))).toBe(false);
  });

  it("has the same keys, in the same order, in English and Vietnamese", () => {
    expect(Object.keys(workspace.vi)).toEqual(Object.keys(workspace.en));
  });

  it("has a text for every key in both languages", () => {
    for (const lang of ["en", "vi"] as const) {
      const empty = Object.entries(workspace[lang]).filter(([, text]) => text.trim() === "");
      expect(empty, lang).toEqual([]);
    }
  });

  it("uses the same {placeholders} in both languages", () => {
    const different = Object.keys(workspace.en).filter(
      (key) => placeholders(workspace.en[key]).join() !== placeholders(workspace.vi[key] ?? "").join(),
    );
    expect(different).toEqual([]);
  });

  it("is actually translated", () => {
    // Words that are the same in both languages (product names, loan words) are fine;
    // whole sentences left in English are not.
    const untranslated = Object.keys(workspace.en).filter(
      (key) => workspace.en[key] === workspace.vi[key] && workspace.en[key].split(" ").length > 3,
    );
    expect(untranslated).toEqual([]);
  });

  it("does not redefine a shared key", () => {
    expect(Object.keys(workspace.en).filter((key) => key in shared.en)).toEqual([]);
  });

  it("defines every key the shell uses", () => {
    const known = new Set([...Object.keys(workspace.en), ...Object.keys(shared.en)]);
    const missing = [...usedKeys()].filter((key) => !known.has(key)).sort();
    expect(missing).toEqual([]);
  });

  it("has no key that nothing uses", () => {
    const used = usedKeys();
    const dead = Object.keys(workspace.en).filter((key) => !used.has(key) && !FOR_OTHERS.includes(key));
    expect(dead).toEqual([]);
  });
});
