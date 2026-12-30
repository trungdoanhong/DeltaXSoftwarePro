// A device whose saved serial port is not plugged in: where it answers now. USB serial ports
// are named after the socket they are in (macOS `cu.usbserial-1140`), so the same robot
// plugged into another socket, or after a hub was swapped, comes back under another name.
// OWNER: ui-core.
import type { DetectedDevice, DeviceId, DeviceInfo, PortInfo, ProfileInfo } from "../../api/types";
import { detectedConnection } from "../../components/detectedConnection";

/**
 * The saved serial port of `device` when its last connect got no handshake from it there
 * (another device, or nothing, answers on that port: USB sockets swapped); null otherwise.
 */
export function silentPort(device: DeviceInfo): string | null {
  const link = device.config.link;
  if (link.type !== "serial" || !link.port) return null;
  return device.lastError?.code === "notRecognized" ? link.port : null;
}

/** The saved serial port of `device` when the OS does not list it; null otherwise. */
export function unpluggedPort(device: DeviceInfo, ports: PortInfo[]): string | null {
  const link = device.config.link;
  if (link.type !== "serial" || !link.port) return null;
  return ports.some((p) => p.name === link.port) ? null : link.port;
}

export interface PortSuggestion {
  port: string;
  /** Use the speed that actually elicited the reply on the new port. */
  baud: number;
  /** Profile the device on that port was recognised as, when its identity told. */
  profile: string | null;
  /** Another device of the project saved on the same port (it is not connected). */
  sharedWith: DeviceId | null;
}

/**
 * Ports where a device of the same kind (and profile, when the reply tells it) answered the
 * handshake of a scan. A port that another device of the project is connected through is
 * not offered: that is the other device, not this one.
 */
export function portSuggestions(
  device: DeviceInfo,
  rows: DetectedDevice[],
  devices: DeviceInfo[],
  profiles: readonly ProfileInfo[],
): PortSuggestion[] {
  const link = device.config.link;
  if (link.type !== "serial" || (device.connection !== "disconnected" && device.connection !== "lost")) return [];
  if (!profiles.some((p) => p.id === device.config.profile && p.kind === device.config.kind)) return [];
  const out: PortSuggestion[] = [];
  for (const row of rows) {
    const probe = row.probe;
    if (row.error || probe?.link.type !== "serial" || probe.link.port !== row.port.name || row.port.name === link.port) continue;
    const { conflict, unmatched } = detectedConnection(row, device, profiles, "");
    if (conflict || unmatched) continue;
    // Do not offer a stale suggestion after another device has claimed or left this port.
    const owners = devices.filter((d) => d.config.link.type === "serial" && d.config.link.port === row.port.name);
    if (owners.some((d) => d.connection !== "disconnected" && d.connection !== "lost")) continue;
    const other = owners[0];
    if ((other?.config.id ?? null) !== row.device) continue;
    out.push({ port: row.port.name, baud: probe.link.baud, profile: probe.profile, sharedWith: row.device });
  }
  return out;
}
