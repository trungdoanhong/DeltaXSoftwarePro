// Which device a screen means when nobody named one. The same three answers everywhere, so the
// Console does not send to another device than the Control panel shows. OWNER: lead (contract).
import type { DeviceId, DeviceInfo } from "../api/types";

/** The device selected in the workbench, else the first one of the project. */
export function deviceInUse(devices: readonly DeviceInfo[], active: DeviceId | null | undefined): DeviceInfo | undefined {
  return devices.find((d) => d.config.id === active) ?? devices[0];
}

/** The same among the robots: a selected conveyor does not hide the robot next to it. */
export function robotInUse(devices: readonly DeviceInfo[], active: DeviceId | null | undefined): DeviceInfo | undefined {
  return deviceInUse(devices.filter((d) => d.config.kind === "robot"), active);
}

/** Where the core sends the lines of a program that is set to no device: the first robot, else
 *  the first device (`fallback_device` in the core). The selection does not count. */
export function programDevice(devices: readonly DeviceInfo[]): DeviceInfo | undefined {
  return devices.find((d) => d.config.kind === "robot") ?? devices[0];
}
