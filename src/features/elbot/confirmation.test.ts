import { describe, expect, it } from "vitest";
import { driveResetConfirmed, homeConfirmed } from "./confirmation";

describe("driveResetConfirmed", () => {
  const record = { device: "arm", text: "M208", state: "done" as const, replies: ["DriveFault:ResetOK"] };

  it("requires a positive reply from the selected drive reset", () => {
    expect(driveResetConfirmed("arm", record)).toBe(true);
    expect(driveResetConfirmed("arm", { ...record, replies: ["DriveFault:None"] })).toBe(true);
    expect(driveResetConfirmed("other", record)).toBe(false);
    expect(driveResetConfirmed("arm", { ...record, text: "M209" })).toBe(false);
    expect(driveResetConfirmed("arm", { ...record, state: "failed" })).toBe(false);
    for (const replies of [[], ["OK"], ["DriveFault:ResetFail"], ["DriveFault:ResetOK", "DriveFault:ResetFail"]]) {
      expect(driveResetConfirmed("arm", { ...record, replies })).toBe(false);
    }
  });
});

it("only acknowledges the selected Elbot's completed M209 with an explicit OK", () => {
  const record = { device: "arm", text: "M209", state: "done" as const, replies: [" OK "], error: null };
  expect(homeConfirmed("arm", record)).toBe(true);
  expect(homeConfirmed("other", record)).toBe(false);
  expect(homeConfirmed("arm", { ...record, text: "M208" })).toBe(false);
  expect(homeConfirmed("arm", { ...record, state: "failed" })).toBe(false);
  expect(homeConfirmed("arm", { ...record, replies: [] })).toBe(false);
  expect(homeConfirmed("arm", { ...record, replies: ["Not OK"] })).toBe(false);
});
