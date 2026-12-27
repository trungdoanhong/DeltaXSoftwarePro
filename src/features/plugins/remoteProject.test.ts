import { beforeEach, describe, expect, it, vi } from "vitest";
import type { DeviceInfo, PluginManifest, PluginPermission } from "../../api/types";

const calls = vi.hoisted(() => ({
  listPrograms: vi.fn(),
  getProgram: vi.fn(),
  createProgram: vi.fn(),
  saveProgram: vi.fn(),
  setProgramDevice: vi.fn(),
  setVar: vi.fn(),
  dryRun: vi.fn(),
}));
vi.mock("../../api", async (original) => ({ ...(await original<object>()), api: calls }));

import { useApp } from "../../store/app";
import { programMark } from "./calls";
import { projectCore, worksOnProject } from "./remoteProject";
import { previews } from "./remotePreview";

const PALLET = previews.find((p) => p.plugin.manifest.namespace === "Pallet")!.plugin.manifest;
const having = (...permissions: PluginPermission[]): PluginManifest => ({ ...PALLET, permissions });

const elbot = {
  config: { id: "arm-1", name: "Elbot", kind: "robot", profile: "elbot", link: { type: "simulated" }, options: {} },
  connection: "connected",
  state: { robot: { homed: "homed", position: { x: 800, y: -200, z: 400 } } },
} as unknown as DeviceInfo;

beforeEach(() => {
  vi.resetAllMocks();
  const kept = new Map<string, string>();
  vi.stubGlobal("localStorage", { getItem: (k: string) => kept.get(k) ?? null, setItem: (k: string, v: string) => void kept.set(k, v) });
  calls.createProgram.mockResolvedValue({ id: "p1", name: "Pallet", defaultDevice: null });
  calls.saveProgram.mockResolvedValue({ id: "p1", name: "Pallet", defaultDevice: "arm-1" });
  calls.setProgramDevice.mockResolvedValue({ id: "p1", name: "Pallet", defaultDevice: "arm-1" });
  calls.listPrograms.mockResolvedValue([]);
  useApp.setState({
    project: { name: "Cell", path: "/cells/one" } as never,
    devices: { "arm-1": elbot },
    deviceOrder: ["arm-1"],
    vars: {},
    workers: {},
  });
});

describe("Bundled plugins on the project from a browser", () => {
  it("lets only pages with rights of the project work on it", () => {
    expect(worksOnProject(having("project.read", "programs.write", "points.write"))).toBe(true);
    for (const right of ["devices.control", "devices.read", "network", "helper", "files", "files.pick", "phone", "camera.read"] as const) {
      expect(worksOnProject(having("project.read", right))).toBe(false);
    }
    expect(previews.filter((p) => p.live).map((p) => p.plugin.manifest.namespace).sort()).toEqual(["Art", "Pallet", "Print", "Touch"]);
  });

  it("shows the robot of the open project, not a sample", async () => {
    expect(await projectCore(PALLET, [])("project.info", {})).toMatchObject({
      name: "Cell",
      robots: [{ id: "arm-1", name: "Elbot", simulated: true, homed: true, position: { x: 800, y: -200, z: 400 } }],
    });
  });

  it("saves a program and a point through the ordinary commands", async () => {
    const call = projectCore(PALLET, []);
    await call("programs.save", { name: "Pallet", source: "G28", device: "arm-1" });
    expect(calls.createProgram).toHaveBeenCalledWith("Pallet", `${programMark(PALLET.id)}\nG28`);
    expect(calls.setProgramDevice).toHaveBeenCalledWith("p1", "arm-1");
    await call("points.save", { name: "PalletPick", x: 1, y: 2, z: 3 });
    expect(calls.setVar).toHaveBeenCalledWith("PalletPick", { type: "point3", value: { x: 1, y: 2, z: 3 } }, true);
  });

  it("never writes over a program a person made, or one that runs", async () => {
    calls.listPrograms.mockResolvedValue([{ id: "p1", name: "pallet " }]);
    calls.getProgram.mockResolvedValue({ source: "G28 ; mine" });
    const call = projectCore(PALLET, []);
    await expect(call("programs.save", { name: "Pallet", source: "G28" })).rejects.toMatchObject({ code: "conflict" });
    calls.getProgram.mockResolvedValue({ source: `${programMark(PALLET.id)}\nG28` });
    useApp.setState({ workers: { p1: { state: "running" } as never } });
    await expect(call("programs.save", { name: "Pallet", source: "G28" })).rejects.toMatchObject({ code: "busy" });
    expect(calls.saveProgram).not.toHaveBeenCalled();
    useApp.setState({ workers: { p1: { state: "completed" } as never } });
    await call("programs.save", { name: "Pallet", source: "G28" });
    expect(calls.saveProgram).toHaveBeenCalledOnce();
  });

  it("passes on what the core refuses and gives no control of the cell", async () => {
    calls.createProgram.mockRejectedValue({ code: "engineerRequired", message: "no" });
    const call = projectCore(PALLET, []);
    await expect(call("programs.save", { name: "Pallet", source: "G28" })).rejects.toMatchObject({ code: "engineerRequired" });
    await expect(call("control.act", { action: "home" })).rejects.toBeDefined();
  });

  it("keeps a design for each project", async () => {
    await projectCore(PALLET, [])("storage.set", { value: { layers: 3 } });
    expect(await projectCore(PALLET, [])("storage.get", {})).toEqual({ layers: 3 });
    useApp.setState({ project: { name: "Other", path: "/cells/two" } as never });
    expect(await projectCore(PALLET, [])("storage.get", {})).toBeNull();
  });
});
