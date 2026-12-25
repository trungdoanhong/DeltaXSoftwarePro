import { describe, expect, it } from "vitest";
import { checkNumber, describeLink, errorText, missingPort, formatCoord, formatPlain, formatTime, inRange, parseNumber, problemText, shortPort } from "./format";

const t = (key: string) => (key === "common.simulated" ? "Simulated" : key === "error.timeout" ? "No answer." : key);

describe("format", () => {
  it("formats coordinates with fixed decimals and no negative zero", () => {
    expect(formatCoord(-291)).toBe("-291.00");
    expect(formatCoord(-0.001)).toBe("0.00");
    expect(formatCoord(12.345, 1)).toBe("12.3");
    expect(formatPlain(12.5)).toBe("12.5");
    expect(formatPlain(-0.00001)).toBe("0");
    expect(formatPlain(1 / 3)).toBe("0.333");
  });

  it("parses what a person types", () => {
    expect(parseNumber(" 12.5 ")).toBe(12.5);
    expect(parseNumber("1,5")).toBe(1.5);
    expect(parseNumber("-3")).toBe(-3);
    expect(parseNumber("1.")).toBe(1);
    expect(parseNumber(".5")).toBe(0.5);
    expect(parseNumber("")).toBeNull();
    expect(parseNumber("-")).toBeNull();
    for (const bad of [" ", "abc", "1e3", "12mm", "12a", "1,000.5", "1 2", "0x10", "Infinity", "--1"]) expect(parseNumber(bad), bad).toBeNull();
    // Only for values the app itself shows that way.
    expect(parseNumber("1e+21", { exponent: true })).toBe(1e21);
    expect(parseNumber("1e", { exponent: true })).toBeNull();
  });

  it("checks ranges", () => {
    expect(inRange(5, 0, 10)).toBe(true);
    expect(inRange(-1, 0, 10)).toBe(false);
    expect(inRange(11, 0, 10)).toBe(false);
    expect(inRange(null, 0, 10)).toBe(false);
    expect(inRange(1e9)).toBe(true);
  });

  it("says what is wrong with a typed number", () => {
    const range = { min: 1, max: 5000 };
    expect(checkNumber("12,5", range)).toEqual({ ok: true, value: 12.5 });
    expect(checkNumber("12a")).toEqual({ ok: false, problem: "notNumber" });
    expect(checkNumber("", range)).toMatchObject({ ok: false, problem: "notNumber" });
    expect(checkNumber("0", range)).toMatchObject({ ok: false, problem: "tooSmall", ...range });
    expect(checkNumber("5001", range)).toMatchObject({ ok: false, problem: "tooLarge" });
    expect(checkNumber("2.5", range, true)).toMatchObject({ ok: false, problem: "notWhole" });
    // A range open at one end has its own words: there is no other end to name.
    expect(checkNumber("-1", { min: 0 })).toMatchObject({ ok: false, problem: "atLeast" });
    expect(checkNumber("9", { max: 8 })).toMatchObject({ ok: false, problem: "atMost" });
    const say = (key: string, vars?: Record<string, string | number>) => `${key} ${vars?.min}..${vars?.max}`;
    expect(problemText(say, { ok: false, problem: "atLeast", min: 0 })).toBe("settings.error.atLeast 0..");
  });

  it("formats log times in local time", () => {
    const ts = new Date(2026, 11, 2, 9, 5, 7, 42).getTime();
    expect(formatTime(ts)).toBe("09:05:07.042");
    expect(formatTime(ts, false)).toBe("09:05:07");
  });

  it("describes links briefly", () => {
    expect(shortPort("/dev/cu.usbserial-1420")).toBe("cu.usbserial-1420");
    expect(shortPort("COM3")).toBe("COM3");
    expect(describeLink({ type: "serial", port: "/dev/ttyUSB0", baud: 115200 }, t)).toBe("ttyUSB0");
    expect(describeLink({ type: "tcp", host: "192.168.1.100", port: 8844 }, t)).toBe("192.168.1.100:8844");
    expect(describeLink({ type: "modbusTcp", host: "192.168.1.5", port: 502, unit: 3 }, t)).toBe("192.168.1.5:502 · 3");
    expect(describeLink({ type: "modbusRtu", port: "/dev/ttyUSB0", baud: 9600, parity: "none", unit: 1 }, t)).toBe("ttyUSB0 · 1");
    expect(describeLink({ type: "simulated", model: "delta-x-3" }, t)).toBe("Simulated");
  });

  it("prefers the translated error text and falls back to the message", () => {
    expect(errorText({ code: "timeout", message: "robot0 did not answer" }, t)).toBe("No answer.");
    expect(errorText({ code: "io", message: "disk full" }, t)).toBe("disk full");
    // A saved serial port that is not plugged in is named, in plain words.
    const unplugged = { code: "notFound" as const, message: "serial port /dev/cu.usbserial-1140 was not found (No such file or directory)" };
    expect(missingPort(unplugged)).toBe("/dev/cu.usbserial-1140");
    const withVars = (key: string, vars?: Record<string, string | number>) =>
      key === "error.portMissing" ? `${vars?.port} is not plugged in.` : key;
    expect(errorText(unplugged, withVars)).toBe("/dev/cu.usbserial-1140 is not plugged in.");
    expect(missingPort({ code: "notFound", message: "device robot9 not found" })).toBeNull();
  });
});
