import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { ApiError, CoreEvent, DeviceInfo, LinkConfig, VarValue } from "../types";
import { devicesMock as api, executeLine, mockDevTools } from "./devices";
import { accessMock } from "./access";
import { elbotDiagnostics } from "../elbotDiagnostics";
import { homeBlock, homePose } from "../elbotHome";
import { db, defaultSettings, subscribe } from "./state";

const X3_PORT: LinkConfig = { type: "serial", port: "/dev/cu.usbserial-1420", baud: 115200 };
const SILENT_PORT: LinkConfig = { type: "serial", port: "/dev/cu.usbserial-A50285BI", baud: 115200 };

let events: CoreEvent[] = [];
let unsubscribe = () => {};

/** Let the fake clock run while a mock call is pending. */
async function settle<T>(promise: Promise<T>, ms = 5000): Promise<T> {
  const guarded = promise.then(
    (value) => ({ ok: true as const, value }),
    (error: unknown) => ({ ok: false as const, error }),
  );
  await vi.advanceTimersByTimeAsync(ms);
  const result = await guarded;
  if (result.ok) return result.value;
  throw result.error;
}

async function rejection(promise: Promise<unknown>, ms = 5000): Promise<ApiError> {
  try {
    await settle(promise, ms);
  } catch (e) {
    return e as ApiError;
  }
  throw new Error("expected the call to be rejected");
}

async function connectedRobot(): Promise<DeviceInfo> {
  return settle(api.quickConnect(X3_PORT));
}

async function homedRobot(): Promise<DeviceInfo> {
  const robot = await connectedRobot();
  await settle(api.deviceAction(robot.config.id, { type: "home" }));
  return db.devices.get(robot.config.id)!;
}

/** Homed, then down where it can move sideways: at Home the arms stand at their limit. */
async function loweredRobot(): Promise<DeviceInfo> {
  const robot = await homedRobot();
  await settle(api.sendCommandWait(robot.config.id, "G01 Z-400"));
  return db.devices.get(robot.config.id)!;
}

beforeEach(() => {
  vi.useFakeTimers();
  db.settings = defaultSettings();
  db.cell = { mode: "ready", fault: null, quarantined: [], running: [] };
  events = [];
  unsubscribe = subscribe((batch) => events.push(...batch));
});

afterEach(async () => {
  for (const id of [...db.devices.keys()]) await api.removeDevice(id);
  await api.logClear();
  await vi.advanceTimersByTimeAsync(100);
  unsubscribe();
  vi.useRealTimers();
});

it("models a welder fault without energising the arc", async () => {
  const info = await settle(api.startDemo("welder-sim"));
  const id = info.config.id;
  expect(info.state.signals?.values).toEqual({ Ready: 1, Fault: 0, ArcOn: 0, TestFault: 0 });
  await settle(api.deviceAction(id, { type: "writeSignal", name: "TestFault", value: 1 }));
  expect(db.devices.get(id)?.state.signals?.values).toEqual({ Ready: 0, Fault: 1, ArcOn: 0, TestFault: 1 });
});

describe("discovery", () => {
  it("offers the profiles the UI builds its panels from", async () => {
    const ids = (await api.listProfiles()).map((p) => p.id);
    expect(ids).toEqual(["delta-x-3", "delta-x-2", "delta-x-s-d400", "delta-x-s-d600", "delta-x-s-d800", "x-conveyor", "desktop-conveyor", "x-encoder", "slider-x", "generic", "modbus-io", "elbot", "welder-sim"]);
  });

  it("lists two ports, one recognised as a Delta X 3", async () => {
    expect(await api.listPorts()).toHaveLength(2);
    const [first, second] = await settle(api.scanDevices());
    expect(first.probe).toMatchObject({ kind: "robot", profile: "delta-x-3" });
    expect(first.probe?.identity.firmware).toBe("1.08");
    expect(first.device).toBeNull();
    expect(second.probe).toBeNull();
    expect(second.error?.code).toBe("notRecognized");
  });

  it("probes a link without adding anything", async () => {
    expect(await settle(api.probe(X3_PORT))).toMatchObject({ profile: "delta-x-3" });
    expect((await rejection(api.probe(SILENT_PORT))).code).toBe("notRecognized");
    expect(db.devices.size).toBe(0);
  });

  it("announces ports that come and go", async () => {
    mockDevTools.plug("x-conveyor");
    await vi.advanceTimersByTimeAsync(50);
    const ports = events.filter((e) => e.kind === "ports").at(-1);
    expect(ports?.kind === "ports" && ports.ports).toHaveLength(3);
    const scan = await settle(api.scanDevices());
    expect(scan[2].probe?.profile).toBe("x-conveyor");
    mockDevTools.unplug();
    expect(await api.listPorts()).toHaveLength(2);
  });
});

