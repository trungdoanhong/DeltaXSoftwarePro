import { describe, expect, it } from "vitest";
import type { BeltMeasurement } from "../../api/types";
import { addRound, averageVelocity, NO_TOTAL, roundRange, uneven } from "./beltMeasure";

const round = (vy: number, tracks: number): BeltMeasurement => ({
  velocity: [0, vy],
  speed: Math.abs(vy),
  spread: 0.1,
  tracks,
  pictures: 60,
  seconds: 3,
});

describe("measuring the belt until stopped", () => {
  it("averages over every part followed", () => {
    let total = NO_TOTAL;
    total = addRound(total, round(90, 1));
    total = addRound(total, round(93, 3));
    expect(total.rounds).toBe(2);
    expect(total.parts).toBe(4);
    expect(total.seconds).toBe(6);
    expect(averageVelocity(total)?.[1]).toBeCloseTo(92.25, 6);
    expect(roundRange(total)).toEqual([90, 93]);
  });

  it("leaves out rounds that followed nothing moving", () => {
    let total = addRound(NO_TOTAL, round(0.1, 2));
    total = addRound(total, round(95, 0));
    expect(total).toEqual(NO_TOTAL);
    expect(averageVelocity(total)).toBeNull();
    expect(roundRange(total)).toBeNull();
  });

  it("says a belt is uneven only when rounds disagree by more than a few percent", () => {
    const steady = [92, 92.6, 91.8].reduce((t, v) => addRound(t, round(v, 2)), NO_TOTAL);
    expect(uneven(steady)).toBe(false);
    const jumpy = [85, 92, 99].reduce((t, v) => addRound(t, round(v, 2)), NO_TOTAL);
    expect(uneven(jumpy)).toBe(true);
    expect(uneven(addRound(NO_TOTAL, round(80, 2)))).toBe(false);
  });
});
