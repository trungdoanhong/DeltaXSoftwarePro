// How the state of a device is shown in the rail and its dialogs.
// OWNER: ui-workspace.
import type { ConnectionState, DeviceInfo } from "../../api/types";

export type DeviceTone = "ok" | "busy" | "bad" | "held" | "off";

/** One colour per situation; a held (quarantined) device outranks its connection state. */
export function deviceTone(device: DeviceInfo, quarantined: boolean): DeviceTone {
  if (quarantined) return "held";
  const map: Record<ConnectionState, DeviceTone> = {
    connected: "ok",
    connecting: "busy",
    identifying: "busy",
    lost: "bad",
    disconnected: "off",
  };
  return map[device.connection];
}

export function isQuarantined(device: DeviceInfo, cellQuarantined: string[]): boolean {
  return device.queue.quarantined || cellQuarantined.includes(device.config.id);
}
