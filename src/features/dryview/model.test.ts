import { describe, expect, it } from "vitest";
import type { DryRunCollision, DryRunPoint, DryRunReport } from "../../api/types";
import { hitsUntil, playbackOf, sampleAt } from "./model";
import type { DryShown } from "./store";
import { workspaceReplay } from "./useWorkspaceReplay";

function report(path: DryRunPoint[] | undefined, collisions: DryRunCollision[] = [], simulatedMs = 0): DryRunReport {
  const p = { x: 0, y: 0, z: -300 };
  return {
    verdict: "completed",
    simulatedMs,
    realMs: 5,
    devices: [
      { id: "conveyor0", name: "Conveyor", profile: "conveyor", simulated: true, linesSent: 0 },
      {
        id: "robot0",
        name: "Delta X 3",
        profile: "delta-x-3",
        simulated: true,
        linesSent: 3,
        robot: { start: p, end: p, min: p, max: p, travelMm: 0, movingMs: 0, homedAtStart: true, ...(path ? { path } : {}) },
      },
    ],
    collisions,
    output: [],
    variables: [],
  };
}

const hit = (tMs: number | undefined, name: string, device = "robot0"): DryRunCollision => ({
  device,
  with: "keepOut",
  name,
  line: 2,
  at: { ...(tMs === undefined ? {} : { tMs }), x: 0, y: 0, z: -380 },
  depthMm: 4,
  times: 1,
});

// From home to X100 in 1 s, a wait of 0.5 s with the tool on, then down 50 mm in 0.5 s.
const path: DryRunPoint[] = [
  { tMs: 0, x: 0, y: 0, z: -300, tool: false },
  { tMs: 1000, x: 100, y: 0, z: -300, tool: false, line: 1 },
  { tMs: 1500, x: 100, y: 0, z: -300, tool: true, line: 2 },
  { tMs: 2000, x: 100, y: 0, z: -350, tool: true, line: 3 },
];

describe("playbackOf", () => {
  it("takes the robot's path, its collisions in time order and the duration", () => {
    const pb = playbackOf(report(path, [hit(1800, "B"), hit(1200, "A"), hit(100, "other", "robot1")], 1900), "robot0")!;
    expect(pb.device).toBe("robot0");
    expect(pb.points).toHaveLength(4);
    expect(pb.durationMs).toBe(2000);
    expect(pb.collisions.map((c) => c.name)).toEqual(["A", "B"]);
  });

  it("lasts the whole simulated time when the program runs on after the last move", () => {
    expect(playbackOf(report(path, [], 3500), "robot0")!.durationMs).toBe(3500);
  });

  it("has nothing for a device without a path, with one point, or not in the report", () => {
    expect(playbackOf(report(undefined), "robot0")).toBeNull();
    expect(playbackOf(report([path[0]]), "robot0")).toBeNull();
    expect(playbackOf(report(path), "conveyor0")).toBeNull();
    expect(playbackOf(report(path), "robot9")).toBeNull();
  });

  it("gives a point without a time the time of the one before", () => {
    const pb = playbackOf(report([{ x: 0, y: 0, z: 0 }, { tMs: 100, x: 1, y: 0, z: 0 }, { x: 2, y: 0, z: 0 }]), "robot0")!;
    expect(pb.points.map((p) => p.tMs)).toEqual([0, 100, 100]);
    expect(pb.durationMs).toBe(100);
  });
});

describe("workspaceReplay", () => {
  it("keeps the weld on its own arm and clears it on close", () => {
    const run = report(path);
    run.devices.push({ ...run.devices[1], id: "robot1" });
    const shown: DryShown = {
      report: run, program: "p", programName: "Weld", device: "robot1",
      scene: { boxes: [], parts: [], carried: null, weld: { start: [0, 0, -300], end: [100, 0, -300], torchLength: 150 } },
    };
    expect(workspaceReplay(shown, "robot0")).toMatchObject({ playback: { device: "robot0" }, load: null });
    expect(workspaceReplay(shown, "robot1").load?.scene).toBe(shown.scene);
    expect(workspaceReplay(null, "robot1")).toEqual({ playback: null, load: null });
  });

  it("uses the new hit geometry even when the names and times match", () => {
    const marker = hit(200, "A");
    const shown = { program: "p", programName: "Test", device: "robot0", report: report(path, [marker]) };
    const first = workspaceReplay(shown, "robot0").playback!;
    const next = structuredClone(shown);
    next.report.collisions![0].at.x = 12;
    const second = workspaceReplay(next, "robot0").playback!;
    expect(hitsUntil(first, 200)[0].at.x).toBe(0);
    expect(hitsUntil(second, 200)[0].at.x).toBe(12);
    expect(hitsUntil(second, 199)).toEqual([]);
  });
});

