import { describe, expect, it } from "vitest";
import type { DeviceInfo } from "../../types";
import { mockDryRun, thinPath } from "./dryRun";

/** A homed robot standing at (0, 0, -300), with the given obstacles. */
function robot(options: Partial<DeviceInfo["config"]["options"]> = {}): DeviceInfo {
  return {
    config: {
      id: "robot0",
      name: "Delta X 3",
      kind: "robot",
      profile: "delta-x-3",
      options: { workspace: null, safeZ: null, endEffector: "vacuum", ...options },
    },
    state: { robot: { homed: "homed", position: { x: 0, y: 0, z: -300 } } },
  } as unknown as DeviceInfo;
}

describe("the mock dry run", () => {
  it("reports only the last assignment to each variable in a feeder loop", () => {
    const source = "#Found = 0\n#InBatch = 0\n#Found = 1\n#InBatch = 0";
    const report = mockDryRun({ source }, source, robot());
    expect(report.variables.map(v => [v.name, v.after])).toEqual([
      ["Found", { type: "number", value: 1 }], ["InBatch", { type: "number", value: 0 }],
    ]);
  });

  it("walks the moves and counts the tool", () => {
    const report = mockDryRun({ source: "" }, "G01 X100 F100\nM03\nM05\nM03\n", robot());
    expect(report.verdict).toBe("completed");
    const r = report.devices[0].robot!;
    expect(r.travelMm).toBe(100);
    expect(r.movingMs).toBe(1000);
    expect(r.toolOn).toBe(2);
    expect(report.collisions).toEqual([]);
  });

  it("reports the table and a keep-out box with their lines", () => {
    const keepOut = [{ name: "Feeder", xMin: 20, xMax: 60, yMin: -20, yMax: 20, topZ: -360 }];
    const source = "G01 X0 Y0 Z-370\nG01 Z-395\nG01 Z-370\nG01 X100 Z-380\n";
    const report = mockDryRun({ source }, source, robot({ tableZ: -390, keepOut }));
    expect(report.collisions!.map((c) => [c.with, c.name, c.line])).toEqual([
      ["table", undefined, 2],
      ["keepOut", "Feeder", 4],
    ]);
    expect(report.collisions![0].depthMm).toBe(5);
  });

  it("does not run a text with errors, nor move a robot that is not homed", () => {
    expect(mockDryRun({ source: "" }, "IF\n", robot()).verdict).toBe("invalid");
    const report = mockDryRun({ source: "" }, "G01 X10\n", robot());
    expect(report.verdict).toBe("completed");
    const cold = robot();
    (cold.state.robot as { homed: string }).homed = "unknown";
    const stopped = mockDryRun({ source: "" }, "G01 X10\n", cold);
    expect([stopped.verdict, stopped.error?.line]).toEqual(["faulted", 1]);
    expect(mockDryRun({ source: "", homed: true }, "G01 X10\n", cold).verdict).toBe("completed");
    // G28 in the program homes it.
    const homing = mockDryRun({ source: "", path: true }, "G28\nG01 X10\n", cold);
    expect(homing.verdict).toBe("completed");
    expect(homing.devices[0].robot!.homedAtStart).toBe(false);
    expect(homing.devices[0].robot!.path!.map((p) => [p.tMs, p.x, p.line])).toEqual([
      [0, 0, undefined],
      [0, 0, 1],
      [500, 0, 2],
      [550, 10, 2],
    ]);
  });

  it("gives the path with the line of each point, waiting where the program waits", () => {
    const source = "G01 X100 F100\nM03\nG04 P500\nG01 Z-350\nM05\n";
    const report = mockDryRun({ source, path: true }, source, robot());
    const path = report.devices[0].robot!.path!;
    expect(path.map((p) => [p.tMs, p.x, p.z, p.tool ?? false, p.line])).toEqual([
      [0, 0, -300, false, undefined],
      [0, 0, -300, false, 1],
      [1000, 100, -300, true, 2],
      [1010, 100, -300, true, 3],
      [1510, 100, -300, true, 4],
      [2010, 100, -350, false, 5],
    ]);
    expect(report.simulatedMs).toBe(2020);
    expect(mockDryRun({ source }, source, robot()).devices[0].robot!.path).toBeUndefined();
  });

  it("times a collision on the path", () => {
    const keepOut = [{ name: "Feeder", xMin: 40, xMax: 60, yMin: -20, yMax: 20, topZ: -280 }];
    const source = "G01 X100 F100\n";
    const report = mockDryRun({ source, path: true }, source, robot({ keepOut }));
    expect(report.collisions!.map((c) => [c.name, c.line, c.at.tMs])).toEqual([["Feeder", 1, 400]]);
  });

  it("keeps at most the points asked for, with the ends and where the robot stopped", () => {
    const source = Array.from({ length: 200 }, (_, i) => `G01 X${i % 2 ? 50 : -50} Y${i}`).join("\n") + "\nG04 P100\nG01 X0 Y0\n";
    const report = mockDryRun({ source, path: true, pathPoints: 20 }, source, robot());
    const path = report.devices[0].robot!.path!;
    expect(path.length).toBeLessThanOrEqual(20);
    expect(path[0].tMs).toBe(0);
    expect(path.at(-1)!.line).toBe(202);
    // The wait on line 201 is still there: two points at the same place, 100 ms apart.
    const wait = path.findIndex((p) => p.line === 201);
    expect(path[wait + 1].tMs! - path[wait].tMs!).toBe(100);
    expect([path[wait + 1].x, path[wait + 1].y]).toEqual([path[wait].x, path[wait].y]);
  });

  it("thins a path keeping its order", () => {
    const points = Array.from({ length: 50 }, (_, i) => ({ tMs: i, x: i, y: 0, z: 0 }));
    const thin = thinPath(points, 10);
    expect(thin).toHaveLength(10);
    expect(thin[0]).toBe(points[0]);
    expect(thin.at(-1)).toBe(points[49]);
    expect(thin.map((p) => p.tMs)).toEqual([...thin.map((p) => p.tMs!)].sort((a, b) => a - b));
    expect(thinPath(points, 100)).toBe(points);
  });
});
