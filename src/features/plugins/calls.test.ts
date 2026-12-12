import { describe, expect, it } from "vitest";
import type { PluginManifest } from "../../api/pluginTypes";
import { networkOrigin, plainPath, pluginCoreCall, programMark, urlAllowed, type ProjectAccess } from "./calls";

const manifest = (permissions: PluginManifest["permissions"], network?: string[]): PluginManifest => ({
  id: "com.tests.one",
  version: "1.0.0",
  sdk: 2,
  name: { en: "One" },
  description: { en: "A plugin of the tests." },
  author: "Tests",
  namespace: "One",
  permissions,
  ...(network ? { network } : {}),
});

function project(): ProjectAccess {
  const vars = new Map<string, unknown>();
  let controlOn = false;
  return {
    key: () => "p",
    view: async () => ({ name: "p", robots: [], points: [] }),
    hasDevice: () => true,
    setPoint: async () => undefined,
    findProgram: async () => null,
    isRunning: () => false,
    createProgram: async (name) => ({ id: "1", name, defaultDevice: null }),
    saveProgram: async (id) => ({ id, name: "x", defaultDevice: null }),
    setProgramDevice: async (id) => ({ id, name: "x" }),
    storage: new Map(),
    files: new Map(),
    rights: {
      variableSet: async (name, value) => void vars.set(name, value),
      namespaces: () => [{ id: "com.tests.pen", namespace: "Pen" }],
      controlAllowed: () => controlOn,
      act: async () => {
        controlOn = false;
        return { ok: true };
      },
    },
  };
}

const refused = async (promise: Promise<unknown>) => {
  try {
    await promise;
  } catch (e) {
    return (e as { code: string }).code;
  }
  return "answered";
};

describe("the calls of more rights, as the core checks them", () => {
  it("compares addresses as origins", () => {
    expect(networkOrigin("HTTPS://Example.com/")).toBe("https://example.com");
    expect(networkOrigin("http://192.168.1.20:8000")).toBe("http://192.168.1.20:8000");
    expect(networkOrigin("https://example.com/path")).toBeNull();
    expect(urlAllowed("https://example.com/a?b", ["https://example.com"])).toBe(true);
    expect(urlAllowed("https://example.com:444/a", ["https://example.com"])).toBe(false);
    expect(urlAllowed("http://example.com/a", ["https://example.com"])).toBe(false);
    expect(urlAllowed("https://u:p@example.com/a", ["https://example.com"])).toBe(false);
    expect(urlAllowed("file:///etc/passwd", ["https://example.com"])).toBe(false);
  });

  it("keeps paths inside the plugin's folder", () => {
    for (const ok of ["a.txt", "a/b/c.jpg"]) expect(plainPath(ok)).toBe(true);
    for (const bad of ["", "../a", "a/../../b", "/etc/passwd", ".hidden", "a//b", "C:/x", "a\\b"]) expect(plainPath(bad)).toBe(false);
  });

  it("keeps files, refuses another plugin's variables and the network outside the manifest", async () => {
    const access = project();
    const m = manifest(["files", "variables.write", "network"], ["https://example.com"]);
    await pluginCoreCall(m, "files.write", { path: "a/b.txt", text: "one" }, access);
    await pluginCoreCall(m, "files.write", { path: "a/b.txt", text: " two", append: true }, access);
    expect(await pluginCoreCall(m, "files.read", { path: "a/b.txt" }, access)).toEqual({ text: "one two" });
    expect(await pluginCoreCall(m, "files.list", {}, access)).toEqual([{ name: "a", dir: true, size: 0, modified: null }]);
    expect(await refused(pluginCoreCall(m, "files.write", { path: "../x", text: "x" }, access))).toBe("invalidArgument");
    expect(await refused(pluginCoreCall(m, "variables.set", { name: "PenCorner", value: { type: "number", value: 1 } }, access))).toBe("permissionDenied");
    await pluginCoreCall(m, "variables.set", { name: "OneCount", value: { type: "number", value: 1 } }, access);
    expect(await refused(pluginCoreCall(m, "net.fetch", { url: "https://other.com" }, access))).toBe("permissionDenied");
    expect(await refused(pluginCoreCall(manifest([]), "files.list", {}, access))).toBe("permissionDenied");
    expect(await refused(pluginCoreCall(m, "picked.read", { path: "/etc/passwd" }, access))).toBe("permissionDenied");
  });

  it("controls only while the switch is on", async () => {
    const access = project();
    const m = manifest(["devices.control"]);
    const home = { device: "robot1", action: { type: "home" } };
    expect(await refused(pluginCoreCall(m, "control.act", home, access))).toBe("controlDisabled");
    access.rights!.controlAllowed = () => true;
    expect(await pluginCoreCall(m, "control.act", home, access)).toEqual({ ok: true });
  });
});

describe("trying and showing, as the core checks them", () => {
  const tryProject = (): ProjectAccess => {
    const p = project();
    p.view = async () => ({ name: "p", robots: [{ id: "robot0" } as never], points: [] });
    p.rights = {
      ...p.rights,
      dryRun: async (request) => ({ verdict: "completed", request }),
      programSource: async (id) => (id === "mine" ? `${programMark("com.tests.one")}\nG28` : id === "theirs" ? "G28" : null),
    };
    return p;
  };

  it("tries a text or its own program, and shows only with view.draw", async () => {
    const p = tryProject();
    const one = manifest(["programs.try"]);
    const report = (await pluginCoreCall(one, "programs.dryRun", { source: "G28", homed: true }, p)) as { request: Record<string, unknown> };
    expect(report.request).toEqual({ source: "G28", homed: true, path: false });
    expect(await refused(pluginCoreCall(one, "programs.dryRun", { program: "mine" }, p))).toBe("answered");
    expect(await refused(pluginCoreCall(one, "programs.dryRun", { program: "theirs" }, p))).toBe("permissionDenied");
    expect(await refused(pluginCoreCall(one, "programs.dryRun", { source: "G28", show: true }, p))).toBe("permissionDenied");
    const both = manifest(["programs.try", "view.draw"]);
    const shown = (await pluginCoreCall(both, "programs.dryRun", { source: "G28", show: true }, p)) as { request: Record<string, unknown> };
    expect(shown.request.path).toBe(true);
    expect(await refused(pluginCoreCall(manifest(["view.draw"]), "programs.dryRun", { source: "G28" }, p))).toBe("permissionDenied");
  });

  it("gives a planned path back checked", async () => {
    const p = tryProject();
    const draw = manifest(["view.draw"]);
    const points = [{ x: 0, y: 0, z: -350 }, { x: 50, y: 0, z: -350, tool: true }];
    expect(await pluginCoreCall(draw, "view.show", { device: "robot0", name: "Layer 1", points }, p)).toEqual({ device: "robot0", name: "Layer 1", points });
    expect(await refused(pluginCoreCall(draw, "view.show", { device: "nobody", points }, p))).toBe("notFound");
    expect(await refused(pluginCoreCall(draw, "view.show", { device: "robot0", points: points.slice(1) }, p))).toBe("invalidArgument");
    expect(await refused(pluginCoreCall(draw, "view.show", { device: "robot0", points: [{ x: 0, y: 0 }, points[1]] }, p))).toBe("invalidArgument");
    expect(await refused(pluginCoreCall(manifest(["programs.try"]), "view.show", { device: "robot0", points }, p))).toBe("permissionDenied");
  });
});
