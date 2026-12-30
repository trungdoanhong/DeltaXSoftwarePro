import { describe, expect, it } from "vitest";
import type { ConnectionState, DetectedDevice, DeviceInfo, LinkConfig, PortInfo } from "../../api/types";
import { mockProfiles } from "../../api/mock/devices/profiles";
import { detectedConnection, scanTarget } from "../../components/detectedConnection";
import { buildCards, defaultSimulatorChoice } from "./cards";

function port(name: string): PortInfo {
  return { name, label: "USB Serial", kind: "usb", vid: null, pid: null, serialNumber: null, manufacturer: null, product: null };
}

function device(id: string, link: LinkConfig, connection: ConnectionState = "disconnected"): DeviceInfo {
  return {
    config: {
      id,
      name: id,
      kind: "robot",
      profile: "delta-x-3",
      link,
      autoConnect: false,
      options: { workspace: null, safeZ: null, endEffector: "vacuum" },
    },
    connection,
    lastError: null,
    identity: null,
    queue: { pending: 0, inFlight: null, quarantined: false, quarantineReason: null },
    state: { robot: null, conveyor: null, encoder: null, slider: null },
  };
}

function found(name: string, profile: string | null, extra: Partial<DetectedDevice> = {}): DetectedDevice {
  return {
    port: port(name),
    probe: profile
      ? {
          link: { type: "serial", port: name, baud: 115200 },
          kind: "robot",
          profile,
          identity: { handshake: "YesDelta", model: null, firmware: null, extra: {} },
        }
      : null,
    error: profile ? null : { code: "notRecognized", message: "nothing answered" },
    device: null,
    ...extra,
  };
}

