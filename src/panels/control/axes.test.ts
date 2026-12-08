// The axes a robot shows follow the count the user chose, never more than its model has.
import { describe, expect, it } from "vitest";
import type { Axis } from "../../api/types";
import { axisCounts, extraAxesOf, fittedAxes } from "./axes";

const xs = { axes: ["x", "y", "z", "w", "u", "v"] as Axis[] };
const x2 = { axes: ["x", "y", "z", "w"] as Axis[] };

describe("fitted axes", () => {
  it("are every axis of the model until the user chooses", () => {
    expect(fittedAxes(xs, {})).toEqual(xs.axes);
    expect(fittedAxes(xs, { extraAxes: null })).toEqual(xs.axes);
  });

  it("keep the extra axes in order: W, then U, then V", () => {
    expect(fittedAxes(xs, { extraAxes: 0 })).toEqual(["x", "y", "z"]);
    expect(fittedAxes(xs, { extraAxes: 1 })).toEqual(["x", "y", "z", "w"]);
    expect(fittedAxes(xs, { extraAxes: 2 })).toEqual(["x", "y", "z", "w", "u"]);
  });

  it("never give more than the model has", () => {
    expect(fittedAxes(x2, { extraAxes: 3 })).toEqual(x2.axes);
    expect(fittedAxes(x2, { extraAxes: -1 })).toEqual(["x", "y", "z"]);
  });

  it("offer one count per extra axis, from 3", () => {
    expect(extraAxesOf(xs)).toEqual(["w", "u", "v"]);
    expect(axisCounts(xs)).toEqual([3, 4, 5, 6]);
    expect(axisCounts(x2)).toEqual([3, 4]);
    expect(axisCounts({ axes: ["x", "y", "z"] })).toEqual([3]);
  });
});
