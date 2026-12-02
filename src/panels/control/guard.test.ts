import { describe, expect, it } from "vitest";
import type { CellState, ConnectionState, DeviceInfo, ProfileInfo } from "../../api/types";
import { mockProfiles } from "../../api/mock/devices/profiles";
import {
  axisRange,
  axisUnit,
  canStop,
  controlBlock,
  deviceBlock,
  motionBlock,
  pickMotion,
  readBlock,
  stepLabel,
  supportedMotion,
  toolRange,
} from "./guard";

const ready: CellState = { mode: "ready", fault: null, quarantined: [], running: [] };

function device(connection: ConnectionState, quarantined = false): DeviceInfo {
  return {
    config: {
      id: "robot0",
      name: "Delta X 3",
      kind: "robot",
      profile: "delta-x-3",
      link: { type: "simulated", model: "delta-x-3" },
      autoConnect: false,
      options: { workspace: null, safeZ: null, endEffector: "vacuum" },
    },
    connection,
    lastError: null,
    identity: null,
    queue: { pending: 0, inFlight: null, quarantined, quarantineReason: quarantined ? "no answer" : null },
    state: { robot: null, conveyor: null, encoder: null, slider: null },
  };
}

const profile = (id: string): ProfileInfo => {
  const found = mockProfiles.find((p) => p.id === id);
  if (!found) throw new Error(`no profile ${id}`);
  return found;
};

describe("deviceBlock", () => {
  it("allows manual control of a connected device in a ready cell", () => {
    expect(deviceBlock(device("connected"), ready)).toBeNull();
  });

  it("names the connection state first", () => {
    expect(deviceBlock(device("connecting"), ready)).toBe("connecting");
    expect(deviceBlock(device("identifying"), ready)).toBe("connecting");
    expect(deviceBlock(device("lost"), ready)).toBe("lost");
    expect(deviceBlock(device("disconnected"), { ...ready, mode: "faulted" })).toBe("notConnected");
  });

  it("puts a held device before the cell's fault", () => {
    const faulted: CellState = { ...ready, mode: "faulted", quarantined: ["robot0"] };
    expect(deviceBlock(device("connected", true), faulted)).toBe("quarantined");
    expect(deviceBlock(device("connected"), faulted)).toBe("quarantined");
    expect(deviceBlock(device("connected"), { ...faulted, quarantined: ["conveyor0"] })).toBe("fault");
  });

  it("blocks manual control while a program runs or the cell changes state", () => {
    expect(deviceBlock(device("connected"), { ...ready, mode: "autoRunning" })).toBe("programRunning");
    expect(deviceBlock(device("connected"), { ...ready, mode: "stopping" })).toBe("cellBusy");
    expect(deviceBlock(device("connected"), { ...ready, mode: "recovering" })).toBe("cellBusy");
  });
});

describe("readBlock and motionBlock", () => {
  it("lets values be read while a program runs, but nothing else", () => {
    expect(readBlock("programRunning")).toBeNull();
    expect(readBlock("fault")).toBe("fault");
    expect(readBlock(null)).toBeNull();
  });

  it("asks for homing only when the safety setting does", () => {
    expect(motionBlock(null, "unknown", true)).toBe("notHomed");
    expect(motionBlock(null, "unknown", false)).toBeNull();
    expect(motionBlock(null, "homed", true)).toBeNull();
    expect(motionBlock(null, "homing", false)).toBe("homing");
  });

  it("reports the device block before the homing state", () => {
    expect(motionBlock("programRunning", "unknown", true)).toBe("programRunning");
  });

  it("lets a stopped robot do nothing but home", () => {
    expect(controlBlock(null, false)).toBeNull();
    expect(controlBlock(null, true)).toBe("stopped");
    // What is wrong with the device or the cell comes first.
    expect(controlBlock("fault", true)).toBe("fault");
    // Stopped wins over "not homed": Home is the answer to both.
    expect(motionBlock(controlBlock(null, true), "unknown", true)).toBe("stopped");
    expect(readBlock(controlBlock(null, true))).toBe("stopped");
  });
});

describe("canStop", () => {
  it("is possible whenever there is a link", () => {
    expect(canStop(device("connected", true))).toBe(true);
    expect(canStop(device("disconnected"))).toBe(false);
    expect(canStop(device("lost"))).toBe(false);
  });
});

describe("profile helpers", () => {
  it("derives axis limits from the workspace", () => {
    const x3 = profile("delta-x-3");
    expect(axisRange(x3, "x")).toEqual({ min: -170, max: 170 });
    expect(axisRange(x3, "z")).toEqual({ min: -518, max: -300 });
    expect(axisRange(x3, "w")).toEqual({ min: 0, max: 360 });
    expect(axisRange(x3, "v")).toBeNull();
    expect(axisRange(profile("generic"), "x")).toBeNull();
  });

  it("lists only the motion parameters a model has", () => {
    expect(supportedMotion(profile("delta-x-3"))).toEqual(["feed", "accel", "jerk", "startSpeed", "endSpeed"]);
    expect(supportedMotion(profile("delta-x-2"))).toEqual(["feed", "accel", "startSpeed", "endSpeed"]);
    expect(supportedMotion(profile("x-encoder"))).toEqual([]);
  });

  it("picks the filled-in, supported parameters", () => {
    expect(pickMotion({ feed: 100, accel: null, jerk: 5 }, ["feed", "accel"])).toEqual({ feed: 100 });
  });

  it("knows which tools take a level, from the model's own data", () => {
    const x2 = profile("delta-x-2");
    expect(toolRange(x2, "gripper")).toEqual({ min: 0, max: 100 });
    expect(toolRange(x2, "laser")).toEqual({ min: 0, max: 255 });
    expect(toolRange(x2, "vacuum")).toBeNull();
    // A model without that tool has no level for it.
    expect(toolRange(profile("delta-x-3"), "laser")).toBeNull();
  });

  it("writes steps and units plainly", () => {
    expect(stepLabel(0.1)).toBe("0.1");
    expect(stepLabel(5)).toBe("5");
    expect(stepLabel(0.1 + 0.2)).toBe("0.3");
    expect(axisUnit("z")).toBe("mm");
    expect(axisUnit("w")).toBe("°");
  });
});
