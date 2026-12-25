// Every dictionary is whole: both languages, the same keys, one owner for each key, and merged
// into the app. A new file in this folder is checked without being added here.
import { describe, expect, it } from "vitest";
import { dicts, type Dicts } from ".";

const files = import.meta.glob(["./*.ts", "!./*.test.ts", "!./index.ts"], { eager: true }) as Record<string, Record<string, unknown>>;
const isDict = (value: unknown): value is Dicts => typeof value === "object" && value !== null && "en" in value && "vi" in value;
const all = Object.entries(files).flatMap(([path, file]) => Object.values(file).filter(isDict).map((dict) => [path, dict] as const));

const placeholders = (text: string) => [...text.matchAll(/\{(\w+)\}/g)].map((m) => m[1]).sort().join();

/** Lower-case words of the text, without its placeholders. */
const plainWords = (text: string) => (text.replace(/\{\w+\}/g, "").match(/(?<![\p{L}\d])\p{Ll}{2,}(?![\p{L}\d])/gu) ?? []).length;

describe("the dictionaries", () => {
  it("are found", () => {
    expect(all.length).toBeGreaterThan(18);
  });

  it.each(all)("%s has the same keys and placeholders in both languages, and a text for each", (_, { en, vi }) => {
    expect(Object.keys(vi)).toEqual(Object.keys(en));
    const wrong = Object.keys(en).filter((key) => !en[key].trim() || !vi[key].trim() || placeholders(en[key]) !== placeholders(vi[key]));
    expect(wrong).toEqual([]);
    // Names, formats and code are the same in both languages; a sentence is not.
    expect(Object.keys(en).filter((key) => en[key] === vi[key] && !key.endsWith(".code") && plainWords(en[key]) > 3)).toEqual([]);
  });

  it("have one owner for each key, and all reach the app", () => {
    const owner = new Map<string, string>();
    const twice: string[] = [];
    for (const [path, { en }] of all) {
      for (const key of Object.keys(en)) {
        if (owner.has(key)) twice.push(`${key}: ${owner.get(key)} and ${path}`);
        owner.set(key, path);
      }
    }
    expect(twice).toEqual([]);
    expect([...owner.keys()].filter((key) => !(key in dicts.en) || !(key in dicts.vi))).toEqual([]);
  });
});
