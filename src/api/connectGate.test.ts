import { afterEach, describe, expect, it } from "vitest";
import { gatedApi, isDeclined, setConnectGate, type ConnectTarget } from "./connectGate";
import { api as tauriApi, type Api } from "./commands";

const calls: string[] = [];
const base = {
  connectDevice: async (id: string) => {
    calls.push(`connect ${id}`);
    return { id } as never;
  },
  connectProjectDevices: async () => {
    calls.push("project");
    return [];
  },
  quickConnect: async (link: { type: string }) => {
    calls.push(`quick ${link.type}`);
    return {} as never;
  },
} as unknown as Api;

afterEach(() => {
  setConnectGate(null);
  calls.length = 0;
});

describe("connect gate", () => {
  it("lets every connection through when no gate is installed", async () => {
    const api = gatedApi(base);
    await api.connectDevice("robot0");
    await api.quickConnect({ type: "simulated", model: "delta-x-3" });
    expect(calls).toEqual(["connect robot0", "quick simulated"]);
  });

  it("asks the gate first and calls the connection off when it says no", async () => {
    const seen: ConnectTarget[] = [];
    setConnectGate(async (target) => {
      seen.push(target);
      return false;
    });
    const api = gatedApi(base);
    const error = await api.connectDevice("robot0").catch((e: unknown) => e);
    expect(isDeclined(error)).toBe(true);
    expect(calls).toEqual([]);
    expect(seen).toEqual([{ device: "robot0" }]);
  });

  it("connects once the gate agrees", async () => {
    setConnectGate(async () => true);
    await gatedApi(base).quickConnect({ type: "serial", port: "COM5", baud: 115200 });
    expect(calls).toEqual(["quick serial"]);
  });

  it("asks before every call that connects something", async () => {
    const connecting = Object.keys(tauriApi).filter((name) => /^(connect|quick)/.test(name)).sort();
    expect(connecting).toEqual(["connectDevice", "connectProjectDevices", "quickConnect"]);
    setConnectGate(async () => false);
    const api = gatedApi(base) as unknown as Record<string, (arg: unknown) => Promise<unknown>>;
    for (const name of connecting) expect(isDeclined(await api[name]({}).catch((e: unknown) => e)), name).toBe(true);
    expect(calls).toEqual([]);
  });

  it("tells a declined connection from other cancellations", () => {
    expect(isDeclined({ code: "cancelled", message: "stopped by the operator" })).toBe(false);
    expect(isDeclined(null)).toBe(false);
  });
});
