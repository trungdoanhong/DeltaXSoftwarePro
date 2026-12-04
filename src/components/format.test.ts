import { describe, expect, it } from "vitest";
import { describeLink, errorText, missingPort, formatCoord, formatPlain, formatTime, inRange, parseNumber, shortPort } from "./format";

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
    expect(parseNumber("1e3")).toBeNull();
    expect(parseNumber("12mm")).toBeNull();
  });

  it("checks ranges", () => {
    expect(inRange(5, 0, 10)).toBe(true);
    expect(inRange(-1, 0, 10)).toBe(false);
    expect(inRange(11, 0, 10)).toBe(false);
    expect(inRange(null, 0, 10)).toBe(false);
    expect(inRange(1e9)).toBe(true);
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
