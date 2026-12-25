import { describe, expect, it } from "vitest";
import { cellBlock, faultShown, isQuarantined, modeBlock, programsHoldCell } from "./motionReadiness";
import type { CellMode, CellState, DeviceInfo } from "./types";

const cell = (mode: CellMode, extra: Partial<CellState> = {}): CellState => ({ mode, fault: null, quarantined: [], running: [], ...extra });

describe("what holds the cell", () => {
  it("answers for every mode", () => {
    const answers: Record<CellMode, ReturnType<typeof modeBlock>> = {
      ready: null,
      autoRunning: "programRunning",
      stopping: "cellBusy",
      recovering: "cellBusy",
      faulted: "fault",
    };
    for (const [mode, answer] of Object.entries(answers)) expect(cellBlock(cell(mode as CellMode)), mode).toBe(answer);
    expect(modeBlock(cell("ready", { running: ["pick"] }))).toBe("programRunning");
  });

  it("names the emergency stop first, and modeBlock leaves it out", () => {
    const pressed = cell("faulted", { interlock: { reason: "estopPressed", message: "pressed", device: null } });
    expect(cellBlock(pressed)).toBe("estopPressed");
    expect(modeBlock(pressed)).toBe("fault");
  });

  it("knows when a program holds the cell, also before its first line and while it stops", () => {
    expect(programsHoldCell(cell("ready"))).toBe(false);
    expect(programsHoldCell(cell("ready", { running: ["pick"] }))).toBe(true);
    expect(programsHoldCell(cell("autoRunning"))).toBe(true);
    expect(programsHoldCell(cell("stopping", { running: ["pick"] }))).toBe(true);
  });

  it("shows a fault until its devices are back", () => {
    expect(faultShown(cell("faulted"))).toBe(true);
    expect(faultShown(cell("recovering", { quarantined: ["robot0"] }))).toBe(true);
    expect(faultShown(cell("recovering"))).toBe(false);
    expect(faultShown(cell("ready"))).toBe(false);
  });

  it("holds a device when its queue or the cell says so", () => {
    const device = (quarantined: boolean) => ({ config: { id: "robot0" }, queue: { quarantined } }) as DeviceInfo;
    expect(isQuarantined(device(false), cell("ready"))).toBe(false);
    expect(isQuarantined(device(true), cell("ready"))).toBe(true);
    expect(isQuarantined(device(false), cell("faulted", { quarantined: ["robot0"] }))).toBe(true);
    expect(isQuarantined(device(false), cell("faulted", { quarantined: ["robot1"] }))).toBe(false);
  });

  it("is asked, not worked out again elsewhere", () => {
    const sources = import.meta.glob("../**/*.{ts,tsx}", { eager: true, query: "?raw", import: "default" }) as Record<string, string>;
    const own = Object.entries(sources)
      .filter(([path]) => !path.includes("/mock/") && !/\.test\.tsx?$/.test(path) && path !== "./motionReadiness.ts" && path !== "./types.ts")
      .filter(([, text]) => /"autoRunning"|\.running\.length|\.quarantined\.includes\(\w+\.config\.id/.test(text))
      .map(([path]) => path);
    // The top bar picks a colour for each mode.
    expect(own).toEqual(["../screens/workbench/TopBar.tsx"]);
  });
});
