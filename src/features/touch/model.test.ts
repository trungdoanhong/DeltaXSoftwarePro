import { describe, expect, it } from "vitest";
import { touch as dict } from "../../i18n/touch";
import { deleteBack, keyboardFor, numberRows, parseChoice, textRows, touchActive, typeText, type FieldTraits } from "./model";

describe("touch mode", () => {
  it("follows the screen on auto, and the choice otherwise", () => {
    expect(touchActive("auto", true)).toBe(true);
    expect(touchActive("auto", false)).toBe(false);
    expect(touchActive("on", false)).toBe(true);
    expect(touchActive("off", true)).toBe(false);
  });

  it("reads anything unknown as auto", () => {
    expect(parseChoice("on")).toBe("on");
    expect(parseChoice(null)).toBe("auto");
    expect(parseChoice("yes")).toBe("auto");
  });
});

describe("the on-screen keyboard", () => {
  const field = (over: Partial<FieldTraits>): FieldTraits => ({
    tag: "INPUT",
    type: "text",
    inputMode: null,
    readOnly: false,
    disabled: false,
    optedOut: false,
    ...over,
  });

  it("brings the keys a field needs", () => {
    expect(keyboardFor(field({}))).toBe("text");
    expect(keyboardFor(field({ type: "password" }))).toBe("text");
    expect(keyboardFor(field({ tag: "TEXTAREA", type: "" }))).toBe("text");
    expect(keyboardFor(field({ inputMode: "decimal" }))).toBe("number");
    expect(keyboardFor(field({ type: "number" }))).toBe("number");
    expect(keyboardFor(field({ inputMode: "numeric" }))).toBe("digits");
  });

  it("leaves alone what is not typed into", () => {
    expect(keyboardFor(field({ type: "checkbox" }))).toBeNull();
    expect(keyboardFor(field({ type: "range" }))).toBeNull();
    expect(keyboardFor(field({ tag: "SELECT", type: "" }))).toBeNull();
    expect(keyboardFor(field({ readOnly: true }))).toBeNull();
    expect(keyboardFor(field({ disabled: true }))).toBeNull();
    expect(keyboardFor(field({ optedOut: true }))).toBeNull();
  });

  it("types over the selection and keeps to the field's length", () => {
    expect(typeText({ value: "ac", start: 1, end: 1 }, "b")).toEqual({ value: "abc", start: 2, end: 2 });
    expect(typeText({ value: "abcd", start: 1, end: 3 }, "x")).toEqual({ value: "axd", start: 2, end: 2 });
    expect(typeText({ value: "123456", start: 6, end: 6 }, "7", 6)).toEqual({ value: "123456", start: 6, end: 6 });
  });

  it("deletes the selection or the character before the caret", () => {
    expect(deleteBack({ value: "abc", start: 3, end: 3 })).toEqual({ value: "ab", start: 2, end: 2 });
    expect(deleteBack({ value: "abc", start: 0, end: 0 })).toEqual({ value: "abc", start: 0, end: 0 });
    expect(deleteBack({ value: "abcd", start: 1, end: 3 })).toEqual({ value: "ad", start: 1, end: 1 });
    expect(deleteBack({ value: "a😀", start: 3, end: 3 })).toEqual({ value: "a", start: 1, end: 1 });
  });

  it("has no Esc key: Esc is STOP", () => {
    const all = [...textRows("letters", false), ...textRows("symbols", false), ...numberRows(true)].flat();
    expect(all.some((k) => k.kind === "char" && k.text.toLowerCase() === "escape")).toBe(false);
    expect(new Set(all.map((k) => k.kind))).not.toContain("escape");
  });

  it("gives whole numbers no sign and no point", () => {
    const keys = (decimal: boolean) =>
      numberRows(decimal)
        .flat()
        .flatMap((k) => (k.kind === "char" ? [k.text] : []));
    expect(keys(false)).not.toContain(".");
    expect(keys(false)).not.toContain("-");
    expect(keys(true)).toEqual(expect.arrayContaining([".", "-"]));
  });

  it("types capitals with Shift", () => {
    const second = textRows("letters", true)[1].flatMap((k) => (k.kind === "char" ? [k.text] : []));
    expect(second.join("")).toBe("QWERTYUIOP");
  });
});

describe("the touch dictionary", () => {
  it("has the same keys in the same order in both languages", () => {
    expect(Object.keys(dict.vi)).toEqual(Object.keys(dict.en));
  });
});
