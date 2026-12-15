import { describe, expect, it } from "vitest";
import type { HomeObservation } from "../../api/types";
import example from "../../api/mock/vision/home/Example.json";
import straight from "../../api/mock/vision/home/Straight.json";
import obscured from "../../api/mock/vision/home/Obscured.json";
import { review } from "./homeReview";

const frame = example as HomeObservation;

describe("Vision Home Recovery", () => {
  it("previews every branch including J6 whole turns without resolving ambiguity", () => {
    for (const [i, q] of frame.candidates.entries()) {
      const result = review(frame, false, i);
      expect(result.preview.q).toEqual(q);
      expect(result.unique).toBe(false);
      expect(result.choices).toHaveLength(4);
    }
    expect(frame.candidates[3][5] - frame.candidates[2][5]).toBeCloseTo(360);
  });

  it("uses the explicit bound on all six axes and compares unwrapped J6", () => {
    const result = review(frame, true, 2);
    expect(result.unique).toBe(true);
    expect(result.preview.index).toBe(3);
    expect(result.preview.delta.map(Math.round)).toEqual([-7, 3, -4, 6, -2, 8]);
    const stale = { ...frame, reported: frame.reported.map((v, i) => i === 5 ? v - 360 : v) };
    expect(review(stale, true, 3).preview.index).toBe(2);
    expect(review({ ...frame, reported: Array(6).fill(80) }, true, 0).choices).toHaveLength(0);
  });

  it("rejects incomplete, moving and unobservable views", () => {
    for (const bad of [straight, obscured, { ...frame, quality: "moving" }, { ...frame, boards: [] },
      { ...frame, reported: [NaN] }, { ...frame, candidates: [[0]] }, { ...frame, rmsPx: null }]) {
      expect(review(bad as HomeObservation, true, 0).unique).toBe(false);
      expect(review(bad as HomeObservation, true, 0).preview).toBeUndefined();
    }
  });
});
