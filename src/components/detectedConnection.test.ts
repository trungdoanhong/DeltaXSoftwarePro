import { describe, expect, it } from "vitest";
import { findProfile, mockProfiles } from "../api/mock/devices/profiles";
import type { ConnectionState, DetectedDevice, DeviceInfo, DeviceKind } from "../api/types";
import { modelPicks } from "./modelPicks";
import { detectedConnection, scanTarget } from "./detectedConnection";

const port = {
  name: "COM7", label: "USB Serial (COM7)", kind: "usb", vid: null, pid: null,
  serialNumber: null, manufacturer: null, product: null,
} as const;
const link = { type: "serial", port: port.name, baud: 115200 } as const;
const silent: DetectedDevice = { port, device: null, probe: null, error: null };

function scanned(kind: DeviceKind, handshake: string, profile: string | null = null): DetectedDevice {
  return { ...silent, probe: { link, kind, profile, identity: { handshake, model: null, firmware: null, extra: {} } } };
}

function saved(profile: string, connection: ConnectionState = "disconnected"): DeviceInfo {
  const { kind, name } = findProfile(profile)!;
  return {
    config: {
      id: kind + "0", kind, name, profile, link, autoConnect: false,
      options: { workspace: null, safeZ: null, endEffector: "none" },
    },
    connection,
    lastError: null,
    identity: null,
    queue: { pending: 0, inFlight: null, quarantined: false, quarantineReason: null },
    state: { robot: null, conveyor: null, encoder: null, slider: null },
  };
}

function resolve(item: DetectedDevice, choice = "", bound?: DeviceInfo) {
  return detectedConnection(item, bound, mockProfiles, choice);
}

describe("Add Device after a serial scan", () => {
  it("uses the exact detected profile even if an old selection remains on this COM port", () => {
    const item = scanned("conveyor", "YesXConveyor", "x-conveyor");
    expect(resolve(item, "desktop-conveyor")).toEqual({
      conflict: false, unmatched: false, detected: findProfile("x-conveyor"), choices: [], selected: undefined,
    });
  });

  it("keeps one-click connect for a recognized Delta X and checks the saved model on a reused port", () => {
    const robot = scanned("robot", "YesDelta", "delta-x-3");
    expect(resolve(robot, "delta-x-2").detected).toBe(findProfile("delta-x-3"));
    expect(resolve(robot, "", saved("delta-x-3")).conflict).toBe(false);
    expect(resolve(robot, "", saved("delta-x-2")).conflict).toBe(true);
  });

  it("requires an explicit conveyor model for a bare family response", () => {
    const item = scanned("conveyor", "YesXConveyor");
    const result = resolve(item);
    expect(result.detected).toBeUndefined();
    expect(result.choices.map((p) => p.id)).toEqual(["x-conveyor", "desktop-conveyor"]);
    expect(result.selected).toBeUndefined();
    expect(resolve(item, "desktop-conveyor").selected).toBe(findProfile("desktop-conveyor"));
    expect(resolve(item, "x-encoder").selected).toBeUndefined();
  });

  it.each([
    ["DELTA_XS_V4_D800", "V1.0"],
    ["DELTA_X_3", "2.0.0"],
    ["DELTA_X_3", null],
  ])("does not override a registry mismatch for %s firmware %s", (model, firmware) => {
    const item = scanned("robot", "YesDelta");
    Object.assign(item.probe!.identity, { model, firmware });
    expect(resolve(item, "delta-x-3")).toMatchObject({ unmatched: true, choices: [], selected: undefined });
    expect(resolve(item, "", saved("delta-x-3")).unmatched).toBe(true);
  });

  it("does not substitute a conveyor profile missing from the registry", () => {
    const item = scanned("conveyor", "YesXConveyor", "unknown-board");
    expect(resolve(item, "x-conveyor")).toMatchObject({ unmatched: true, choices: [], selected: undefined });
  });

  it("keeps Delta X sizes grouped and rejects stale choices from the other robot family", () => {
    const delta = resolve(scanned("robot", "YesDelta"), "elbot");
    expect(delta.selected).toBeUndefined();
    expect(modelPicks(delta.choices).map((model) => model.sizes.map((size) => size.id))).toEqual([
      ["delta-x-3"], ["delta-x-2"], ["delta-x-s-d400", "delta-x-s-d600", "delta-x-s-d800"],
    ]);
    expect(resolve(scanned("robot", "YesDelta"), "delta-x-2").selected).toBe(findProfile("delta-x-2"));
    const elbot = resolve(scanned("robot", "YesElbot"), "delta-x-3");
    expect(elbot.choices).toEqual([findProfile("elbot")]);
    expect(elbot.selected).toBeUndefined();
  });

  it("keeps manual selection for an unchecked or silent port without offering the simulated welder", () => {
    expect(resolve(silent).choices).toEqual(mockProfiles.filter((p) => p.id !== "welder-sim"));
    expect(resolve(silent, "welder-sim").selected).toBeUndefined();
    expect(resolve(silent, "slider-x").selected).toBe(findProfile("slider-x"));
    expect(resolve(silent, "", saved("elbot")).conflict).toBe(false);
    expect(scanTarget(silent, { ...findProfile("slider-x")!, baud: 9600 })).toEqual([{ ...link, baud: 9600 }, "slider-x"]);
  });

  it("refuses a scan that reports a different port than the one displayed", () => {
    const item = scanned("robot", "YesDelta", "delta-x-3");
    item.probe!.link = { ...link, port: "COM8" };
    expect(resolve(item)).toMatchObject({ unmatched: true, detected: undefined, choices: [] });
    expect(resolve(item, "", saved("delta-x-3")).unmatched).toBe(true);
  });

  it("refuses a reused COM port if its kind, model or handshake contradicts the saved device", () => {
    const belt = saved("x-conveyor", "lost");
    expect(resolve(scanned("robot", "YesDelta"), "", belt).conflict).toBe(true);
    expect(resolve(scanned("conveyor", "YesXConveyor", "desktop-conveyor"), "", belt).conflict).toBe(true);
    expect(resolve(scanned("robot", "YesElbot"), "", saved("delta-x-3")).conflict).toBe(true);
    expect(resolve(scanned("robot", "YesDelta"), "", saved("elbot")).conflict).toBe(true);
    expect(resolve(scanned("conveyor", "YesXConveyor"), "", belt).conflict).toBe(false);
  });

  it("never treats a connected device's cached identity as a fresh probe", () => {
    const device = saved("elbot", "connected");
    const item = scanned("robot", "", "elbot");
    item.device = device.config.id;
    device.identity = item.probe!.identity;
    expect(resolve(item, "delta-x-3", device)).toEqual({
      conflict: false, unmatched: false, detected: undefined, choices: [], selected: undefined,
    });
  });
});
