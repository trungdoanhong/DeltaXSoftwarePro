import { describe, expect, it } from "vitest";
import type { VarEntry, VarValue } from "../../api/types";
import {
  buildTree,
  cleanName,
  editText,
  flattenTree,
  formatMatrix,
  formatNumber,
  groupPaths,
  isSimple,
  isValidName,
  itemCount,
  matchesFilter,
  naturalCompare,
  parseBoolText,
  parseInput,
  parseLoose,
  parseNumberText,
  prettyValue,
  previewValue,
} from "./values";

const num = (value: number): VarValue => ({ type: "number", value });
const text = (value: string): VarValue => ({ type: "text", value });

describe("showing values", () => {
  it("writes numbers the way people do", () => {
    expect(formatNumber(12)).toBe("12");
    expect(formatNumber(-0)).toBe("0");
    expect(formatNumber(0.1 + 0.2)).toBe("0.3");
    expect(formatNumber(-0.00001)).toBe("-0.00001");
    expect(formatNumber(-0.00004999)).toBe("-0.00004999");
    expect(formatNumber(1234.56789)).toBe("1234.5679");
    expect(formatNumber(2.5e12)).toBe("2500000000000");
    expect(formatNumber(2500000000000.5)).toBe("2.5e+12");
    expect(formatNumber(12345678901.5)).toBe("1.23457e+10");
    expect(formatNumber(1.5e-10)).toBe("1.5e-10");
    expect(formatNumber(1e21)).toBe("1e+21");
    expect(formatNumber(Number.NaN)).toBe("NaN");
    expect(formatNumber(Number.POSITIVE_INFINITY)).toBe("∞");
    expect(formatNumber(Number.NEGATIVE_INFINITY)).toBe("-∞");
  });

  it("previews every type on one line", () => {
    expect(previewValue({ type: "null" })).toBe("null");
    expect(previewValue(num(3.14159))).toBe("3.1416");
    expect(previewValue(text('say "hi"'))).toBe('"say \\"hi\\""');
    expect(previewValue({ type: "bool", value: true })).toBe("true");
    expect(previewValue({ type: "point2", value: { x: 1, y: -2.5 } })).toBe("(1, -2.5)");
    expect(previewValue({ type: "point3", value: { x: 1, y: 2, z: -300 } })).toBe("(1, 2, -300)");
    expect(previewValue({ type: "matrix", value: [[1, 2, 3], [4, 5, 6]] })).toBe("2×3");
    expect(previewValue({ type: "matrix", value: [] })).toBe("0×0");
    expect(previewValue({ type: "list", value: [num(1), text("a"), { type: "bool", value: false }] })).toBe('[1, "a", false]');
    expect(previewValue({ type: "map", value: { speed: num(200), name: text("tray") } })).toBe('{speed: 200, name: "tray"}');
    expect(previewValue({ type: "list", value: [] })).toBe("[]");
  });

  it("clips long values", () => {
    const long = previewValue(text("x".repeat(500)), 40);
    expect(long.length).toBeLessThanOrEqual(40);
    expect(long.endsWith("…")).toBe(true);
    const list = previewValue({ type: "list", value: Array.from({ length: 200 }, (_, i) => num(i)) }, 40);
    expect(list.length).toBeLessThanOrEqual(42);
    expect(list.endsWith("…]")).toBe(true);
  });

  it("counts the items of structured values only", () => {
    expect(itemCount({ type: "list", value: [num(1), num(2)] })).toBe(2);
    expect(itemCount({ type: "map", value: { a: num(1) } })).toBe(1);
    expect(itemCount({ type: "matrix", value: [[1], [2], [3]] })).toBe(3);
    expect(itemCount(num(1))).toBeNull();
  });

  it("lays structured values out for reading", () => {
    expect(formatMatrix([[1, 0, 12.5], [0, 1, -3]])).toBe("   1     0  12.5\n   0     1    -3");
    expect(
      prettyValue({
        type: "map",
        value: { home: { type: "point3", value: { x: 0, y: 0, z: -250 } }, slots: { type: "list", value: [num(1), { type: "list", value: [] }] } },
      }),
    ).toBe("home: (0, 0, -250)\nslots:\n  0: 1\n  1:\n    []");
    expect(prettyValue({ type: "list", value: [] })).toBe("[]");
    expect(prettyValue({ type: "map", value: {} })).toBe("{}");
    expect(prettyValue(num(4))).toBe("4");
  });

  it("knows which values are edited in place", () => {
    expect(isSimple(num(1))).toBe(true);
    expect(isSimple(text(""))).toBe(true);
    expect(isSimple({ type: "bool", value: false })).toBe(true);
    expect(isSimple({ type: "null" })).toBe(true);
    expect(isSimple({ type: "point2", value: { x: 0, y: 0 } })).toBe(false);
    expect(isSimple({ type: "list", value: [] })).toBe(false);
  });

  it("starts the editor with the plain value", () => {
    expect(editText(num(0.1 + 0.2))).toBe("0.3");
    expect(editText(text("a b"))).toBe("a b");
    expect(editText({ type: "bool", value: false })).toBe("false");
    expect(editText({ type: "null" })).toBe("");
  });
});