describe("connecting", () => {
  it("quick-connects the recognised port in one call", async () => {
    const robot = await connectedRobot();
    expect(robot.config).toMatchObject({ id: "robot0", name: "Delta X 3", kind: "robot", profile: "delta-x-3" });
    expect(robot.connection).toBe("connected");
    expect(robot.identity?.model).toBe("DELTA_X_3");
    expect(robot.state.robot).toMatchObject({ homed: "unknown", stopped: false, position: null, positionTrusted: false });
    // Connecting only asks questions; the cautious motion setup is part of Home.
    expect(robot.state.robot?.motion).toEqual({});
    await settle(api.deviceAction(robot.config.id, { type: "home" }));
    expect(db.devices.get(robot.config.id)!.state.robot?.motion).toMatchObject({ feed: 100, accel: 1000 });
    const states = events.flatMap((e) => (e.kind === "device" ? [e.device.connection] : []));
    expect(states).toContain("connecting");
    expect(states).toContain("identifying");
    // The scan now points at the project device.
    expect((await settle(api.scanDevices()))[0].device).toBe("robot0");
    // Connecting the same link again reuses the device.
    expect((await settle(api.quickConnect(X3_PORT))).config.id).toBe("robot0");
    expect(db.devices.size).toBe(1);
  });

  it("leaves nothing behind when nothing answers", async () => {
    expect((await rejection(api.quickConnect(SILENT_PORT))).code).toBe("notRecognized");
    expect(db.devices.size).toBe(0);
  });

  it("takes a hand-picked model for a port without a handshake", async () => {
    const slider = await settle(api.quickConnect(SILENT_PORT, "slider-x"));
    expect(slider.config).toMatchObject({ id: "slider0", kind: "slider" });
    expect(slider.state.slider).toMatchObject({ homed: "unknown" });
  });

  it("refuses the wrong model on a port that identifies itself", async () => {
    const error = await rejection(api.quickConnect(X3_PORT, "x-conveyor"));
    expect(error.code).toBe("notRecognized");
    expect(db.devices.size).toBe(0);
  });

  it("reports a busy port and an unreachable host in plain codes", async () => {
    const busy = mockDevTools.plug("busy");
    if (typeof busy === "string") throw new Error(busy);
    const scan = await settle(api.scanDevices());
    expect(scan[2].error?.code).toBe("portBusy");
    expect((await rejection(api.quickConnect({ type: "serial", port: busy.name, baud: 115200 }, "delta-x-3"))).code).toBe(
      "portBusy",
    );
    mockDevTools.unplug(busy.name);
    expect((await rejection(api.quickConnect({ type: "tcp", host: "offline.local", port: 8844 }))).code).toBe("timeout");
    const tcp = await settle(api.quickConnect({ type: "tcp", host: "192.168.1.100", port: 8844 }));
    expect(tcp.config.profile).toBe("delta-x-3");
  });

  it("starts a simulated device and reuses it", async () => {
    const demo = await settle(api.startDemo());
    expect(demo.config.link).toEqual({ type: "simulated", model: "delta-x-3" });
    expect(demo.connection).toBe("connected");
    expect((await settle(api.startDemo())).config.id).toBe(demo.config.id);
    const conveyor = await settle(api.startDemo("x-conveyor"));
    expect(conveyor.state.conveyor?.mode).toBe("velocity");
    expect((await rejection(api.startDemo("generic"))).code).toBe("notFound");
  });

  it("adds, renames, disconnects and removes a device", async () => {
    const added = await api.addDevice({ name: null, kind: "robot", profile: "delta-x-2", link: X3_PORT });
    expect(added.config.name).toBe("Delta X 2");
    // Like the real core: a new device never connects by itself.
    expect(added.config.autoConnect).toBe(false);
    await vi.advanceTimersByTimeAsync(2000);
    expect(db.devices.get(added.config.id)?.connection).toBe("disconnected");
    const renamed = await api.updateDevice({ ...added.config, name: "Lab robot" });
    expect(renamed.config.name).toBe("Lab robot");
    await api.removeDevice(added.config.id);
    await vi.advanceTimersByTimeAsync(50);
    expect(events.some((e) => e.kind === "deviceRemoved" && e.id === added.config.id)).toBe(true);

    const robot = await connectedRobot();
    const off = await api.disconnectDevice(robot.config.id);
    expect(off.connection).toBe("disconnected");
    expect((await rejection(api.deviceAction(robot.config.id, { type: "home" }))).code).toBe("notConnected");
    expect((await settle(api.connectDevice(robot.config.id))).connection).toBe("connected");
  });
});

