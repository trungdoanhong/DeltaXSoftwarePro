import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { DeviceInfo, PhonePose, WorkFrame } from "../../api/types";
import { useApp } from "../../store/app";
import { phoneDrive } from "./drive";
import { phoneCall, phoneView } from "./forPlugins";
import { usePhone } from "./phoneLink";

vi.mock("../../api", () => ({ api: {} }));
vi.mock("../../i18n", () => ({ t: (key: string) => key }));
vi.mock("../../panels/workspace/useFollow", () => ({
  Follower: class {
    start() {}
    move() {}
    stop() {}
  },
}));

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
const context = { owner: "paint", controlAllowed: async () => true };
const view = () => phoneView(context.owner);
const arm = (params = {}) => phoneCall("phone.drive", { device: "arm", on: true, frame: "Grid", ...params }, context);
const setup = (params: object) => phoneCall("phone.sheet", { ...params }, context);

describe("the window's sheet drive", () => {
  beforeEach(() => {
    vi.stubGlobal("window", new EventTarget());
    useApp.setState({ devices: { arm: robot([sheet]) } });
    usePhone.setState({ status: "connected", phone: { id: "test", name: "Test" }, source: "sheet", pose: pose(0), tracking: true });
  });
  afterEach(() => {
    phoneDrive.release(context.owner);
    usePhone.setState(usePhone.getInitialState());
    useApp.setState(useApp.getInitialState());
    vi.unstubAllGlobals();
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
