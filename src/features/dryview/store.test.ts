import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { DryRunReport } from "../../api/types";
import { dryView, shownDurationMs, useDryView, type DryShown } from "./store";

const p = { x: 0, y: 0, z: -300 };
const report: DryRunReport = {
  verdict: "completed",
  simulatedMs: 1000,
  realMs: 3,
  devices: [
    {
      id: "robot0",
      name: "Delta X 3",
      profile: "delta-x-3",
      simulated: true,
      linesSent: 1,
      robot: {
        start: p,
        end: p,
        min: p,
        max: p,
        travelMm: 100,
        movingMs: 1000,
        homedAtStart: true,
        path: [
          { tMs: 0, ...p },
          { tMs: 1000, x: 100, y: 0, z: -300, line: 1 },
        ],
      },
    },
  ],
  output: [],
  variables: [],
};
const shown: DryShown = { report, program: "p1", programName: "Pick", device: "robot0" };

describe("the dry-run view store", () => {
  beforeEach(() => vi.useFakeTimers());
  afterEach(() => {
    dryView.close();
    vi.useRealTimers();
  });

  it("shows a run from the start, playing, and plays it to the end at the chosen speed", () => {
    dryView.show(shown);
    expect(useDryView.getState()).toMatchObject({ shown, at: 0, playing: true });
    dryView.setSpeed(2);
    vi.advanceTimersByTime(300);
    const at = useDryView.getState().at;
    expect(at).toBeGreaterThan(400);
    expect(at).toBeLessThan(1000);
    vi.advanceTimersByTime(1000);
    expect(useDryView.getState()).toMatchObject({ at: 1000, playing: false });
  });

  it("keeps the time within the run, and plays again from the start at the end", () => {
    dryView.show(shown);
    dryView.setPlaying(false);
    dryView.setAt(5000);
    expect(useDryView.getState().at).toBe(1000);
    dryView.setAt(-5);
    expect(useDryView.getState().at).toBe(0);
    dryView.setAt(1000);
    dryView.setPlaying(true);
    expect(useDryView.getState()).toMatchObject({ at: 0, playing: true });
  });

  it("opens at the start of a weld and keeps the approach available", () => {
    const run = structuredClone(shown);
    run.scene = { boxes: [], parts: [], carried: null, weld: { start: [0, 0, -300], end: [100, 0, -300], torchLength: 150 } };
    const path = run.report.devices[0].robot!.path!;
    path[0].tMs = 300;
    path.unshift({ ...p, z: -200, tMs: 0 });
    dryView.show(run);
    expect(useDryView.getState().at).toBe(300);
    dryView.setAt(0);
    expect(useDryView.getState().at).toBe(0);
  });

  it("stands still when paused, and forgets the run when closed", () => {
    dryView.show(shown);
    dryView.setPlaying(false);
    dryView.setAt(250);
    vi.advanceTimersByTime(500);
    expect(useDryView.getState().at).toBe(250);
    dryView.close();
    expect(useDryView.getState()).toMatchObject({ shown: null, at: 0, playing: false });
    expect(shownDurationMs(null)).toBe(0);
  });
});