describe("manual control", () => {
  it("blocks motion until the robot is homed", async () => {
    const robot = await connectedRobot();
    const id = robot.config.id;
    const error = await rejection(api.deviceAction(id, { type: "jog", axis: "x", distance: 5, feed: null }));
    expect(error.code).toBe("notHomed");
    expect((await rejection(api.sendCommandWait(id, "G01 X10"))).code).toBe("notHomed");
    // With the safety setting off the robot itself refuses.
    db.settings.safety.requireHome = false;
    expect((await rejection(api.sendCommandWait(id, "G01 X10"))).code).toBe("deviceRejected");
  });

  it("homes the fitted D600 with four reported axes like the core simulator", async () => {
    const robot = await settle(api.quickConnect({ type: "simulated", model: "delta-x-s-d600?axes=4" }, "delta-x-s-d600"));
    const result = await settle(api.deviceAction(robot.config.id, { type: "home" }));
    expect(result.device.state.robot?.position).toEqual({ x: 0, y: 0, z: -608, w: 0, u: null, v: null });
  });

  it("homes and jogs", async () => {
    const robot = await homedRobot();
    const id = robot.config.id;
    expect(robot.state.robot).toMatchObject({ homed: "homed", positionTrusted: true });
    expect(robot.state.robot?.position).toMatchObject({ x: 0, y: 0, z: -303.66 });
    await settle(api.sendCommandWait(id, "G01 Z-400"));

    const outcome = await settle(api.deviceAction(id, { type: "jog", axis: "x", distance: 10, feed: 50 }));
    // The working speed (100 after Home) goes back after a jog at its own speed.
    expect(outcome.commands.map((c) => [c.text, c.state])).toEqual([
      ["G01 X10 F50", "done"],
      ["M210 F100", "done"],
    ]);
    expect(outcome.device.state.robot?.motion.feed).toBe(100);
    expect(outcome.device.state.robot?.position?.x).toBe(10);

    const tooFar = await rejection(api.deviceAction(id, { type: "jog", axis: "x", distance: 500, feed: null }));
    expect(tooFar.code).toBe("outOfWorkspace");
    expect(db.devices.get(id)?.state.robot?.position?.x).toBe(10);
  });

  it("shows the robot moving while a move is in flight and keeps one command in flight", async () => {
    const { config } = await homedRobot();
    const first = api.sendCommandWait(config.id, "G01 Z-391");
    const second = api.sendCommandWait(config.id, "G01 Z-310");
    await vi.advanceTimersByTimeAsync(100);
    const busy = db.devices.get(config.id)!;
    expect(busy.state.robot?.moving).toBe(true);
    expect(busy.queue.pending).toBe(1);
    expect(busy.queue.inFlight).not.toBeNull();
    await settle(Promise.all([first, second]), 8000);
    const idle = db.devices.get(config.id)!;
    expect(idle.queue).toMatchObject({ pending: 0, inFlight: null });
    expect(idle.state.robot).toMatchObject({ moving: false });
    expect(idle.state.robot?.position?.z).toBe(-310);
  });

  it("stops a move half way and distrusts the position", async () => {
    const { config } = await loweredRobot();
    const move = rejection(api.sendCommandWait(config.id, "G01 X100"), 0);
    await vi.advanceTimersByTimeAsync(500);
    await api.stopDevice(config.id);
    expect((await move).code).toBe("cancelled");
    const robot = db.devices.get(config.id)!.state.robot!;
    expect(robot.moving).toBe(false);
    expect(robot.positionTrusted).toBe(false);
    expect(robot.position!.x).toBeGreaterThan(0);
    expect(robot.position!.x).toBeLessThan(100);
    const log = (await api.logQuery({ device: config.id })).lines.map((l) => `${l.dir} ${l.text}`);
    expect(log).toContain("tx Emergency:Stop");
    expect(log).toContain("rx Delta:Stop");
    await settle(api.deviceAction(config.id, { type: "queryPosition" }));
    expect(db.devices.get(config.id)!.state.robot!.positionTrusted).toBe(true);
  });

  it("refuses manual control while a program runs, but still stops", async () => {
    const { config } = await loweredRobot();
    mockDevTools.auto(true);
    expect((await rejection(api.deviceAction(config.id, { type: "home" }))).code).toBe("cellAuto");
    expect((await rejection(api.jogStart({ device: config.id, axis: "x", direction: 1, feed: null }))).code).toBe(
      "cellAuto",
    );
    // Reading is harmless and stays allowed; scripts keep their own origin; Stop always works.
    await settle(api.deviceAction(config.id, { type: "queryPosition" }));
    const record = await settle(executeLine(config.id, "G01 X5", { type: "script", program: "demo" }));
    expect(record.origin).toEqual({ type: "script", program: "demo" });
    await api.stopDevice(config.id);
    mockDevTools.auto(false);
    await settle(api.deviceAction(config.id, { type: "home" }));
    await settle(api.deviceAction(config.id, { type: "jog", axis: "z", distance: -1, feed: null }));
  });

  it("takes nothing but questions and Home after a stop", async () => {
    const { config } = await loweredRobot();
    await api.stopDevice(config.id);
    expect(db.devices.get(config.id)!.state.robot).toMatchObject({ stopped: true });
    // Nothing that the robot would queue is sent: it fails at once, without a fault.
    expect((await rejection(api.sendCommandWait(config.id, "G01 X5"))).code).toBe("stopped");
    expect((await rejection(api.deviceAction(config.id, { type: "jog", axis: "x", distance: 1, feed: null }))).code).toBe(
      "stopped",
    );
    expect((await rejection(api.jogStart({ device: config.id, axis: "x", direction: 1, feed: null }))).code).toBe(
      "stopped",
    );
    expect((await rejection(executeLine(config.id, "M03", { type: "script", program: "demo" }))).code).toBe("stopped");
    expect(db.cell.mode).toBe("ready");
    // Questions still work, and Home resumes the robot before it moves.
    await settle(api.deviceAction(config.id, { type: "queryPosition" }));
    const home = await settle(api.deviceAction(config.id, { type: "home" }));
    expect(home.commands.map((c) => c.text).slice(0, 2)).toEqual(["Emergency:Resume", "G28"]);
    expect(home.device.state.robot).toMatchObject({ stopped: false, homed: "homed" });
    await settle(api.deviceAction(config.id, { type: "jog", axis: "z", distance: -1, feed: null }));
  });

  it("holds a jog only while the heartbeat keeps coming", async () => {
    const { config } = await loweredRobot();
    const lease = await api.jogStart({ device: config.id, axis: "x", direction: 1, feed: 100 });
    expect(lease).toMatchObject({ device: config.id, heartbeatMs: 450, maxMs: 30000 });
    for (let i = 0; i < 6; i += 1) {
      await vi.advanceTimersByTimeAsync(150);
      await api.jogPulse(lease.id);
    }
    const moving = db.devices.get(config.id)!.state.robot!.position!.x;
    expect(moving).toBeGreaterThan(5);
    // No more pulses: the robot stops by itself.
    await vi.advanceTimersByTimeAsync(1000);
    const stopped = db.devices.get(config.id)!.state.robot!.position!.x;
    await vi.advanceTimersByTimeAsync(1000);
    expect(db.devices.get(config.id)!.state.robot!.position!.x).toBe(stopped);
    // 450 ms without a pulse at 100 mm/s: at most 45 mm more.
    expect(stopped - moving).toBeLessThanOrEqual(45);
    expect((await rejection(api.jogPulse(lease.id), 0)).code).toBe("cancelled");
    await api.jogStop(lease.id); // idempotent
  });

  it("ends a held jog at the edge of the workspace and on release", async () => {
    const { config } = await homedRobot();
    const up = await api.jogStart({ device: config.id, axis: "z", direction: 1, feed: 100 });
    expect((await rejection(api.jogPulse(up.id), 0)).code).toBe("outOfWorkspace");

    const down = await api.jogStart({ device: config.id, axis: "z", direction: -1, feed: 100 });
    await vi.advanceTimersByTimeAsync(300);
    await api.jogStop(down.id);
    const z = db.devices.get(config.id)!.state.robot!.position!.z;
    expect(z).toBeLessThan(-300);
    await vi.advanceTimersByTimeAsync(500);
    expect(db.devices.get(config.id)!.state.robot!.position!.z).toBe(z);
  });

  it("follows a target while targets keep coming, and stops on release", async () => {
    const { config } = await loweredRobot();
    const at = () => db.devices.get(config.id)!.state.robot!.position!;
    const z = at().z;
    const lease = await api.followStart({ device: config.id, feed: 100 });
    expect(lease).toMatchObject({ device: config.id, heartbeatMs: 450 });
    for (let i = 0; i < 10; i += 1) {
      await api.followTarget(lease.id, { x: 30, y: -20, z });
      await vi.advanceTimersByTimeAsync(100);
    }
    expect(at()).toMatchObject({ x: 30, y: -20, z });
    await api.followTarget(lease.id, { x: 0, y: 0, z });
    await vi.advanceTimersByTimeAsync(100);
    await api.followStop(lease.id);
    const stopped = at().x;
    await vi.advanceTimersByTimeAsync(500);
    expect(at().x).toBe(stopped);
    expect(stopped).toBeGreaterThan(0);
    expect((await rejection(api.followTarget(lease.id, { x: 0, y: 0, z }), 0)).code).toBe("notFound");
    // Without targets it ends by itself.
    const quiet = await api.followStart({ device: config.id, feed: 100 });
    await vi.advanceTimersByTimeAsync(600);
    expect((await rejection(api.followTarget(quiet.id, { x: 0, y: 0, z }), 0)).code).toBe("cancelled");
  });

  it("controls a conveyor, an encoder and a slider through typed actions", async () => {
    const conveyor = await settle(api.startDemo("x-conveyor"));
    const run = await settle(api.deviceAction(conveyor.config.id, { type: "conveyorRun", speed: 80 }));
    expect(run.device.state.conveyor).toMatchObject({ mode: "velocity", speed: 80, running: true });
    await api.stopDevice(conveyor.config.id);
    expect(db.devices.get(conveyor.config.id)!.state.conveyor).toMatchObject({ speed: 0, running: false });
    const moved = await settle(
      api.deviceAction(conveyor.config.id, { type: "conveyorMoveTo", position: 100, speed: 100 }),
    );
    expect(moved.commands.map((c) => c.text)).toEqual(["M310 1", "M313 100", "M312 100"]);
    expect(moved.device.state.conveyor).toMatchObject({ mode: "position", position: 100, running: false });

    const encoder = await settle(api.startDemo("x-encoder"));
    await settle(api.deviceAction(encoder.config.id, { type: "encoderAutoReport", intervalMs: 100 }), 1000);
    const reported = db.devices.get(encoder.config.id)!.state.encoder!;
    expect(reported.autoReportMs).toBe(100);
    expect(reported.position).toBeGreaterThan(0);
    await settle(api.deviceAction(encoder.config.id, { type: "encoderAutoReport", intervalMs: 0 }), 200);
    await settle(api.deviceAction(encoder.config.id, { type: "encoderReset" }), 200);
    expect(db.devices.get(encoder.config.id)!.state.encoder!.position).toBe(0);

    const slider = await settle(api.startDemo("slider-x"));
    const blocked = await rejection(
      api.deviceAction(slider.config.id, { type: "sliderMoveTo", position: 50, speed: null, accel: null }),
    );
    expect(blocked.code).toBe("notHomed");
    await settle(api.deviceAction(slider.config.id, { type: "sliderHome" }));
    const slid = await settle(
      api.deviceAction(slider.config.id, { type: "sliderMoveTo", position: 50, speed: 50, accel: 400 }),
    );
    expect(slid.device.state.slider).toMatchObject({ homed: "homed", position: 50, speed: 50, accel: 400 });
    expect((await rejection(api.deviceAction(slider.config.id, { type: "home" }))).code).toBe("unsupported");
  });

  it("keeps pin labels separate and resolves jog steps against a taught work frame", async () => {
    const { config } = await settle(api.startDemo("elbot"));
    const { id } = config;
    await settle(api.deviceAction(id, { type: "home" }), 20000);
    await settle(api.updateDevice({ ...config, options: {
      ...config.options, ioNames: { D0: "Vacuum", "D0 T1": "Grip" },
      frames: [{ name: "Plate", origin: [10, 0, 0], xPoint: [10, 100, 0], planePoint: [-90, 0, 0] }],
    } }));
    const info = () => db.devices.get(id)!;
    expect(info().config.options.ioNames).toEqual({ D0: "Vacuum", "D0 T1": "Grip" });
    expect(info().state.robot?.drives?.statusWords).toEqual(Array(6).fill(0x1637));
    await settle(api.deviceAction(id, {
      type: "moveTo", target: { x: 0, y: 700, z: 400, w: 180, u: 0, v: 0 }, relative: false, motion: null,
    }), 30000);
    const jog = (frame: string, axis: "x" | "w") =>
      api.deviceAction(id, { type: "frameJog", frame, axis, distance: 5, feed: 30 });
    await settle(jog("Plate", "x"));
    expect(info().state.robot?.position).toMatchObject({ x: 0, y: 705, z: 400 });
    await settle(jog("Plate", "w"));
    expect(info().state.robot?.position).toMatchObject({ x: 0, y: 705, z: 400, u: 5 });
    expect(await rejection(jog("Unknown", "x"))).toMatchObject({ code: "invalidArgument" });
    expect(info().state.robot?.position?.y).toBe(705);
  });

  it("allows an unknown reference but blocks unsafe Home reviews", async () => {
    const arm = await settle(api.startDemo("elbot"));
    const robot = arm.state.robot!;
    expect(robot.homed).toBe("unknown");
    expect(homeBlock(arm, robot)).toBeNull();
    expect(homeBlock({ ...arm, connection: "disconnected" }, robot)).toBe("unavailable");
    expect(homeBlock(arm, { ...robot, drives: null })).toBe("unavailable");
    for (const drives of [
      { ...robot.drives!, estopPressed: true }, { ...robot.drives!, motionStop: true },
      { ...robot.drives!, fault: "axis 3" }, { ...robot.drives!, statusWords: [0x27, 0x08] },
    ]) expect(homeBlock(arm, { ...robot, drives })).toBe("stopped");
    expect(homeBlock(arm, { ...robot, moving: true })).toBe("busy");
    expect(homeBlock(arm, { ...robot, tracking: { velocity: [1, 0, 0] } })).toBe("busy");
    expect(homeBlock(arm, { ...robot, homed: "homing" })).toBe("busy");
    expect(homeBlock({ ...arm, queue: { ...arm.queue, pending: 1 } }, robot)).toBe("busy");
    expect(homeBlock({ ...arm, queue: { ...arm.queue, quarantined: true } }, robot)).toBe("busy");
    const pose = homePose(arm, robot);
    expect(homePose(arm, { ...robot, joints: [5, 0, 0, 0, 0, 0] })).not.toBe(pose);
    expect(homePose(arm, { ...robot, positionTrusted: true })).not.toBe(pose);
  });

  it("rejects a different profile and discards Home consent on role or connection changes", async () => {
    const delta = await settle(api.startDemo());
    await expect(api.reviewElbotHome(delta.config.id)).rejects.toMatchObject({ code: "unsupported" });
    const id = (await settle(api.startDemo("elbot"))).config.id;
    const token = await api.reviewElbotHome(id);
    await accessMock.accessLock();
    try {
      await expect(api.reviewElbotHome(id)).rejects.toMatchObject({ code: "permissionDenied" });
    } finally {
      await settle(accessMock.accessUnlock(""));
    }
    await expect(api.saveElbotHome(id, token)).rejects.toMatchObject({ code: "confirmRequired" });
    const previous = await api.reviewElbotHome(id);
    await settle(api.disconnectDevice(id));
    await settle(api.connectDevice(id));
    await expect(api.saveElbotHome(id, previous)).rejects.toMatchObject({ code: "confirmRequired" });
  });

  it("recognizes the Elbot ready pose again after two opposite Cartesian jogs", async () => {
    const { config } = await settle(api.startDemo("elbot"));
    const id = config.id;
    await settle(api.deviceAction(id, { type: "home" }));
    await settle(api.sendCommandWait(id, "G07 X0 Y0 Z0 W0 U-90 R0 F30"), 10000);
    const jog = (distance: number) => settle(api.deviceAction(id, { type: "jog", axis: "x", distance, feed: 20 }));
    await jog(5);
    expect(db.devices.get(id)?.state.robot?.joints).toBeNull();
    await jog(-5);
    expect(db.devices.get(id)?.state.robot?.joints).toEqual([0, 0, 0, 0, -90, 0]);
    await settle(api.updateDevice({ ...config, options: { ...config.options, toolLength: 60 } }));
    expect(db.devices.get(id)?.state.robot?.position?.z).toBeCloseTo(700);
  });

  it("consumes one Elbot Home review and distrusts coordinates after M209", async () => {
    const id = (await settle(api.startDemo("elbot"))).config.id;
    const review = () => api.reviewElbotHome(id);
    const save = (nonce: string) => api.saveElbotHome(id, nonce);
    await settle(api.sendCommandWait(id, "Angle"));
    expect(db.devices.get(id)?.state.robot).toMatchObject({
      homed: "unknown", positionTrusted: false, joints: [0, 0, 0, 0, 0, 0],
    });
    const stale = await review();
    await settle(api.deviceAction(id, { type: "home" }));
    await expect(save(stale)).rejects.toMatchObject({ code: "confirmRequired" });
    const expired = await review();
    await vi.advanceTimersByTimeAsync(30_000);
    await expect(save(expired)).rejects.toMatchObject({ code: "confirmRequired" });
    const token = await review();
    await expect(save("wrong")).rejects.toMatchObject({ code: "confirmRequired" });
    await expect(save(token)).rejects.toMatchObject({ code: "confirmRequired" });
    const valid = await review();
    expect(await settle(save(valid))).toMatchObject({ text: "M209", state: "done", replies: ["OK"] });
    await expect(save(valid)).rejects.toMatchObject({ code: "confirmRequired" });
    expect(db.devices.get(id)?.state.robot).toMatchObject({ homed: "unknown", positionTrusted: false, joints: null });
    await settle(api.stopDevice(id));
    await expect(review()).rejects.toMatchObject({ code: "stopped" });
  });

  it("turns an arm about the robot's axes through the tool's tip, clicked or held", async () => {
    const arm = await settle(api.startDemo("elbot"));
    const id = arm.config.id;
    await settle(api.deviceAction(id, { type: "home" }), 20000);
    await settle(
      api.updateDevice({ ...arm.config, options: { ...arm.config.options, toolLength: 120, toolOffset: [30, 0] } }),
    );
    // Tilted and turned: the angles no longer line up with the robot's axes.
    await settle(
      api.deviceAction(id, {
        type: "moveTo",
        target: { x: 0, y: 700, z: 400, w: 160, u: 20, v: 30 },
        relative: false,
        motion: null,
      }),
      30000,
    );
    const pose = () => {
      const p = db.devices.get(id)!.state.robot!.position!;
      return { tip: [p.x, p.y, p.z], w: p.w!, u: p.u!, v: p.v! };
    };
    const start = pose();
    await settle(api.deviceAction(id, { type: "jog", axis: "w", distance: 10, feed: null }), 20000);
    const clicked = pose();
    clicked.tip.forEach((c, i) => expect(c).toBeCloseTo(start.tip[i], 1));
    // About the robot's X: not the same as adding 10 to W, which turns about the tool's X.
    expect(Math.abs(clicked.w - (start.w + 10)) + Math.abs(clicked.u - start.u)).toBeGreaterThan(1);
    // Held, it turns about the same axis and keeps the tip too.
    const lease = await api.jogStart({ device: id, axis: "w", direction: 1, feed: 20, joint: null, toolFrame: false });
    await vi.advanceTimersByTimeAsync(300);
    await api.jogStop(lease.id);
    await vi.advanceTimersByTimeAsync(100);
    pose().tip.forEach((c, i) => expect(c).toBeCloseTo(start.tip[i], 1));
  }, 60000);
});

