import { describe, expect, it } from "vitest";
import { referenceItems } from "../../api/mock/programs/reference";
import { program } from "../../i18n/program";
import { GUIDES } from "./guides";
import { matchEntries } from "./ReferencePanel";

const languages = ["en", "vi"] as const;

/** What the core's tests read: each lesson's program, and the list of lessons. */
function fixtures(): Record<string, string> {
  const files: Record<string, string> = {};
  for (const lang of languages) {
    for (const guide of GUIDES) files[`${guide.id}.${lang}.gscript`] = program[lang][`reference.guide.${guide.id}.code`];
  }
  files["guides.json"] = `${JSON.stringify(GUIDES, null, 2)}\n`;
  return files;
}

const saved = import.meta.glob<string>("../../../fixtures/gscript/guides/*", {
  query: "?raw",
  import: "default",
  eager: true,
});

describe("the GScript lessons", () => {
  it("have a title, a text and a program in both languages", () => {
    for (const lang of languages) {
      for (const guide of GUIDES) {
        for (const part of ["title", "text", "code"]) {
          expect(program[lang][`reference.guide.${guide.id}.${part}`], `${lang} ${guide.id}.${part}`).toBeTruthy();
        }
        expect(program[lang][`reference.guide.${guide.id}.code`].endsWith("\n")).toBe(true);
      }
    }
  });

  it("run the same program in both languages, notes and texts aside", () => {
    const bare = (code: string) =>
      code
        .split("\n")
        .map((line) => line.replace(/;.*$/, "").replace(/"[^"]*"/g, '""').trimEnd())
        .filter(Boolean)
        .join("\n");
    for (const guide of GUIDES) {
      expect(bare(program.vi[`reference.guide.${guide.id}.code`]), guide.id).toBe(
        bare(program.en[`reference.guide.${guide.id}.code`]),
      );
    }
  });

  it("are the copies that the core's tests check and dry-run", async () => {
    // `crates/deltax-core/tests/dry_run.rs` validates these files with the real analyzer and
    // dry-runs the ones that move a robot. After changing a lesson, regenerate them with
    //   UPDATE_FIXTURES=1 npx vitest run src/panels/reference/guides.test.ts
    const env = (globalThis as { process?: { env: Record<string, string | undefined> } }).process?.env ?? {};
    if (env.UPDATE_FIXTURES) {
      // @ts-expect-error -- no Node type definitions in this project; this runs under vitest only
      const { mkdirSync, writeFileSync } = await import("node:fs");
      const dir = new URL("../../../fixtures/gscript/guides/", import.meta.url);
      mkdirSync(dir, { recursive: true });
      for (const [name, text] of Object.entries(fixtures())) writeFileSync(new URL(name, dir), text);
      return;
    }
    const files = fixtures();
    expect(Object.keys(saved).map((path) => path.split("/").pop()).sort()).toEqual(Object.keys(files).sort());
    for (const [name, text] of Object.entries(files)) {
      const copy = Object.entries(saved).find(([path]) => path.endsWith(`/${name}`))?.[1];
      expect(copy, name).toBe(text);
    }
  });
});

describe("searching the reference", () => {
  it("puts the entry named so first, and finds Vietnamese words", () => {
    const items = referenceItems("robot", "delta-x-3");
    expect(matchEntries(items, "for")[0].name).toBe("FOR");
    expect(matchEntries(items, "  ").length).toBe(items.length);
    expect(matchEntries(items, "tạm dừng").map((i) => i.name)).toContain("delay");
    expect(matchEntries(items, "no-such-thing")).toEqual([]);
  });
});