describe("reading what was typed", () => {
  it("reads numbers, with a comma or a point", () => {
    expect(parseNumberText(" 12 ")).toBe(12);
    expect(parseNumberText("-3,5")).toBe(-3.5);
    expect(parseNumberText("+.5")).toBe(0.5);
    expect(parseNumberText("1e3")).toBe(1000);
    expect(parseNumberText("")).toBeNull();
    expect(parseNumberText("12abc")).toBeNull();
    expect(parseNumberText("1,2,3")).toBeNull();
    expect(parseNumberText("0x10")).toBeNull();
    expect(parseNumberText("1e999")).toBeNull();
    expect(parseNumberText("Infinity")).toBeNull();
  });

  it("reads yes and no in both languages", () => {
    expect(parseBoolText("TRUE")).toBe(true);
    expect(parseBoolText(" on ")).toBe(true);
    expect(parseBoolText("có")).toBe(true);
    expect(parseBoolText("0")).toBe(false);
    expect(parseBoolText("Không")).toBe(false);
    expect(parseBoolText("maybe")).toBeNull();
  });

  it("keeps the type when a value is edited", () => {
    expect(parseInput("number", "42")).toEqual(num(42));
    expect(parseInput("number", "fast")).toBeNull();
    expect(parseInput("bool", "off")).toEqual({ type: "bool", value: false });
    expect(parseInput("bool", "2")).toBeNull();
    expect(parseInput("text", " 42 ")).toEqual(text(" 42 "));
  });

  it("guesses the type of a new variable", () => {
    expect(parseLoose("")).toEqual({ type: "null" });
    expect(parseLoose("  ")).toEqual({ type: "null" });
    expect(parseLoose("12,5")).toEqual(num(12.5));
    expect(parseLoose("True")).toEqual({ type: "bool", value: true });
    expect(parseLoose("null")).toEqual({ type: "null" });
    expect(parseLoose('"12"')).toEqual(text("12"));
    expect(parseLoose("'true'")).toEqual(text("true"));
    expect(parseLoose("(10, -20)")).toEqual({ type: "point2", value: { x: 10, y: -20 } });
    expect(parseLoose("(10; -20; -300.5)")).toEqual({ type: "point3", value: { x: 10, y: -20, z: -300.5 } });
    expect(parseLoose("(a, b)")).toEqual(text("(a, b)"));
    expect(parseLoose("(1, 2, 3, 4)")).toEqual(text("(1, 2, 3, 4)"));
    expect(parseLoose("tray A")).toEqual(text("tray A"));
  });

  it("checks names", () => {
    expect(isValidName("Count")).toBe(true);
    expect(isValidName("Tray.Slot1.X")).toBe(true);
    expect(isValidName("_tmp")).toBe(true);
    expect(isValidName("Tray.1")).toBe(true);
    expect(isValidName("1st")).toBe(false);
    expect(isValidName("Tray..X")).toBe(false);
    expect(isValidName("Tray.")).toBe(false);
    expect(isValidName("my var")).toBe(false);
    expect(isValidName("")).toBe(false);
    expect(cleanName("  #Tray.Count ")).toBe("Tray.Count");
  });
});