describe("faults", () => {
  it("quarantines a device that does not answer and faults the cell", async () => {
    const robot = await homedRobot();
    const conveyor = await settle(api.startDemo("x-conveyor"));
    const id = conveyor.config.id;
    // A position move in velocity mode is ignored by the firmware: no reply ever comes.
    const error = await rejection(api.sendCommandWait(id, "M312 100"), 6000);
    expect(error.code).toBe("timeout");
    expect(db.cell).toMatchObject({ mode: "faulted", quarantined: [id] });
    expect(db.cell.fault).toMatchObject({ code: "timeout", device: id });
    expect(db.devices.get(id)!.queue.quarantined).toBe(true);

    expect((await rejection(api.sendCommandWait(id, "M317"))).code).toBe("quarantined");
    expect((await rejection(api.deviceAction(robot.config.id, { type: "home" }))).code).toBe("cellFaulted");
    expect((await rejection(api.cellResetFault(false))).code).toBe("confirmRequired");
    expect((await rejection(api.cellResetFault(true))).code).toBe("quarantined");

    const recovered = await settle(api.cellRecoverDevice(id));
    expect(recovered.connection).toBe("connected");
    expect(recovered.queue.quarantined).toBe(false);
    expect(db.cell).toMatchObject({ mode: "faulted", quarantined: [] });
    expect((await api.cellResetFault(true)).mode).toBe("ready");
    expect(events.some((e) => e.kind === "cell" && e.cell.mode === "recovering")).toBe(true);
    await settle(api.deviceAction(robot.config.id, { type: "queryPosition" }));
  });

  it("has a dev helper that produces a fault and a lost link", async () => {
    const robot = await homedRobot();
    mockDevTools.fault();
    expect(db.cell.mode).toBe("faulted");
    expect(db.cell.quarantined).toEqual([robot.config.id]);
    expect(db.devices.get(robot.config.id)!.state.robot!.positionTrusted).toBe(false);
    await settle(api.cellRecoverDevice(robot.config.id));
    await api.cellResetFault(true);

    mockDevTools.lose();
    const lost = db.devices.get(robot.config.id)!;
    expect(lost.connection).toBe("lost");
    expect(lost.lastError?.code).toBe("disconnected");
    expect(lost.queue.quarantined).toBe(true);
    expect(db.cell.mode).toBe("ready");
    const back = await settle(api.connectDevice(robot.config.id));
    expect(back.queue.quarantined).toBe(false);
  });
});

