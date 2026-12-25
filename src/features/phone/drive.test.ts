import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { DeviceInfo, PhonePose, WorkFrame } from "../../api/types";
import { useApp } from "../../store/app";
import { stopEverything } from "../stop/stop";
import { phoneDrive } from "./drive";
import { phoneCall, phoneView, watchPhone } from "./forPlugins";
import { phoneLink, usePhone } from "./phoneLink";

const api = vi.hoisted(() => ({
  followStart: vi.fn(),
  remoteStatus: vi.fn(async () => ({ running: false })),
  remoteSetEnabled: vi.fn(),
  followTarget: vi.fn(async () => {}),
  followStop: vi.fn(async () => {}),
  stopAll: vi.fn(async () => {}),
  phoneLinkOpen: async () => ({ code: "test", links: [] }),
  phoneLinkClose: async () => {},
  phoneCameras: async () => [],
  phoneOfferTake: async () => ({ id: 1, sdp: "" }),
  phoneAnswerPut: async () => {},
}));
vi.mock("../../api", () => ({ api }));
vi.mock("../../i18n", () => ({ t: (key: string) => key }));
vi.mock("../../store/ui", () => ({ ui: { toast: vi.fn(), toastError: vi.fn() } }));

const sheet: WorkFrame = { name: "Grid", origin: [0, 600, 300], xPoint: [0, 792, 300], planePoint: [0, 600, 492] };
const robot = (frames: WorkFrame[]) => ({
  config: { id: "arm", kind: "robot", options: { frames } },
  connection: "connected",
  queue: { quarantined: false },
  state: { robot: { homed: "homed", position: { x: 100, y: 640, z: 350, w: 165, u: 10, v: -30 } } },
}) as DeviceInfo;
const pose = (x: number) => ({
  found: true, position: [x, 0, 320], rotation: [[1, 0, 0], [0, -1, 0], [0, 0, -1]],
}) as PhonePose;
const follow = vi.fn(async () => ({ id: 17, device: "arm", heartbeatMs: 450, maxMs: 30_000 }));
const context = { owner: Symbol("paint"), controlAllowed: async () => true, openDoor: async () => false, follow };
const view = () => phoneView(context.owner);
const arm = (params = {}) => phoneCall("phone.drive", { device: "arm", on: true, frame: "Grid", ...params }, context);
const setup = (params: object) => phoneCall("phone.sheet", { ...params }, context);

