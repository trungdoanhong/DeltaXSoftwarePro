import { describe, expect, it } from "vitest";
import { Glide } from "./glide";

describe("a glide between reports", () => {
  it("draws the first report at once", () => {
    const g = new Glide(90);
    expect(g.step([10, 20], 0)).toBe(false);
    expect(g.shown).toEqual([10, 20]);
  });

  it("moves at an even pace when reports come steadily", () => {
    const g = new Glide(90);
    g.step([0], 0);
    // Reports every 0.1 s, 2 apart: drawn at 20 per second, never standing still.
    const drawn: number[] = [];
    for (let frame = 1; frame <= 60; frame++) {
      const now = frame / 60;
      const report = Math.floor(now * 10 + 1e-9) * 2;
      g.step([report], now);
      drawn.push(g.shown![0]);
    }
    const steps = drawn.slice(12).map((v, i) => v - drawn[11 + i]);
    for (const s of steps) expect(s).toBeGreaterThan(0.2);
    for (const s of steps) expect(s).toBeLessThan(0.5);
  });

  it("stops where the last report is", () => {
    const g = new Glide(90);
    g.step([0], 0);
    g.step([5], 0.1);
    expect(g.step([5], 0.15)).toBe(true);
    expect(g.step([5], 0.3)).toBe(false);
    expect(g.shown).toEqual([5]);
  });

  it("jumps instead of gliding across a large change", () => {
    const g = new Glide(90);
    g.step([0], 0);
    g.step([170], 0.1);
    expect(g.shown).toEqual([170]);
  });
});
