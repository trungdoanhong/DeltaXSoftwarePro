// One word for each thing, in the app, the pendant, the plugins and the GScript reference.
import { describe, expect, it } from "vitest";
import { dicts } from ".";
import { GLOSSARY, givenUp } from "./glossary";
import pendant from "./pendant.json";

type Words = Record<"en" | "vi", Record<string, string>>;
const plugins = import.meta.glob("../../plugins/*/src/text.ts", { eager: true }) as Record<string, Record<string, unknown>>;
const reference = Object.values(
  import.meta.glob("../../crates/deltax-core/src/reference_vi.rs", { eager: true, query: "?raw", import: "default" }),
)[0] as string;

/** Every text of the product: where it is, and its plugin when it has one. */
const texts: { at: string; key: string; plugin: string; words: Words }[] = [
  { at: "app", key: "", plugin: "", words: dicts },
  { at: "pendant", key: "", plugin: "", words: pendant },
  ...Object.entries(plugins).flatMap(([path, file]) => {
    const plugin = path.split("/")[3];
    return Object.values(file)
      .filter((v): v is Words => typeof v === "object" && v !== null && "en" in v && "vi" in v)
      .map((words) => ({ at: plugin, key: "", plugin, words }));
  }),
];

function wrong(): string[] {
  const out: string[] = [];
  for (const { at, plugin, words } of texts) {
    for (const lang of ["en", "vi"] as const) {
      for (const [key, text] of Object.entries(words[lang])) {
        if (typeof text !== "string") continue;
        for (const word of givenUp(lang, text, words.en[key] ?? "", key, plugin)) out.push(`${at} ${lang} ${key}: "${word}"`);
      }
    }
  }
  for (const m of reference.matchAll(/^\s*\((\w+), "([^"]+)", "((?:[^"\\]|\\.)*)"\)/gm)) {
    for (const word of givenUp("vi", m[3], "", m[2])) out.push(`reference vi ${m[2]}: "${word}"`);
  }
  return out;
}

describe("the glossary", () => {
  it("is what every text uses", () => {
    expect(texts.length).toBeGreaterThan(9);
    expect(wrong()).toEqual([]);
  });

  it("has no exception that is not needed", () => {
    const idle: string[] = [];
    for (const [name, term] of Object.entries(GLOSSARY)) {
      for (const avoid of term.avoid) {
        const only = { ...avoid, except: undefined, exceptPlugins: undefined };
        const hits = (key: string, plugin: string) =>
          texts.some(({ words, ...t }) => t.plugin === plugin && Object.entries(words[avoid.lang])
            .some(([k, text]) => (key === "" || k === key) && typeof text === "string" && givenUp(avoid.lang, text, words.en[k] ?? "", "", "", [only]).length > 0));
        for (const key of avoid.except ?? []) if (!hits(key, "")) idle.push(`${name}: ${key}`);
        for (const plugin of avoid.exceptPlugins ?? []) if (!hits("", plugin)) idle.push(`${name}: ${plugin}`);
      }
    }
    expect(idle).toEqual([]);
  });

  it("knows whole words, old accents and what the English says", () => {
    expect(givenUp("vi", "Mở panel này", "Open this panel")).toEqual(["panel"]);
    expect(givenUp("vi", "Xóa lỗi", "Reset the fault")).toEqual(["óa"]);
    expect(givenUp("vi", "Xoá lỗi, tuỳ máy", "Reset the fault")).toEqual([]);
    expect(givenUp("vi", "hệ thống báo", "the cell reports")).toEqual(["hệ thống"]);
    expect(givenUp("vi", "hệ thống báo", "macOS reports")).toEqual([]);
    expect(givenUp("vi", "{panel}", "{panel}")).toEqual([]);
  });
});
