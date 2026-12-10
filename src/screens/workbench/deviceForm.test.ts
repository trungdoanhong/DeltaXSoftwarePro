import { describe, expect, it } from "vitest";
import type { DeviceConfig, DeviceInfo, ProfileInfo } from "../../api/types";
import { asModel, deviceNameProblem, hostProblem, MAX_DEVICE_NAME, modelChoices, parseTcpPort, simulatorSizes } from "./deviceForm";
import { deviceTone, isQuarantined, linkText, programName } from "./deviceText";
import { humanizeId, panelTitle, panelTitleKey } from "./panelTitle";

describe("hostProblem", () => {
  it("accepts addresses and host names", () => {
    for (const host of ["192.168.1.20", " 10.0.0.5 ", "robot.local", "delta-x3", "localhost"]) {
      expect(hostProblem(host)).toBeNull();
    }
  });

  it("asks for an address when the field is empty", () => {
    expect(hostProblem("")).toBe("device.error.host.empty");
    expect(hostProblem("   ")).toBe("device.error.host.empty");
  });

  it("refuses URLs, ports, paths and spaces", () => {
    for (const host of ["http://192.168.1.20", "192.168.1.20:8844", "robot.local/api", "my robot", "user@host", "a".repeat(254)]) {
      expect(hostProblem(host)).toBe("device.error.host.invalid");
    }
  });
});

describe("parseTcpPort", () => {
  it("reads whole numbers from 1 to 65535", () => {
    expect(parseTcpPort("8844")).toBe(8844);
    expect(parseTcpPort(" 1 ")).toBe(1);
    expect(parseTcpPort("65535")).toBe(65535);
  });

  it("refuses everything else", () => {
    for (const text of ["", "0", "65536", "-1", "80.5", "8e3", "port", "123456", "0x50"]) {
      expect(parseTcpPort(text)).toBeNull();
    }
  });
});

describe("deviceNameProblem", () => {
  const taken = ["Delta X 3", "X Conveyor"];

  it("accepts a new name", () => {
    expect(deviceNameProblem("Pick robot", taken)).toBeNull();
    expect(deviceNameProblem("x".repeat(MAX_DEVICE_NAME), taken)).toBeNull();
  });

  it("refuses an empty, too long or already used name", () => {
    expect(deviceNameProblem("  ", taken)).toBe("device.error.name.empty");
    expect(deviceNameProblem("x".repeat(MAX_DEVICE_NAME + 1), taken)).toBe("device.error.name.long");
    expect(deviceNameProblem(" delta x 3 ", taken)).toBe("device.error.name.taken");
  });
});

function device(patch: Partial<DeviceInfo> & { quarantined?: boolean }): DeviceInfo {
  return {
    config: {
      id: "robot0",
      name: "Delta X 3",
      kind: "robot",
      profile: "delta-x-3",
      link: { type: "serial", port: "COM5", baud: 115200 },
      autoConnect: false,
      options: { workspace: null, safeZ: null, endEffector: "none" },
    },
    connection: "connected",
    lastError: null,
    identity: null,
    queue: { pending: 0, inFlight: null, quarantined: patch.quarantined ?? false, quarantineReason: null },
    state: { robot: null, conveyor: null, encoder: null, slider: null },
    ...patch,
  };
}

describe("device text", () => {
  it("describes where a device is reached", () => {
    expect(linkText({ type: "serial", port: "COM5", baud: 115200 }, "Simulated")).toBe("COM5");
    expect(linkText({ type: "serial", port: "/dev/cu.usbserial-1420", baud: 115200 }, "Simulated")).toBe("cu.usbserial-1420");
    expect(linkText({ type: "tcp", host: "192.168.1.20", port: 8844 }, "Simulated")).toBe("192.168.1.20:8844");
    expect(linkText({ type: "simulated", model: "delta-x-3" }, "Simulated")).toBe("Simulated");
  });

  it("gives every connection state one tone, and a held device its own", () => {
    expect(deviceTone(device({ connection: "connected" }), false)).toBe("ok");
    expect(deviceTone(device({ connection: "connecting" }), false)).toBe("busy");
    expect(deviceTone(device({ connection: "identifying" }), false)).toBe("busy");
    expect(deviceTone(device({ connection: "lost" }), false)).toBe("bad");
    expect(deviceTone(device({ connection: "disconnected" }), false)).toBe("off");
    expect(deviceTone(device({ connection: "connected" }), true)).toBe("held");
  });

  it("treats a device as held when its queue or the cell says so", () => {
    expect(isQuarantined(device({}), [])).toBe(false);
    expect(isQuarantined(device({ quarantined: true }), [])).toBe(true);
    expect(isQuarantined(device({}), ["robot0"])).toBe(true);
    expect(isQuarantined(device({}), ["conveyor0"])).toBe(false);
  });

  it("shows a program by the name the user gave it", () => {
    expect(programName({ id: "pick-place", name: "Pick & place" })).toBe("Pick & place");
    expect(programName({ id: "pick-place", name: "  " })).toBe("pick-place");
  });
});

