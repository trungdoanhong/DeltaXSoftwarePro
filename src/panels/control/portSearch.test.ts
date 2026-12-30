import { describe, expect, it } from "vitest";
import { mockProfiles } from "../../api/mock/devices/profiles";
import type { ConnectionState, DetectedDevice, DeviceInfo, DeviceKind, PortInfo } from "../../api/types";
import { portSuggestions, silentPort, unpluggedPort } from "./portSearch";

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
          identity: { handshake: kind === "conveyor" ? "YesXConveyor" : "YesDelta", model: null, firmware: null, extra: {} },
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
    expect(portSuggestions(robot, rows, [robot, conveyor], mockProfiles)).toEqual([
      { port: B, baud: 115200, profile: null, sharedWith: "conveyor0" },
    ]);
  });

  it("leaves out other models, silent ports and ports another device is connected through", () => {
    const robot = device("robot1", "robot", "delta-x-2", A);
    const other = device("robot2", "robot", "delta-x-2", C, "connected");
    const rows = [row(B, "robot", "delta-x-3"), row(C, "robot", "delta-x-2", "robot2"), row("/dev/cu.x", null)];
    expect(portSuggestions(robot, rows, [robot, other], mockProfiles)).toEqual([]);
    expect(portSuggestions(robot, [row(B, "robot", "delta-x-2")], [robot], mockProfiles)).toEqual([
      { port: B, baud: 115200, profile: "delta-x-2", sharedWith: null },
    ]);
  });

  it.each(["COM12", "/dev/ttyACM0", B])("filters replies on %s by handshake and registry match", (name) => {
    const robot = device("robot1", "robot", "delta-x-3", A);
    const arm = device("arm", "robot", "elbot", A);
    const offer = (target: DeviceInfo, reply: DetectedDevice) => portSuggestions(target, [reply], [target], mockProfiles);
    const delta = row(name, "robot");
    const elbot = row(name, "robot");
    elbot.probe!.identity.handshake = "YesElbot";
    delta.probe!.link = { type: "serial", port: name, baud: 57600 };
    expect(offer(robot, delta)).toEqual([{ port: name, baud: 57600, profile: null, sharedWith: null }]);
    expect(offer(arm, elbot)).toHaveLength(1);
    expect(offer(robot, elbot)).toEqual([]);
    expect(offer(arm, delta)).toEqual([]);
    Object.assign(delta.probe!.identity, { model: "DELTA_X_3", firmware: "2.0.0" });
    expect(offer(robot, delta)).toEqual([]);
    const belt = device("belt", "conveyor", "x-conveyor", A);
    expect(offer(belt, row(name, "conveyor"))).toHaveLength(1);
    expect(offer(belt, row(name, "conveyor", "desktop-conveyor"))).toEqual([]);
  });

  it("drops stale or inconsistent rows, then offers a fresh match after disconnect", () => {
    const robot = device("robot", "robot", "delta-x-2", A);
    const other = device("other", "robot", "delta-x-2", B, "connected");
    const valid = row(B, "robot", "delta-x-2");
    const stale = row(B, "robot", "delta-x-2", other.config.id);
    const wrongLink = row(C, "robot", "delta-x-2");
    wrongLink.port = port(B);
    expect(portSuggestions(robot, [valid], [robot, other], mockProfiles)).toEqual([]);
    expect(portSuggestions(robot, [stale, wrongLink], [robot], mockProfiles)).toEqual([]);
    expect(portSuggestions(robot, [valid], [robot], [])).toEqual([]);
    expect(portSuggestions(other, [row(A, "robot")], [other], mockProfiles)).toEqual([]);
    expect(portSuggestions(robot, [valid], [robot], mockProfiles)).toHaveLength(1);
  });
});

describe("a device that did not answer on its plugged-in port", () => {
  it("is searched for when the handshake got no answer from it there", () => {
    // The robot was saved on 1130; the sockets swapped, an X Conveyor answers there now.
    const robot = device("robot1", "robot", "delta-x-2", "/dev/cu.usbserial-1130");
    expect(silentPort(robot)).toBeNull();
    const failed = { ...robot, lastError: { code: "notRecognized" as const, message: "no `YesDelta` in reply to `IsDelta`" } };
    expect(silentPort(failed)).toBe("/dev/cu.usbserial-1130");
    const timeout = { ...robot, lastError: { code: "timeout" as const, message: "slow" } };
    expect(silentPort(timeout)).toBeNull();
    const rows = [row("/dev/cu.usbserial-1130", "conveyor", "x-conveyor", "conveyor0"), row("/dev/cu.usbserial-1140", "robot", "delta-x-2")];
    const conveyor = device("conveyor0", "conveyor", "x-conveyor", "/dev/cu.usbserial-1130");
    expect(portSuggestions(failed, rows, [failed, conveyor], mockProfiles).map((s) => s.port)).toEqual(["/dev/cu.usbserial-1140"]);
  });
});
