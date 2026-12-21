import { referenceBlock } from "../../api/motionReadiness";
import type { DeviceInfo } from "../../api/types";

// The scheduler may be idle while manual motion still needs a new reference.
// Prefer the most restrictive state, irrespective of the selected device.
export function readinessHint(devices: DeviceInfo[], requireHome: boolean) {
  let homing = false;
  let needsHome = false;
  for (const { connection, state } of devices) {
    if (connection !== "connected") continue;
    const axis = state.robot ?? state.slider;
    if (!axis) continue;
    const block = referenceBlock(axis.homed, state.robot?.stopped ?? false, requireHome);
    if (block === "stopped") return state.robot?.stopIgnored ? "op.phase.needsHome" : "wb.cell.stopped";
    if (block === "homing") homing = true;
    else if (block === "notHomed") needsHome = true;
  }
  if (homing) return "control.homing";
  return needsHome ? "op.phase.needsHome" : null;
}