describe("panel titles", () => {
  it("uses the panel's own key when it has text", () => {
    expect(panelTitleKey({ id: "anything", titleKey: "common.close" })).toBe("common.close");
    expect(panelTitle({ id: "anything", titleKey: "common.close" })).toBe("Close");
  });

  it("falls back to the shell's stand-in for the built-in panels", () => {
    expect(panelTitleKey({ id: "console", titleKey: "no.such.key" })).toBe("dock.panel.console");
    expect(panelTitle({ id: "variables", titleKey: "no.such.key" })).toBe("Variables");
  });

  it("makes a readable title from the id as the last resort", () => {
    expect(panelTitleKey({ id: "tool-offsets", titleKey: "no.such.key" })).toBe("no.such.key");
    expect(panelTitle({ id: "tool-offsets", titleKey: "no.such.key" })).toBe("Tool offsets");
    expect(humanizeId("camera")).toBe("Camera");
    expect(humanizeId("io_map")).toBe("Io map");
  });
});

describe("changing a device's model", () => {
  const profile = (id: string, kind: ProfileInfo["kind"], baud = 115200) => ({ id, kind, baud, name: id }) as ProfileInfo;
  const profiles = [profile("delta-x-3", "robot"), profile("delta-x-2", "robot"), profile("x-conveyor", "conveyor"), profile("modbus-io", "io", 9600)];
  const robot: DeviceConfig = {
    id: "robot0",
    name: "Delta X 3",
    kind: "robot",
    profile: "delta-x-3",
    link: { type: "serial", port: "/dev/cu.usbserial-1140", baud: 115200 },
    autoConnect: true,
    options: { workspace: { radius: 120, zMin: -400, zMax: -300, u: null, v: null, w: null }, safeZ: -320, endEffector: "vacuum" },
  };

  it("offers the models that speak over the same kind of link", () => {
    expect(modelChoices(profiles, robot).map((p) => p.id)).toEqual(["delta-x-3", "delta-x-2", "x-conveyor"]);
    expect(modelChoices(profiles, { ...robot, kind: "io" }).map((p) => p.id)).toEqual(["modbus-io"]);
  });

  it("drops what was set for the old model and keeps the rest", () => {
    const next = asModel(robot, profiles[0], profiles[1]);
    expect(next).toMatchObject({ id: "robot0", name: "Delta X 3", profile: "delta-x-2", kind: "robot", autoConnect: true });
    // A name that was only the old model's follows the model; a name the user gave stays.
    const named = { ...profiles[0], name: "Delta X 3" };
    expect(asModel(robot, named, profiles[1]).name).toBe("delta-x-2");
    expect(asModel({ ...robot, name: "Picker" }, named, profiles[1]).name).toBe("Picker");
    expect(next.options).toEqual({ workspace: null, safeZ: null, endEffector: "none" });
    expect(next.link).toEqual(robot.link);
    expect(asModel(robot, profiles[0], profiles[2]).kind).toBe("conveyor");
  });

  it("follows the new model's serial speed unless the old one had been changed", () => {
    const slow = profile("slow", "robot", 9600);
    expect(asModel(robot, profiles[0], slow).link).toMatchObject({ baud: 9600 });
    const typed = { ...robot, link: { ...robot.link, baud: 57600 } };
    expect(asModel(typed, profiles[0], slow).link).toMatchObject({ baud: 57600 });
  });

  it("lets a simulator change its size, not its model", () => {
    const sized = (id: string, name: string) => ({ id, name, kind: "robot", family: "delta-xs", simulated: true, baud: 115200 }) as ProfileInfo;
    const all = [
      { ...profile("delta-x-3", "robot"), simulated: true, family: "delta-x3" },
      sized("delta-x-s-d400", "Delta X S D400"),
      sized("delta-x-s-d600", "Delta X S D600"),
      sized("delta-x-s-d800", "Delta X S D800"),
    ] as ProfileInfo[];
    const sim: DeviceConfig = { ...robot, name: "Delta X S D600", profile: "delta-x-s-d600", link: { type: "simulated", model: "delta-x-s-d600" } };
    expect(simulatorSizes(all, sim).map((p) => p.id)).toEqual(["delta-x-s-d400", "delta-x-s-d600", "delta-x-s-d800"]);
    // A robot in one size, or a real device, has no sizes to offer here.
    expect(simulatorSizes(all, { ...sim, profile: "delta-x-3", link: { type: "simulated", model: "delta-x-3" } })).toEqual([]);
    expect(simulatorSizes(all, { ...sim, link: robot.link })).toEqual([]);
    // The simulator becomes one of the new size: the core refuses a link that plays another model.
    const next = asModel(sim, all[2], all[3]);
    expect(next).toMatchObject({ id: "robot0", name: "Delta X S D800", profile: "delta-x-s-d800" });
    expect(next.link).toEqual({ type: "simulated", model: "delta-x-s-d800" });
  });
});
