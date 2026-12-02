import { describe, expect, it } from "vitest";
import type { ConnectionState, DeviceInfo, WorkerInfo, WorkerState } from "../../api/types";
import { installBlocker } from "./updates";

function device(name: string, connection: ConnectionState): DeviceInfo {
  return { config: { name }, connection } as DeviceInfo;
}

function worker(state: WorkerState): WorkerInfo {
  return { program: "main", state } as WorkerInfo;
}

describe("installBlocker (same rule as the core)", () => {
  it("allows installing when nothing is connected or running", () => {
    expect(installBlocker([], [])).toBeNull();
    expect(
      installBlocker(
        [device("X3", "disconnected"), device("Belt", "lost")],
        [worker("idle"), worker("completed"), worker("failed"), worker("faulted")],
      ),
    ).toBeNull();
  });

  it("waits for every device to be disconnected", () => {
    for (const state of ["connecting", "identifying", "connected"] as const) {
      expect(installBlocker([device("X3", "disconnected"), device("Belt", state)], [])).toEqual({
        kind: "devices",
        names: ["Belt"],
      });
    }
  });

  it("waits for programs to stop first", () => {
    for (const state of ["validating", "running", "waitingForDevice", "waitingForTimer", "waitingForCondition", "stopping"] as const) {
      expect(installBlocker([device("X3", "connected")], [worker(state)])).toEqual({ kind: "program" });
    }
  });
});
