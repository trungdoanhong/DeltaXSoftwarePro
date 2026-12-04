import { describe, expect, it } from "vitest";
import type { ConnectionState, DetectedDevice, DeviceInfo, DeviceKind, PortInfo } from "../../api/types";
import { portSuggestions, unpluggedPort } from "./portSearch";

function device(id: string, kind: DeviceKind, profile: string, port: string, connection: ConnectionState = "disconnected"): DeviceInfo {
  return {
    config: {
      id,
      name: id,
      kind,
      profile,
      link: { type: "serial", port, baud: 115200 },
      autoConnect: false,
      options: { workspace: null, safeZ: null, endEffector: "none" },
    },
    connection,
    lastError: null,
    identity: null,
    queue: { pending: 0, inFlight: null, quarantined: false, quarantineReason: null },
    state: { robot: null, conveyor: null, encoder: null, slider: null },
  };
}

const port = (name: string): PortInfo => ({
  name,
  label: name,
  kind: "usb",
  vid: null,
  pid: null,
  serialNumber: null,
  manufacturer: null,
  product: null,
});

function row(name: string, kind: DeviceKind | null, profile: string | null = null, bound: string | null = null): DetectedDevice {
  return {
    port: port(name),
    probe: kind
      ? {
          link: { type: "serial", port: name, baud: 115200 },
          kind,
          profile,
          identity: { handshake: "YesDelta", model: null, firmware: null, extra: {} },
        }
      : null,
    error: null,
    device: bound,
  };
}

const A = "/dev/cu.usbserial-1140";
const B = "/dev/cu.usbserial-1130";
const C = "/dev/cu.usbserial-1120";

describe("a saved port that is not plugged in", () => {
  it("is noticed only for a serial link the system does not list", () => {
    const robot = device("robot1", "robot", "delta-x-2", A);
    expect(unpluggedPort(robot, [port(B)])).toBe(A);
    expect(unpluggedPort(robot, [port(A), port(B)])).toBeNull();
    const sim: DeviceInfo = { ...robot, config: { ...robot.config, link: { type: "simulated", model: "delta-x-2" } } };
    expect(unpluggedPort(sim, [])).toBeNull();
  });

  it("offers the ports where the same kind of device answers", () => {
    // The robot moved from socket 1140 to 1130, where the (unplugged) conveyor was saved.
    const robot = device("robot1", "robot", "delta-x-2", A);
    const conveyor = device("conveyor0", "conveyor", "x-conveyor", B);
    const rows = [row(B, "robot", null, "conveyor0"), row(C, "conveyor", "x-conveyor")];
    expect(portSuggestions(robot, rows, [robot, conveyor])).toEqual([
      { port: B, profile: null, sharedWith: "conveyor0" },
    ]);
  });

  it("leaves out other models, silent ports and ports another device is connected through", () => {
    const robot = device("robot1", "robot", "delta-x-2", A);
    const other = device("robot2", "robot", "delta-x-2", C, "connected");
    const rows = [row(B, "robot", "delta-x-3"), row(C, "robot", "delta-x-2", "robot2"), row("/dev/cu.x", null)];
    expect(portSuggestions(robot, rows, [robot, other])).toEqual([]);
    expect(portSuggestions(robot, [row(B, "robot", "delta-x-2")], [robot])).toEqual([
      { port: B, profile: "delta-x-2", sharedWith: null },
    ]);
  });
});
