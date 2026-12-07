import { describe, expect, it } from "vitest";
import type { JogSettings } from "../../api/types";
import { LIMITS } from "./limits";
import {
  addStep,
  checkCommandTimeout,
  checkFeed,
  checkMotionTimeout,
  checkPort,
  secondsToMs,
  formatDuration,
  formatNumber,
  maskSecret,
  maskToken,
  parseDecimal,
  removeStep,
} from "./validate";

const jog: JogSettings = { steps: [0.1, 1, 5, 10, 50], step: 5, feed: 100, holdFeed: 20 };

describe("parseDecimal", () => {
  it("accepts dots, decimal commas and spaces", () => {
    expect(parseDecimal("5")).toBe(5);
    expect(parseDecimal(" 0.5 ")).toBe(0.5);
    expect(parseDecimal("0,5")).toBe(0.5);
    expect(parseDecimal(".25")).toBe(0.25);
    expect(parseDecimal("-3")).toBe(-3);
  });

  it("rejects anything that is not one plain number", () => {
    for (const bad of ["", " ", "abc", "1e3", "1,000.5", "1 2", "5mm", "0x10", "Infinity", "--1"]) {
      expect(parseDecimal(bad)).toBeNull();
    }
  });
});

describe("number fields", () => {
  it("checks the reply time limit, typed in seconds", () => {
    expect(checkCommandTimeout("5")).toEqual({ ok: true, value: 5 });
    expect(checkCommandTimeout("0,5")).toEqual({ ok: true, value: 0.5 });
    expect(checkCommandTimeout("abc")).toMatchObject({ ok: false, problem: "notNumber" });
    expect(checkCommandTimeout("0.05")).toMatchObject({ ok: false, problem: "tooSmall", min: LIMITS.commandTimeoutMs.min / 1000 });
    expect(checkCommandTimeout("9999")).toMatchObject({ ok: false, problem: "tooLarge" });
    expect(secondsToMs(0.5)).toBe(500);
    expect(secondsToMs(1.2345)).toBe(1235);
  });

  it("checks the motion time limit, feed and port", () => {
    expect(checkMotionTimeout("60")).toEqual({ ok: true, value: 60 });
    expect(checkMotionTimeout("0.5")).toMatchObject({ ok: false, problem: "tooSmall" });
    expect(checkFeed("12,5")).toEqual({ ok: true, value: 12.5 });
    expect(checkFeed("0")).toMatchObject({ ok: false, problem: "tooSmall" });
    expect(checkPort("38440")).toEqual({ ok: true, value: 38440 });
    expect(checkPort("80")).toMatchObject({ ok: false, problem: "tooSmall" });
    expect(checkPort("70000")).toMatchObject({ ok: false, problem: "tooLarge" });
    expect(checkPort("38440.5")).toMatchObject({ ok: false, problem: "notWhole" });
  });
});

describe("jog steps", () => {
  it("adds a step in order", () => {
    const added = addStep(jog, "2,5");
    expect(added).toMatchObject({ ok: true });
    if (added.ok) {
      expect(added.value.steps).toEqual([0.1, 1, 2.5, 5, 10, 50]);
      expect(added.value.step).toBe(5);
    }
  });

  it("refuses duplicates, nonsense, out-of-range values and a ninth step", () => {
    expect(addStep(jog, "5")).toMatchObject({ ok: false, problem: "duplicate" });
    expect(addStep(jog, "5.0")).toMatchObject({ ok: false, problem: "duplicate" });
    expect(addStep(jog, "big")).toMatchObject({ ok: false, problem: "notNumber" });
    expect(addStep(jog, "0")).toMatchObject({ ok: false, problem: "tooSmall" });
    expect(addStep(jog, "0.0001")).toMatchObject({ ok: false, problem: "tooSmall" });
    expect(addStep(jog, "1000")).toMatchObject({ ok: false, problem: "tooLarge" });
    const full: JogSettings = { ...jog, steps: [1, 2, 3, 4, 5, 6, 7, 8] };
    expect(addStep(full, "9")).toMatchObject({ ok: false, problem: "tooMany" });
  });

  it("removes a step and moves the default to the nearest one", () => {
    const plain = removeStep(jog, 50);
    expect(plain).toMatchObject({ ok: true, value: { steps: [0.1, 1, 5, 10], step: 5 } });
    const wasDefault = removeStep(jog, 5);
    expect(wasDefault.ok && wasDefault.value.steps).toEqual([0.1, 1, 10, 50]);
    expect(wasDefault.ok && wasDefault.value.step).toBe(1);
    expect(removeStep(jog, 7)).toEqual({ ok: true, value: jog });
  });

  it("keeps the last step", () => {
    expect(removeStep({ steps: [5], step: 5, feed: 100, holdFeed: 20 }, 5)).toMatchObject({ ok: false, problem: "lastOne" });
  });
});

describe("display helpers", () => {
  it("formats numbers and durations", () => {
    expect(formatNumber(0.1 + 0.2)).toBe("0.3");
    expect(formatNumber(50)).toBe("50");
    expect(formatDuration(250)).toBe("250 ms");
    expect(formatDuration(5000)).toBe("5 s");
    expect(formatDuration(1500)).toBe("1.5 s");
    expect(formatDuration(600_000)).toBe("10 min");
  });

  it("masks the token wherever it appears", () => {
    const token = "dxp_secretsecretsecret";
    expect(maskToken(token)).not.toContain("secret");
    expect(maskToken("ab")).toHaveLength(8);
    const config = `{"Authorization":"Bearer ${token}","again":"${token}"}`;
    const masked = maskSecret(config, token);
    expect(masked).not.toContain(token);
    expect(masked).toContain("Bearer •");
    expect(maskSecret(config, null)).toBe(config);
  });
});