describe("buildCards", () => {
  it("offers a recognised port and keeps quiet about a silent one", () => {
    const cards = buildCards([found("COM3", "delta-x-3"), found("COM4", null)], [], mockProfiles);
    expect(cards.map((c) => [c.type, c.key])).toEqual([
      ["detected", "port:COM3"],
      ["unknown", "port:COM4"],
    ]);
    const unknown = cards[1];
    expect(unknown.type === "unknown" && unknown.error).toBeNull();
  });

  it("keeps a real scan error on the card", () => {
    const busy = found("COM4", null, { error: { code: "portBusy", message: "COM4 is in use" } });
    const [card] = buildCards([busy], [], mockProfiles);
    expect(card.type === "unknown" && card.error?.code).toBe("portBusy");
  });

  it("treats an answer from an unknown model as not recognised", () => {
    const [card] = buildCards([found("COM3", "delta-x-9")], [], mockProfiles);
    expect(card.type).toBe("unknown");
  });

  it("shows a project device on its port instead of a second card", () => {
    const robot = device("robot0", { type: "serial", port: "COM3", baud: 115200 }, "connected");
    const cards = buildCards([found("COM3", "delta-x-3")], [robot], mockProfiles);
    expect(cards).toHaveLength(1);
    expect(cards[0]).toMatchObject({ type: "device", key: "port:COM3", unplugged: false });
  });

  it("binds by the device id the scan reports, whatever the link says", () => {
    const robot = device("robot0", { type: "serial", port: "COM9", baud: 115200 }, "connected");
    const cards = buildCards([found("COM3", "delta-x-3", { device: "robot0" })], [robot], mockProfiles);
    expect(cards.map((c) => c.type)).toEqual(["device"]);
  });

  it("lists project devices that are not on a scanned port, marking unplugged serial ones", () => {
    const usb = device("robot0", { type: "serial", port: "COM7", baud: 115200 });
    const sim = device("robot1", { type: "simulated", model: "delta-x-3" }, "connected");
    const net = device("robot2", { type: "tcp", host: "192.168.1.50", port: 8844 });
    const cards = buildCards([], [usb, sim, net], mockProfiles);
    expect(cards.map((c) => c.key)).toEqual(["device:robot1", "device:robot0", "device:robot2"]);
    const flags = Object.fromEntries(cards.map((c) => [c.key, c.type === "device" && c.unplugged]));
    expect(flags).toEqual({ "device:robot1": false, "device:robot0": true, "device:robot2": false });
  });

  it("finds a device plugged into another socket, even on a port saved for another device", () => {
    // The Delta X 2 was on 1140; it now answers on 1130, where the (unplugged) conveyor was saved.
    const robot = device("robot1", { type: "serial", port: "/dev/cu.usbserial-1140", baud: 115200 });
    robot.config.profile = "delta-x-2";
    const conveyor = device("conveyor0", { type: "serial", port: "/dev/cu.usbserial-1130", baud: 115200 });
    conveyor.config.kind = "conveyor";
    conveyor.config.profile = "x-conveyor";
    // A Delta X 2 does not say its model: the reply only tells a robot.
    const scan = [found("/dev/cu.usbserial-1130", "delta-x-2", { device: "conveyor0" })];
    if (scan[0].probe) scan[0].probe.profile = null;
    const cards = buildCards(scan, [robot, conveyor], mockProfiles);
    expect(cards).toEqual([
      expect.objectContaining({
        type: "device",
        key: "port:/dev/cu.usbserial-1130",
        device: robot,
        movedFrom: "/dev/cu.usbserial-1140",
        displaced: false,
      }),
      expect.objectContaining({ type: "device", device: conveyor, movedFrom: null, displaced: true }),
    ]);
  });

  it("keeps a device on its port when what answers there is that device, or nothing else fits", () => {
    const robot = device("robot0", { type: "serial", port: "COM3", baud: 115200 });
    const away = device("robot1", { type: "serial", port: "COM8", baud: 115200 });
    // Same kind and model on its own port: no move, even with another robot unplugged.
    const same = buildCards([found("COM3", "delta-x-3")], [robot, away], mockProfiles);
    expect(same[0]).toMatchObject({ device: robot, movedFrom: null });
    // A conveyor answers on the robot's port and no project conveyor is missing.
    const scan = [found("COM3", "x-conveyor")];
    if (scan[0].probe) scan[0].probe.kind = "conveyor";
    const other = buildCards(scan, [robot], mockProfiles);
    expect(other).toEqual([expect.objectContaining({ device: robot, movedFrom: null, displaced: true })]);
  });

  it.each(["COM12", "/dev/cu.usbserial-1030", "/dev/ttyUSB0", "/dev/ttyACM0"])(
    "keeps the exact scan endpoint and profile on %s, including after manual identification", (name) => {
      const row = found(name, "delta-x-3");
      const link = { type: "serial", port: name, baud: 57600 } as const;
      row.probe!.link = link;
      const [card] = buildCards([row], [], mockProfiles);
      if (card.type !== "detected") throw new Error("Expected a detected robot");
      expect(scanTarget(card.row, card.profile)).toEqual([link, "delta-x-3"]);

      row.probe!.profile = null;
      row.probe!.kind = "conveyor";
      row.probe!.identity.handshake = "YesXConveyor";
      const [partial] = buildCards([row], [], mockProfiles);
      if (partial.type !== "unknown") throw new Error("Expected a manual choice");
      const result = detectedConnection(partial.row, undefined, mockProfiles, "");
      expect(result.selected).toBeUndefined();
      expect(result.choices.map(p => p.id)).toEqual(["x-conveyor", "desktop-conveyor"]);
      expect(scanTarget(partial.row, result.choices[0])).toEqual([link, "x-conveyor"]);
    },
  );

  it("does not attach a partial Delta reply to Elbot or an unsupported reply to a saved Delta", () => {
    const row = found("/dev/ttyACM0", "delta-x-3");
    row.probe!.profile = null;
    const arm = device("arm", { type: "serial", port: "/dev/ttyACM1", baud: 115200 });
    arm.config.profile = "elbot";
    expect(buildCards([row], [arm], mockProfiles)).toMatchObject([
      { type: "device", movedFrom: null }, { type: "unknown" },
    ]);
    row.probe!.identity.model = "DELTA_X_3";
    row.probe!.identity.firmware = "2.0.0";
    const robot = device("robot", row.probe!.link);
    expect(buildCards([row], [robot], mockProfiles)[0]).toMatchObject({ unmatched: row.probe });
  });

  it("does not assign a missing device or a new port by list order", () => {
    const a = device("a", { type: "serial", port: "COM1", baud: 9600 });
    const b = device("b", { type: "serial", port: "COM2", baud: 9600 });
    const rows = [found("COM3", "delta-x-3"), found("COM4", "delta-x-3")];
    expect(buildCards(rows, [a], mockProfiles).map(c => c.type)).toEqual(["device", "detected", "detected"]);
    expect(buildCards([rows[0]], [a, b], mockProfiles).map(c => c.type)).toEqual(["device", "device", "detected"]);
    expect(buildCards([rows[0]], [a], mockProfiles)[0]).toMatchObject({ movedFrom: "COM1", movedBaud: 115200 });
  });

  it("offers the saved device for a recognised new port when it is not plugged in elsewhere", () => {
    const robot = device("robot0", { type: "serial", port: "COM7", baud: 115200 });
    const cards = buildCards([found("COM3", "delta-x-3")], [robot], mockProfiles);
    expect(cards).toEqual([expect.objectContaining({ type: "device", device: robot, movedFrom: "COM7" })]);
  });

  it("orders cards: connected, other devices, recognised ports, unknown ports", () => {
    const live = device("robot0", { type: "simulated", model: "delta-x-3" }, "connected");
    const idle = device("robot1", { type: "serial", port: "COM5", baud: 115200 });
    const cards = buildCards(
      [found("COM4", null), found("COM3", "delta-x-3"), found("COM5", "delta-x-3")],
      [idle, live],
      mockProfiles,
    );
    expect(cards.map((c) => c.key)).toEqual(["device:robot0", "port:COM5", "port:COM3", "port:COM4"]);
  });
});

describe("default choices", () => {
  it("starts the simulator with Delta X 3 when the core offers it", () => {
    expect(defaultSimulatorChoice(mockProfiles)).toBe("delta-x-3");
    const others = mockProfiles.filter((p) => p.id !== "delta-x-3");
    expect(defaultSimulatorChoice(others)).toBe(others.find((p) => p.simulated)?.id);
    expect(defaultSimulatorChoice(mockProfiles.filter((p) => !p.simulated))).toBe("");
  });
});
