import { describe, expect, it } from "vitest";
import type { Diagnostic } from "../../api/types";
import { deviceUse, isActive, runBlock, type GateInput } from "./runGate";

const robot = { id: "robot0", name: "Delta X 3", connected: true };
const conveyor = { id: "conveyor0", name: "Belt", connected: false };

function input(patch: Partial<GateInput> = {}): GateInput {
  return {
    status: "saved",
    source: "G28\nG01 X0 Y0 Z-300\n",
    diagnostics: [],
    workerState: undefined,
    cellMode: "ready",
    defaultDevice: null,
    activeDevice: "robot0",
    devices: [robot, conveyor],
    ...patch,
  };
}

const error = (line: number): Diagnostic => ({ code: "GS1004", severity: "error", line, column: 1, endColumn: 3, message: "x" });

describe("deviceUse", () => {
  it("sees which lines need a device", () => {
    expect(deviceUse("#a = 1\nlogMessage(#a)\ndelay(10)\n")).toEqual({ needsDefault: false, named: [], hasStatements: true });
    expect(deviceUse("; only a note\n\n")).toEqual({ needsDefault: false, named: [], hasStatements: false });
    expect(deviceUse("G28")).toMatchObject({ needsDefault: true, named: [] });
    expect(deviceUse("N10 G01 X1 ; go")).toMatchObject({ needsDefault: true });
    expect(deviceUse("IF #a > 1 THEN G28")).toMatchObject({ needsDefault: true });
    expect(deviceUse("Position")).toMatchObject({ needsDefault: true });
  });

  it("knows a line that names its device", () => {
    expect(deviceUse("robot0 G28\nconveyor0 M311 50")).toEqual({ needsDefault: false, named: ["robot0", "conveyor0"], hasStatements: true });
    expect(deviceUse("SELECT robot1\nG28")).toEqual({ needsDefault: false, named: ["robot1"], hasStatements: true });
    // A prefix stays the target of the lines after it, and an M-code goes to its own family.
    expect(deviceUse("robot0 G28\nG01 X1")).toMatchObject({ needsDefault: false, named: ["robot0"] });
    expect(deviceUse("M311 50", "robot0")).toMatchObject({ needsDefault: false, named: ["conveyor0"] });
    expect(deviceUse("M311 50", "conveyor0")).toMatchObject({ needsDefault: true, named: [] });
    expect(deviceUse("io0 Done=1\nG28")).toMatchObject({ needsDefault: true, named: ["io0"] });
    expect(deviceUse('send(robot0, "G28")')).toEqual({ needsDefault: false, named: ["robot0"], hasStatements: true });
  });
});

describe("runBlock", () => {
  it("lets a checked program with a connected device run", () => {
    expect(runBlock(input())).toBeNull();
  });

  it("names the first thing in the way", () => {
    expect(runBlock(input({ status: "loading" }))).toEqual({ reason: "loading" });
    expect(runBlock(input({ workerState: "waitingForDevice" }))).toEqual({ reason: "running" });
    expect(runBlock(input({ cellMode: "faulted" }))).toEqual({ reason: "cellFaulted" });
    expect(runBlock(input({ cellMode: "stopping" }))).toEqual({ reason: "cellBusy" });
    expect(runBlock(input({ status: "conflict" }))).toEqual({ reason: "conflict" });
    expect(runBlock(input({ source: "; nothing\n" }))).toEqual({ reason: "empty" });
  });

  it("blocks on errors, not on warnings", () => {
    expect(runBlock(input({ diagnostics: [error(9), error(4)] }))).toEqual({ reason: "errors", count: 2, line: 4 });
    expect(runBlock(input({ diagnostics: [{ ...error(2), severity: "warning" }] }))).toBeNull();
  });

  it("needs a connected device only when the program uses one", () => {
    const software = "#a = 1\nlogMessage(#a)\n";
    expect(runBlock(input({ source: software, devices: [], activeDevice: null }))).toBeNull();
    expect(runBlock(input({ devices: [], activeDevice: null }))).toEqual({ reason: "noDevice" });
    expect(runBlock(input({ activeDevice: null }))).toEqual({ reason: "chooseDevice" });
    expect(runBlock(input({ defaultDevice: "gone" }))).toEqual({ reason: "deviceMissing", device: "gone" });
    expect(runBlock(input({ defaultDevice: "conveyor0" }))).toEqual({ reason: "deviceOffline", device: "Belt" });
    expect(runBlock(input({ source: "conveyor0 M311 50\n" }))).toEqual({ reason: "deviceOffline", device: "Belt" });
    // The program's own device wins over the one selected in the app.
    expect(runBlock(input({ defaultDevice: "robot0", activeDevice: "conveyor0" }))).toBeNull();
  });

  it("allows another program to run while the cell is already running one", () => {
    expect(runBlock(input({ cellMode: "autoRunning" }))).toBeNull();
  });
});

describe("isActive", () => {
  it("is true while the worker is doing something", () => {
    expect(isActive("running")).toBe(true);
    expect(isActive("waitingForTimer")).toBe(true);
    expect(isActive("stopping")).toBe(true);
    expect(isActive("idle")).toBe(false);
    expect(isActive("completed")).toBe(false);
    expect(isActive("failed")).toBe(false);
    expect(isActive(undefined)).toBe(false);
  });
});
