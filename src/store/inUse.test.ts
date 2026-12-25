import { describe, expect, it } from "vitest";
import type { DeviceInfo, DeviceKind } from "../api/types";
import { deviceInUse, programDevice, robotInUse } from "./inUse";

const device = (id: string, kind: DeviceKind) => ({ config: { id, kind }, connection: "disconnected", state: { robot: null } }) as DeviceInfo;
const belt = device("conveyor0", "conveyor");
const one = device("robot0", "robot");
const two = device("robot1", "robot");

describe("the device in use", () => {
  it("is the selected one, else the first", () => {
    expect(deviceInUse([belt, one, two], "robot1")).toBe(two);
    expect(deviceInUse([belt, one, two], null)).toBe(belt);
    // Selected, then removed from the project.
    expect(deviceInUse([belt, one], "robot1")).toBe(belt);
    expect(deviceInUse([], "robot1")).toBeUndefined();
  });

  it("is a robot where only a robot will do", () => {
    expect(robotInUse([belt, one, two], "conveyor0")).toBe(one);
    expect(robotInUse([belt, one, two], "robot1")).toBe(two);
    expect(robotInUse([belt], "conveyor0")).toBeUndefined();
  });

  it("is the first robot for a program set to none, connected or not, whatever is selected", () => {
    expect(programDevice([belt, one, two])).toBe(one);
    expect(programDevice([belt])).toBe(belt);
    expect(programDevice([])).toBeUndefined();
  });
});