describe("log", () => {
  it("records TX and RX with their origin and can be filtered and cleared", async () => {
    const robot = await connectedRobot();
    const id = robot.config.id;
    const id2 = (await settle(api.startDemo("x-conveyor"))).config.id;
    const all = (await api.logQuery({})).lines;
    expect(all.map((l) => l.seq)).toEqual([...all.map((l) => l.seq)].sort((a, b) => a - b));
    const mine = (await api.logQuery({ device: id })).lines;
    expect(mine.every((l) => l.device === id)).toBe(true);
    expect(mine.find((l) => l.text === "IsDelta")).toMatchObject({ dir: "tx", origin: { type: "system" } });
    expect(mine.find((l) => l.text === "YesDelta")).toMatchObject({ dir: "rx" });

    const commandId = await api.sendCommand(id, "IMEI");
    await vi.advanceTimersByTimeAsync(200);
    expect(await api.commandStatus(commandId)).toMatchObject({ state: "done", replies: ["IMEI:0002-0000-0001"] });
    expect((await api.logQuery({ device: id, contains: "imei" })).lines).toHaveLength(2);

    const unknown = await rejection(api.sendCommandWait(id, "M999"));
    expect(unknown.code).toBe("deviceRejected");

    const page = await api.logQuery({ limit: 3 });
    expect(page.lines).toHaveLength(3);
    expect(page.hasMore).toBe(true);
    expect(page.lines.at(-1)?.seq).toBe((await api.logQuery({})).lines.at(-1)?.seq);
    const forward = await api.logQuery({ afterSeq: all[0].seq, limit: 2 });
    expect(forward.lines.map((l) => l.seq)).toEqual([all[1].seq, all[2].seq]);

    await api.logClear(id);
    expect((await api.logQuery({ device: id })).lines).toHaveLength(0);
    expect((await api.logQuery({ device: id2 })).lines.length).toBeGreaterThan(0);
    await api.logClear();
    expect((await api.logQuery({})).lines).toHaveLength(0);
  });

  it("gives every line its own growing number, also after the log was cleared", async () => {
    const robot = await connectedRobot();
    const before = (await api.logQuery({})).lines;
    expect(new Set(before.map((l) => l.seq)).size).toBe(before.length);
    const newest = before.at(-1)!.seq;

    await api.logClear();
    await api.sendCommand(robot.config.id, "IMEI");
    await vi.advanceTimersByTimeAsync(200);
    const after = (await api.logQuery({})).lines;
    expect(after.length).toBeGreaterThanOrEqual(2);
    let last = newest;
    for (const line of after) {
      expect(line.seq).toBeGreaterThan(last);
      last = line.seq;
    }
    // The lines that went out as events carry the same numbers as the stored ones.
    const sent = events.flatMap((e) => (e.kind === "log" ? [e.line.seq] : []));
    expect(new Set(sent).size).toBe(sent.length);
    expect(after.every((l) => sent.includes(l.seq))).toBe(true);
  });

  it("rejects lines the wire cannot carry", async () => {
    const robot = await connectedRobot();
    expect((await rejection(api.sendCommand(robot.config.id, "   "))).code).toBe("invalidArgument");
    expect((await rejection(api.sendCommand(robot.config.id, `G01 ${"X1 ".repeat(40)}`))).code).toBe("invalidArgument");
    expect((await rejection(api.sendCommand("nobody", "G28"))).code).toBe("notFound");
  });
});