describe("the tree of names", () => {
  const names = ["Tray.Slot10.X", "Tray.Slot2.X", "Tray.Count", "Speed", "Camera.Offset", "tray", "Tray.Slot2.Y", "Tray.Slot10.Y"];
  const tree = buildTree(names);

  it("orders names naturally", () => {
    expect(["Slot10", "slot2", "Slot1", "b", "A"].sort(naturalCompare)).toEqual(["A", "b", "Slot1", "slot2", "Slot10"]);
    expect(naturalCompare("a", "A")).not.toBe(0);
  });

  it("groups by dotted prefix and does not make one-row groups", () => {
    const rows = flattenTree(tree, new Set());
    expect(rows.map((row) => `${"  ".repeat(row.depth)}${row.kind === "group" ? `[${row.label} ${row.count}]` : row.label}`)).toEqual([
      "Camera.Offset",
      "Speed",
      "[Tray 5]",
      "  Count",
      "  [Slot2 2]",
      "    X",
      "    Y",
      "  [Slot10 2]",
      "    X",
      "    Y",
      "tray",
    ]);
    const variables = rows.filter((row) => row.kind === "var").map((row) => (row.kind === "var" ? row.name : ""));
    expect([...variables].sort()).toEqual([...names].sort());
    expect(new Set(rows.map((row) => row.key)).size).toBe(rows.length);
  });

  it("hides what is below a collapsed group", () => {
    const rows = flattenTree(tree, new Set(["Tray.Slot2"]));
    expect(rows.find((row) => row.kind === "group" && row.path === "Tray.Slot2")).toMatchObject({ open: false, count: 2 });
    expect(rows.some((row) => row.kind === "var" && row.name === "Tray.Slot2.X")).toBe(false);
    expect(rows.some((row) => row.kind === "var" && row.name === "Tray.Slot10.X")).toBe(true);
    expect(flattenTree(tree, new Set(["Tray"])).map((row) => row.key)).toEqual(["v:Camera.Offset", "v:Speed", "g:Tray", "v:tray"]);
  });

  it("lists every group for collapse all", () => {
    expect(groupPaths(tree)).toEqual(["Tray", "Tray.Slot2", "Tray.Slot10"]);
  });

  it("keeps a variable that is also a prefix", () => {
    const rows = flattenTree(buildTree(["Pick", "Pick.X", "Pick.Y"]), new Set());
    expect(rows.map((row) => `${row.kind}:${row.label}`)).toEqual(["var:Pick", "group:Pick", "var:X", "var:Y"]);
    expect(new Set(rows.map((row) => row.key)).size).toBe(rows.length);
  });

  it("does not merge names that differ only in case", () => {
    const rows = flattenTree(buildTree(["A.x", "a.X"]), new Set());
    expect(rows.filter((row) => row.kind === "var").map((row) => (row.kind === "var" ? row.name : ""))).toEqual(["A.x", "a.X"]);
  });

  it("copes with many names", () => {
    const many = Array.from({ length: 2000 }, (_, i) => `Group${i % 40}.Item${i}`);
    const rows = flattenTree(buildTree(many), new Set());
    expect(rows.filter((row) => row.kind === "var")).toHaveLength(2000);
    expect(rows.filter((row) => row.kind === "group")).toHaveLength(40);
  });
});

describe("filter", () => {
  const entry = (name: string, value: VarValue): VarEntry => ({ name, value, persistent: false, updatedAt: 0 });

  it("matches the name or the value, ignoring case and a leading #", () => {
    expect(matchesFilter(entry("Tray.Count", num(12)), "")).toBe(true);
    expect(matchesFilter(entry("Tray.Count", num(12)), "tray")).toBe(true);
    expect(matchesFilter(entry("Tray.Count", num(12)), "#Tray.C")).toBe(true);
    expect(matchesFilter(entry("Tray.Count", num(12)), "12")).toBe(true);
    expect(matchesFilter(entry("Label", text("Blue box")), "blue")).toBe(true);
    expect(matchesFilter(entry("Tray.Count", num(12)), "speed")).toBe(false);
  });
});
