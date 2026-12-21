import { expect, it } from "vitest";
import type { DeviceInfo, HomeState } from "../../api/types";
import { readinessHint } from "./readiness";

function robot(homed: HomeState, stopped = false, connection = "connected") {
  return { connection, state: { robot: { homed, stopped } } } as DeviceInfo;
}

it("gives a latched stop priority over stale homing and an optional home policy", () => {
  const stopped = robot("homed", true);
  expect(readinessHint([robot("homed"), stopped], false)).toBe("wb.cell.stopped");
  expect(readinessHint([stopped, robot("homing")], true)).toBe("wb.cell.stopped");
  expect(readinessHint([robot("homed", true, "lost")], true)).toBeNull();
});

it("shows progress and clears the hint when the connected devices are ready", () => {
  expect(readinessHint([robot("unknown")], true)).toBe("op.phase.needsHome");
  expect(readinessHint([robot("unknown")], false)).toBeNull();
  expect(readinessHint([robot("homing")], true)).toBe("control.homing");
  expect(readinessHint([robot("homed")], true)).toBeNull();
});