describe("the window's sheet drive", () => {
  beforeEach(() => {
    vi.useFakeTimers();
    vi.clearAllMocks();
    vi.stubGlobal("window", new EventTarget());
    vi.stubGlobal("requestAnimationFrame", (fn: () => void) => setTimeout(fn, 16));
    vi.stubGlobal("cancelAnimationFrame", clearTimeout);
    useApp.setState({ devices: { arm: robot([sheet]) } });
    usePhone.setState({ status: "connected", phone: { id: "test", name: "Test" }, source: "sheet", pose: pose(0), tracking: true });
  });
  afterEach(() => {
    phoneDrive.release(context.owner);
    usePhone.setState(usePhone.getInitialState());
    useApp.setState(useApp.getInitialState());
    vi.restoreAllMocks();
    vi.useRealTimers();
    vi.unstubAllGlobals();
  });
  it("pulses on each sheet pose even when rendering and timers are suspended", async () => {
    let now = 0;
    vi.spyOn(performance, "now").mockImplementation(() => now);
    vi.stubGlobal("requestAnimationFrame", vi.fn(() => 1));
    await arm();
    usePhone.setState({ hold: true });
    await Promise.resolve();
    // Deliver six camera updates without running any frame or timer callbacks.
    for (let i = 1; i <= 6; i++) {
      now += 160;
      usePhone.setState({ pose: pose(i * 10), foundAt: performance.now() });
      expect(api.followTarget).toHaveBeenLastCalledWith(17, { x: 100, y: 640 + i * 5, z: 350 });
      useApp.setState({ devices: { arm: robot([sheet]) } });
    }
    expect(api.followTarget).toHaveBeenCalledTimes(7);
    usePhone.setState({ hold: false });
    await vi.advanceTimersByTimeAsync(500);
    expect(api.followTarget).toHaveBeenCalledTimes(7);
  });

  it("returns a delayed lease without sending a stale phone target", async () => {
    await arm();
    usePhone.setState({ hold: true });
    vi.spyOn(performance, "now").mockReturnValue(301);
    await Promise.resolve();
    expect(api.followStop).toHaveBeenCalledWith(17);
    expect(api.followTarget).not.toHaveBeenCalled();
    expect(view().drive).toMatchObject({ moving: false, ended: true, target: null });
  });

  it("sends robot coordinates, records local ones and disarms on a corner edit", async () => {
    await arm();
    usePhone.setState({ hold: true });
    usePhone.setState({ pose: pose(100) });
    expect(view().drive.target).toMatchObject({ x: 100, y: 690, z: 350 });
    expect(view().drive.sample).toMatchObject({ x: 90, y: 50, z: 100 });
    await expect(setup({ squareMm: 20 })).rejects.toMatchObject({ code: "busy" });
    useApp.setState({ devices: { arm: robot([{ ...sheet, origin: [10, 600, 300] }]) } });
    expect(view().drive).toMatchObject({ on: false, target: null, sample: null });
  });
  it("requires a fresh press after a missed picture and disarms on Escape", async () => {
    await arm();
    usePhone.setState({ hold: true });
    usePhone.setState({ pose: null });
    usePhone.setState({ pose: pose(100) });
    expect(view().drive).toMatchObject({ target: null, ended: true });
    usePhone.setState({ hold: false });
    usePhone.setState({ hold: true });
    expect(view().drive.target).toMatchObject({ x: 100, y: 640, z: 350 });
    window.dispatchEvent(Object.assign(new Event("keydown"), { key: "Escape" }));
    expect(view().drive).toMatchObject({ on: false, target: null });
  });
  it("disarms when the pose stream goes stale before WebRTC detects a lost peer", async () => {
    await arm();
    usePhone.setState({ hold: true });
    usePhone.setState({ tracking: false });
    usePhone.setState({ tracking: true, pose: pose(100) });
    expect(view().drive).toMatchObject({ on: false, target: null, sample: null });
  });
  it("moves the robot in the plugin's name, never in the name of the person at the computer", async () => {
    await arm({ feed: 35 });
    usePhone.setState({ hold: true });
    await vi.advanceTimersByTimeAsync(20);
    expect(follow).toHaveBeenCalledTimes(1);
    expect(api.followStart).not.toHaveBeenCalled();
  });
  it("opens the remote door only when the person says so", async () => {
    usePhone.setState({ status: "closed" });
    const open = (params: object, openDoor = async () => false) => phoneCall("phone.open", { ...params }, { ...context, openDoor });
    await expect(open({})).rejects.toMatchObject({ code: "notConnected" });
    await expect(open({ openDoor: true })).rejects.toMatchObject({ code: "cancelled" });
    expect(usePhone.getState().status).toBe("closed");
    const asked = vi.fn(async () => true);
    await open({ openDoor: true }, asked);
    expect(asked).toHaveBeenCalledTimes(1);
    expect(api.remoteSetEnabled).not.toHaveBeenCalled();
    phoneLink.close();
  });
  it("requires sheet alignment, refuses conflicting axes and stops if registration is lost", async () => {
    usePhone.setState({ source: "ar" });
    await expect(arm()).rejects.toMatchObject({ code: "invalidArgument" });
    usePhone.setState({ aligned: true });
    await expect(arm({ turn: 90 })).rejects.toMatchObject({ code: "invalidArgument" });
    await expect(arm({ frame: "gone" })).rejects.toMatchObject({ code: "invalidArgument" });
    await arm();
    expect(view().drive.on).toBe(true);
    usePhone.setState({ aligned: false });
    expect(view().drive.on).toBe(false);
  });
  const stops = [
    { reason: "STOP", stop: () => stopEverything() },
    { reason: "Escape", stop: () => window.dispatchEvent(Object.assign(new Event("keydown"), { key: "Escape" })) },
    { reason: "blur", stop: () => window.dispatchEvent(new Event("blur")) },
    { reason: "Auto", stop: () => useApp.setState(({ cell }) => ({ cell: { ...cell, mode: "autoRunning" } })) },
    { reason: "disconnect", stop: () => usePhone.setState({ status: "waiting" }) },
    { reason: "page close", stop: () => phoneDrive.release(context.owner) },
    { reason: "stopDrive", stop: () => phoneCall("phone.stopDrive", {}, context) },
  ];

  it.each(stops)("ends the lease on $reason and cannot resume on its own", async ({ stop }) => {
    await arm({ feed: 35 });
    usePhone.setState({ hold: true });
    await vi.advanceTimersByTimeAsync(20);
    expect(follow).toHaveBeenCalledWith({ device: "arm", feed: 35 });
    expect(view().drive.moving).toBe(true);
    await stop();
    expect(api.followStop).toHaveBeenCalledWith(17);
    useApp.setState({ cell: useApp.getInitialState().cell });
    usePhone.setState({ hold: false, status: "connected" });
    usePhone.setState({ hold: true, pose: pose(100) });
    await vi.advanceTimersByTimeAsync(500);
    expect(follow).toHaveBeenCalledTimes(1);
    expect(view().drive).toMatchObject({ on: false, moving: false, sample: null, target: null });
  });

  it.each([...stops, { reason: "early hold", stop: () => usePhone.setState({ hold: true }) }])(
    "cancels a pending switch check on $reason",
    async ({ stop }) => {
      const request = arm();
      void stop();
      await expect(request).rejects.toMatchObject({ code: "cancelled" });
      expect(view().drive.on).toBe(false);
      expect(follow).not.toHaveBeenCalled();
    },
  );

  it("does not send a target when the follow lease arrives after STOP", async () => {
    await arm();
    usePhone.setState({ hold: true });
    await stopEverything();
    await vi.advanceTimersByTimeAsync(200);
    expect(api.followStop).toHaveBeenCalledWith(17);
    expect(api.followTarget).not.toHaveBeenCalled();
  });

  it("isolates pages even for the same plugin and ignores a previous page's late switch reply", async () => {
    let reply!: (allowed: boolean) => void;
    const close = watchPhone(context.owner, () => {}, () => new Promise<boolean>((resolve) => { reply = resolve; }));
    const other = { ...context, owner: Symbol("paint") };
    const drive = () => phoneCall("phone.drive", { device: "arm", on: true }, other);
    try {
      await arm();
      await expect(drive()).rejects.toMatchObject({ code: "conflict" });
      await vi.advanceTimersByTimeAsync(1000);
      close();
      await drive();
      reply(false);
      await vi.advanceTimersByTimeAsync(0);
      expect(phoneView(other.owner).drive).toMatchObject({ mine: true, on: true });
    } finally {
      close();
      phoneDrive.release(other.owner);
    }
  });

  it("refuses a disabled switch and disarms if the switch check fails during a hold", async () => {
    await expect(phoneCall("phone.drive", { device: "arm", on: true }, {
      ...context, controlAllowed: async () => false,
    })).rejects.toMatchObject({ code: "controlDisabled" });
    const close = watchPhone(context.owner, () => {}, async () => { throw new Error("offline"); });
    try {
      await arm();
      usePhone.setState({ hold: true });
      await vi.advanceTimersByTimeAsync(1000);
      expect(view().drive.on).toBe(false);
      expect(api.followStop).toHaveBeenCalledWith(17);
    } finally {
      close();
    }
  });

  it("expires AR tracking 300 ms after the last pose and requires a new arm request", async () => {
    let peer!: RTCPeerConnection;
    vi.stubGlobal("RTCPeerConnection", class {
      constructor() { peer = this as unknown as RTCPeerConnection; }
      iceGatheringState = "complete";
      async setRemoteDescription() {}
      async createAnswer() {}
      async setLocalDescription() {}
      close() {}
    });
    await phoneLink.open();
    try {
      await vi.advanceTimersByTimeAsync(600);
      const channel = {} as RTCDataChannel;
      peer.ondatachannel!({ channel } as RTCDataChannelEvent);
      channel.onopen!(new Event("open"));
      const send = (hold: boolean) => channel.onmessage!(new MessageEvent("message", {
        data: JSON.stringify({ type: "pose", ...pose(0), hold }),
      }));
      send(false);
      await arm({ frame: null });
      await vi.advanceTimersByTimeAsync(33);
      send(true);
      await vi.advanceTimersByTimeAsync(299);
      expect(view().drive.moving).toBe(true);
      await vi.advanceTimersByTimeAsync(1);
      expect(view().seen).toBe(false);
      await expect(arm({ frame: null })).rejects.toMatchObject({ code: "busy" });
      send(true);
      expect(view().drive).toMatchObject({ on: false, moving: false, target: null });
      expect(api.followStop).toHaveBeenCalledWith(17);
    } finally {
      phoneLink.close();
    }
  });

  it("invalidates the old scale and keeps calibration separate from motion", async () => {
    await expect(setup({ squareMm: 201 })).rejects.toMatchObject({ code: "invalidArgument" });
    await setup({ squareMm: 19.8 });
    expect(view()).toMatchObject({ squareMm: 19.8, seen: false, pose: null });
    await setup({ teach: true });
    expect(view().teach).toMatchObject({ count: 0, need: 15 });
    await expect(arm()).rejects.toMatchObject({ code: "busy" });
    await setup({ teach: false });
    expect(view().teach).toBeNull();
  });
});
