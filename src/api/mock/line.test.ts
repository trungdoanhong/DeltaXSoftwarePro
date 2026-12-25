// The mock's emergency-stop watch follows the core's rules (deltax-core tests/line.rs).
import { beforeEach, describe, expect, it } from "vitest";
import { mockApi as api } from "./index";
import { lineKey } from "./interlock";
import { removeKey, writeJson } from "./project/storage";
import { syncInterlock } from "./devices";
import { db } from "./state";

const code = (p: Promise<unknown>) => p.then(() => "ok", (e: { code: string }) => e.code);

describe("the emergency stop in the mock", () => {
  beforeEach(async () => {
    removeKey(lineKey());
    syncInterlock();
    for (const id of [...db.devices.keys()]) await api.removeDevice(id);
    db.cell = { mode: "ready", fault: null, quarantined: [], running: [], interlock: null };
  });

  it("locks an idle cell without a fault while its signal cannot be read", async () => {
    const robot = (await api.startDemo("delta-x-3")).config.id;
    await api.setLineSetup({ start: null, stop: null, estop: "io9.EStop", estopOkHigh: true });
    const cell = await api.cellState();
    expect(cell.interlock?.reason).toBe("estopUnreadable");
    expect(cell.mode).toBe("ready");
    expect(await code(api.deviceAction(robot, { type: "home" }))).toBe("emergencyStop");
    expect(await code(api.sendCommand(robot, "G28"))).toBe("emergencyStop");
    expect(await code(api.deviceAction(robot, { type: "queryPosition" }))).not.toBe("emergencyStop");
    expect(await code(api.stopAll())).toBe("ok");
    await api.setLineSetup({ start: null, stop: null, estop: null, estopOkHigh: true });
    expect((await api.cellState()).interlock).toBeNull();
  });

  it("stays locked with a damaged setup until it is saved again", async () => {
    writeJson(lineKey(), ["not", "a", "setup"]);
    syncInterlock();
    expect((await api.cellState()).interlock?.reason).toBe("lineSetupUnreadable");
    const status = await api.lineStatus();
    expect(status.setupProblem).toBeTruthy();
    await api.setLineSetup(await api.lineSetup());
    expect((await api.cellState()).interlock).toBeNull();
  });
});