describe("sampleAt", () => {
  const pb = playbackOf(report(path), "robot0")!;

  it("is at the points themselves at their times", () => {
    expect(sampleAt(pb, 0)).toEqual({ x: 0, y: 0, z: -300, tool: false, line: null, joints: null, w: null });
    expect(sampleAt(pb, 1000)).toEqual({ x: 100, y: 0, z: -300, tool: false, line: 1, joints: null, w: null });
    expect(sampleAt(pb, 2000)).toEqual({ x: 100, y: 0, z: -350, tool: true, line: 3, joints: null, w: null });
  });

  it("goes in a straight line between two points, with the earlier point's tool and line", () => {
    expect(sampleAt(pb, 250)).toEqual({ x: 25, y: 0, z: -300, tool: false, line: null, joints: null, w: null });
    expect(sampleAt(pb, 1750)).toEqual({ x: 100, y: 0, z: -325, tool: true, line: 2, joints: null, w: null });
  });

  it("waits where the robot waited", () => {
    for (const t of [1000, 1100, 1250, 1499]) {
      const at = sampleAt(pb, t);
      expect([at.x, at.y, at.z], String(t)).toEqual([100, 0, -300]);
    }
    expect(sampleAt(pb, 1250).line).toBe(1);
  });

  it("keeps the time within the playback", () => {
    expect(sampleAt(pb, -50)).toEqual(sampleAt(pb, 0));
    expect(sampleAt(pb, 99999)).toEqual(sampleAt(pb, 2000));
    expect(sampleAt(pb, Number.NaN)).toEqual(sampleAt(pb, 0));
    // After the last move, until the end of the run: where the robot stopped.
    const longer = playbackOf(report(path, [], 3000), "robot0")!;
    expect(sampleAt(longer, 2600)).toEqual({ x: 100, y: 0, z: -350, tool: true, line: 3, joints: null, w: null });
  });

  it("turns an arm's joints evenly between two points", () => {
    const arm = playbackOf(
      report([
        { tMs: 0, x: 0, y: 700, z: 600, joints: [0, 0, 0, 0, -60, 0] },
        { tMs: 1000, x: 0, y: 700, z: 600, joints: [0, 0, 0, 0, -60, 90] },
      ]),
      "robot0",
    )!;
    expect(sampleAt(arm, 500).joints).toEqual([0, 0, 0, 0, -60, 45]);
    expect(sampleAt(pb, 500).joints).toBeNull();
  });

  it("jumps at once where two points share a time", () => {
    const jump = playbackOf(
      report([
        { tMs: 0, x: 0, y: 0, z: 0 },
        { tMs: 100, x: 10, y: 0, z: 0, line: 4 },
        { tMs: 100, x: 20, y: 0, z: 0, line: 5 },
        { tMs: 200, x: 30, y: 0, z: 0, line: 6 },
      ]),
      "robot0",
    )!;
    expect(sampleAt(jump, 99.9).x).toBeCloseTo(9.99);
    expect(sampleAt(jump, 100)).toMatchObject({ x: 20, line: 5 });
    expect(sampleAt(jump, 150)).toMatchObject({ x: 25, line: 5 });
  });

  it("works on a long path (binary search)", () => {
    const many: DryRunPoint[] = Array.from({ length: 3000 }, (_, i) => ({ tMs: i * 10, x: i, y: -i, z: -300, line: i + 1 }));
    const long = playbackOf(report(many), "robot0")!;
    expect(sampleAt(long, 12345)).toEqual({ x: 1234.5, y: -1234.5, z: -300, tool: false, line: 1235, joints: null, w: null });
    expect(sampleAt(long, 29990)).toMatchObject({ x: 2999, line: 3000 });
  });
});

describe("hitsUntil", () => {
  const pb = playbackOf(report(path, [hit(1800, "late"), hit(undefined, "untimed"), hit(1200, "mid")]), "robot0")!;

  it("gives the collisions that have happened, a collision without a time from the start", () => {
    expect(hitsUntil(pb, 0).map((c) => c.name)).toEqual(["untimed"]);
    expect(hitsUntil(pb, 1199).map((c) => c.name)).toEqual(["untimed"]);
    expect(hitsUntil(pb, 1200).map((c) => c.name)).toEqual(["untimed", "mid"]);
    expect(hitsUntil(pb, 5000).map((c) => c.name)).toEqual(["untimed", "mid", "late"]);
  });

  it("gives nothing when there are none", () => {
    expect(hitsUntil(playbackOf(report(path), "robot0")!, 2000)).toEqual([]);
  });
});

describe("plannedReport", () => {
  it("times a planned path at the planned speed so it plays like a dry run", async () => {
    const { plannedReport, PLANNED_SPEED_MM_S } = await import("./model");
    const report = plannedReport("robot0", "Elbot", "elbot", [
      { x: 0, y: 600, z: 400 },
      { x: 100, y: 600, z: 400, tool: true },
      { x: 100, y: 600, z: 300 },
    ]);
    const pb = playbackOf(report, "robot0")!;
    expect(pb.points.map((p) => p.tMs)).toEqual([0, 1000, 2000].map((ms) => (ms * 100) / PLANNED_SPEED_MM_S));
    expect(pb.collisions).toEqual([]);
    expect(sampleAt(pb, 500)).toMatchObject({ x: 50, y: 600, z: 400 });
    expect(report.devices[0].robot?.travelMm).toBe(200);
  });
});
