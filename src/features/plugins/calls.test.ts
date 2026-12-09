import { describe, expect, it } from "vitest";
import type { PluginManifest } from "../../api/pluginTypes";
import { networkOrigin, plainPath, pluginCoreCall, urlAllowed, type ProjectAccess } from "./calls";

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
