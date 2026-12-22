import { describe, expect, it } from "vitest";
import { driveResetConfirmed, homeConfirmed, reportedOutputMode } from "./confirmation";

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

it("requires exactly one matching M12 read of the entire output bank", () => {
  const pnp = "DO MODE:1,1,1,1,1,1,1,1";
  const npn = "DO MODE:2,2,2,2,2,2,2,2";
  const read = { device: "arm", state: "done" as const, text: "M12", error: null, replies: [pnp, "Ok"] };
  expect(reportedOutputMode("arm", read)).toBe("pnp");
  expect(reportedOutputMode("arm", { ...read, replies: [npn, "Ok"] })).toBe("npn");
  expect(reportedOutputMode("wrong", read)).toBeNull();
  expect(reportedOutputMode("arm", { ...read, state: "failed" })).toBeNull();
  for (const replies of [["Ok"], [pnp, npn], ["DO MODE:1,1"], ["DO MODE:1,1,1,1,2,1,1,1"]]) {
    expect(reportedOutputMode("arm", { ...read, replies })).toBeNull();
  }
});
