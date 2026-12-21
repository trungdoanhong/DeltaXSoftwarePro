import { describe, expect, it } from "vitest";
import { filterAndRank, groupRanked, normalize, scoreItem } from "./match";

const items = [
  { id: "start", title: "Go to the start screen", group: "View", keywords: ["home", "màn hình đầu"] },
  { id: "settings", title: "Open settings", group: "Settings", keywords: ["preferences", "cài đặt"] },
  { id: "safety", title: "Settings: Safety", group: "Settings", keywords: ["timeout", "homing"] },
  { id: "stop", title: "Stop everything", group: "Safety", keywords: ["halt", "dừng", "emergency"] },
  { id: "console", title: "Console", group: "Open panel", keywords: [] },
  { id: "vi", title: "Ngôn ngữ: Tiếng Việt", group: "Ứng dụng", keywords: ["language", "vietnamese"] },
  { id: "reset", title: "Đặt lại bố cục", group: "Bảng", keywords: ["reset layout"] },
];

const ids = (query: string) => filterAndRank(items, query).map((i) => i.id);

describe("normalize", () => {
  it("drops diacritics, case and extra spaces", () => {
    expect(normalize("  Tiếng   Việt ")).toBe("tieng viet");
    expect(normalize("Đặt lại bố cục")).toBe("dat lai bo cuc");
    expect(normalize("DỪNG")).toBe("dung");
  });
});

describe("filterAndRank", () => {
  it("keeps everything, in order, for an empty query", () => {
    expect(ids("")).toEqual(items.map((i) => i.id));
    expect(ids("   ")).toEqual(items.map((i) => i.id));
  });

  it("ranks a title prefix above a word start above a substring", () => {
    expect(ids("set")[0]).toBe("safety"); // "Settings: Safety" starts with "set"
    expect(ids("set")).toContain("settings"); // "Open settings": word start
    expect(ids("open")[0]).toBe("settings");
    expect(ids("sole")).toEqual(["console"]); // substring only
  });

  it("matches keywords that are not in the title", () => {
    expect(ids("halt")).toEqual(["stop"]);
    expect(ids("timeout")).toEqual(["safety"]);
    expect(ids("preferences")).toEqual(["settings"]);
  });

  it("finds Vietnamese typed without diacritics, and the other way round", () => {
    expect(ids("tieng viet")).toEqual(["vi"]);
    expect(ids("dat lai")).toEqual(["reset"]);
    expect(ids("dung")).toContain("stop");
    expect(ids("cai dat")).toEqual(["settings"]);
    expect(ids("bố cục")).toEqual(["reset"]);
  });

  it("needs every word of the query to match", () => {
    expect(ids("settings safety")).toEqual(["safety"]);
    expect(ids("settings banana")).toEqual([]);
  });

  it("falls back to a fuzzy subsequence of the title", () => {
    expect(ids("cnsl")).toEqual(["console"]);
    expect(ids("zzzz")).toEqual([]);
  });

  it("puts an exact title first", () => {
    expect(ids("console")[0]).toBe("console");
    expect(scoreItem("console", items[4])).toBeGreaterThan(scoreItem("cons", items[4]));
  });

  it("matches the group name as a last resort", () => {
    expect(ids("view")).toEqual(["start"]);
  });
});

describe("groupRanked", () => {
  it("clusters by group in order of first appearance", () => {
    const grouped = groupRanked(filterAndRank(items, "s"));
    const names = grouped.map(([group]) => group);
    expect(new Set(names).size).toBe(names.length);
    expect(grouped.flatMap(([, list]) => list)).toHaveLength(filterAndRank(items, "s").length);
    const settings = grouped.find(([group]) => group === "Settings")?.[1].map((i) => i.id);
    expect(settings).toEqual(expect.arrayContaining(["settings", "safety"]));
  });
});

it("puts exact navigation terms before partial matches with or without accents", () => {
  const weld = { title: "Delta X Weld", aliases: ["hàn"] };
  const paint = { title: "Delta X Paint", aliases: ["điện thoại"] };
  const control = { title: "Điều khiển", aliases: ["home", "về gốc"] };
  const list = [{ title: "Mở màn hình vận hành" }, { title: "Home the selected device" }, weld, paint, control];
  expect(filterAndRank(list, "han")[0]).toBe(weld);
  expect(filterAndRank(list, "dien thoai")[0]).toBe(paint);
  expect(filterAndRank(list, "home")[0]).toBe(control);
});
