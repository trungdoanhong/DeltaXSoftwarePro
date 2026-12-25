import { describe, expect, it } from "vitest";
import { access as dict } from "../../i18n/access";
import { leaveBy } from "./accessStore";
import { DEVICE_GRANTS, codeInGroups, passwordProblem, pressPadKey, timeLeft, whenText } from "./model";
import { guessDeviceName } from "./PairScreen";

const t = (key: string, vars?: Record<string, string | number>) => `${key}${vars ? `:${vars.n}` : ""}`;

describe("the engineer password form", () => {
  it("says why a password cannot be saved", () => {
    expect(passwordProblem("12345", "12345")).toBe("short");
    expect(passwordProblem("x".repeat(129), "x".repeat(129))).toBe("long");
    expect(passwordProblem("open sesame", "open sesam")).toBe("different");
    expect(passwordProblem("open sesame", "open sesame")).toBeNull();
    // Characters, not bytes: six Vietnamese letters are enough.
    expect(passwordProblem("mậtkhẩ", "mậtkhẩ")).toBeNull();
  });
});

describe("the pairing code", () => {
  it("is shown in two groups with the time left", () => {
    expect(codeInGroups("123456")).toBe("123 456");
    expect(timeLeft(5 * 60_000)).toBe("5:00");
    expect(timeLeft(61_500)).toBe("1:02");
    expect(timeLeft(-5)).toBe("0:00");
  });
});

describe("paired browsers", () => {
  it("say when they were seen in words", () => {
    const now = 1_000_000_000;
    expect(whenText(now - 20_000, now, t)).toBe("access.when.now");
    expect(whenText(now - 5 * 60_000, now, t)).toBe("access.when.minutes:5");
    expect(whenText(now - 3 * 3_600_000, now, t)).toBe("access.when.hours:3");
    expect(whenText(now - 50 * 3_600_000, now, t)).toBe("access.when.days:2");
  });

  it("take a code from the number pad", () => {
    expect(pressPadKey("", "1")).toBe("1");
    expect(pressPadKey("12345", "6")).toBe("123456");
    expect(pressPadKey("123456", "7")).toBe("123456");
    expect(pressPadKey("123", "back")).toBe("12");
    expect(pressPadKey("", "back")).toBe("");
    expect(pressPadKey("123", "clear")).toBe("");
  });

  it("get a first name from what they are", () => {
    expect(guessDeviceName("Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X)")).toBe("iPhone");
    expect(guessDeviceName("Mozilla/5.0 (Linux; Android 14; Pixel 8) Mobile Safari")).toBe("Android phone");
    expect(guessDeviceName("Mozilla/5.0 (Windows NT 10.0; Win64; x64)")).toBe("Windows PC");
    expect(guessDeviceName("something else")).toBe("Browser");
  });
});

describe("leaving the operator screen", () => {
  const local = { door: "local", role: "operator", device: null } as const;
  const remote = { door: "remote", role: "operator", device: "Phone" } as const;

  it("asks for the engineer password once one is set", () => {
    expect(leaveBy({ ...local, hasPassword: true }, true)).toBe("password");
    expect(leaveBy({ ...remote, hasPassword: true }, false)).toBe("password");
  });

  it("falls back to the project's old PIN at the app's window only", () => {
    expect(leaveBy({ ...local, hasPassword: false }, true)).toBe("pin");
    expect(leaveBy({ ...local, hasPassword: false }, false)).toBe("nothing");
    // A paired browser never becomes engineer without a password.
    expect(leaveBy({ ...remote, hasPassword: false }, true)).toBe("notPossible");
  });
});

describe("the access dictionary", () => {
  const sources = import.meta.glob(
    ["./**/*.{ts,tsx}", "../../screens/operator/*.tsx", "!**/*.test.ts"],
    { query: "?raw", import: "default", eager: true },
  ) as Record<string, string>;
  const placeholders = (text: string) => [...text.matchAll(/\{(\w+)\}/g)].map((m) => m[1]).sort();

  it("has the same keys, in the same order, with the same placeholders in both languages", () => {
    expect(Object.keys(dict.vi)).toEqual(Object.keys(dict.en));
    const different = Object.keys(dict.en).filter(
      (key) => placeholders(dict.en[key]).join() !== placeholders(dict.vi[key]).join(),
    );
    expect(different).toEqual([]);
    const untranslated = Object.keys(dict.en).filter(
      (key) => dict.en[key] === dict.vi[key] && dict.en[key].split(" ").length > 3,
    );
    expect(untranslated).toEqual([]);
  });

  it("defines every key the access screens use, and no other", () => {
    const used = new Set<string>();
    for (const text of Object.values(sources)) {
      for (const m of text.matchAll(/"(access\.[A-Za-z0-9.]+)"/g)) used.add(m[1]);
    }
    // Built at run time.
    for (const tail of ["off", "starting", "running"]) used.add(`access.door.status.${tail}`);
    for (const tail of ["short", "long", "different"]) used.add(`access.password.problem.${tail}`);
    for (const grant of DEVICE_GRANTS) used.add(`access.rights.${grant}`);
    // t() picks a key's ".one" form for a count of one.
    for (const key of [...used]) if (`${key}.one` in dict.en) used.add(`${key}.one`);
    const known = new Set(Object.keys(dict.en));
    expect([...used].filter((key) => !known.has(key)).sort()).toEqual([]);
    expect([...known].filter((key) => !used.has(key)).sort()).toEqual([]);
  });
});