it("reads Elbot diagnostics on a stopped, faulted cell without admitting writes or crossing quarantine", async () => {
  const { config: { id } } = await settle(api.startDemo("elbot"));
  await settle(api.sendCommandWait(id, "M216 F6"));
  await settle(api.stopDevice(id));
  db.cell = { ...db.cell, mode: "faulted" };
  for (const line of elbotDiagnostics) {
    const record = await settle(api.sendCommandWait(id, line));
    expect(record.replies.length, line).toBeGreaterThan(0);
    if (line === "M216") expect(record.replies[0]).toMatch(/^HomeMotion:F6 /);
    expect(record.error, line).toBeNull();
  }
  for (const line of ["M216 F8", "M216 G28", "M208", "M209", "M500", "M03 D0", "G28"]) {
    expect((await rejection(api.sendCommand(id, line))).code, line).toBe("cellFaulted");
  }
  expect(db.devices.get(id)?.state.robot?.stopped).toBe(true);
  expect(db.cell.mode).toBe("faulted");
  mockDevTools.fault(id);
  expect((await rejection(api.sendCommand(id, "M463"))).code).toBe("quarantined");
});

it("expands Elbot tray loops on an isolated copy with one suction pulse per placement", async () => {
  const { programsMock } = await import("./programs");
  const { default: exercises } = await import("../../../fixtures/templates/elbot.json");
  const { config } = await settle(api.startDemo("elbot"));
  await settle(api.deviceAction(config.id, { type: "home" }));
  const original = new Map(db.vars);
  try {
    for (const example of exercises) {
      for (const [name, value] of Object.entries(example.vars)) {
        await programsMock.setVar(name, value as VarValue, true);
      }
      const request = { source: example.source, device: config.id, path: true };
      if (example.id === 10) {
        await settle(api.stopAll());
        const status = await settle(api.sendCommandWait(config.id, "M463"));
        expect(status.replies.join(" ")).toContain("robot_stop=1");
        await settle(api.deviceAction(config.id, { type: "home" }));
        expect((await settle(programsMock.dryRun(request))).verdict).toBe("failed");
        await programsMock.setVar("ElbotCount", { type: "number", value: 3 }, true);
      }
      const before = new Map(db.vars);
      const report = await settle(programsMock.dryRun(request));
      expect(report.verdict, JSON.stringify(report.error)).toBe("completed");
      expect(report.devices[0].robot?.toolOn).toBe(example.releases.length);
      const path = report.devices[0].robot?.path ?? [];
      const drops = path.filter((p, i) => !p.tool && path[i-1]?.tool);
      expect(drops.map(({ x,y,z }) => [x,y,z])).toEqual(example.releases.map(({x,y,z}) => [x,y,z]));
      expect(db.vars).toEqual(before);
      const program = await programsMock.createProgram("Example " + example.id, example.source);
      try {
        await programsMock.runProgram(program.id, { defaultDevice: config.id });
        await vi.advanceTimersByTimeAsync(300000);
        const worker = db.workers.get(program.id);
        expect(worker?.state, JSON.stringify(worker?.error)).toBe("completed");
        expect(db.devices.get(config.id)?.state.robot?.outputs[0].value).toBe(0);
        expect(db.vars.get("ElbotCount")?.value).toEqual({ type: "number", value: example.id === 10 ? 8 : example.releases.length });
      } finally { await programsMock.deleteProgram(program.id); }
    }
  } finally { db.vars.clear(); for (const [k,v] of original) db.vars.set(k,v); }
});
