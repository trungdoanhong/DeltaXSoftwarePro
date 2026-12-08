import { describe, expect, it } from "vitest";
import type { DeviceInfo } from "../../types";
import { mockDryRun } from "./dryRun";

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
  });
});
