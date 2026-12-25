import { describe, expect, it } from "vitest";
import type { JogSettings } from "../../api/types";
import { LIMITS } from "./limits";
import {
  addStep,
  inSeconds,
  secondsToMs,
  formatDuration,
  maskSecret,
  maskToken,
  removeStep,
} from "./validate";

const jog: JogSettings = { steps: [0.1, 1, 5, 10, 50], step: 5, feed: 100, holdFeed: 20 };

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
    expect(secondsToMs(0.5)).toBe(500);
    expect(secondsToMs(1.2345)).toBe(1235);
    expect(inSeconds(LIMITS.commandTimeoutMs)).toEqual({ min: 0.2, max: 120 });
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
