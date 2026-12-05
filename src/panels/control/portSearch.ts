// A device whose saved serial port is not plugged in: where it answers now. USB serial ports
// are named after the socket they are in (macOS `cu.usbserial-1140`), so the same robot
// plugged into another socket, or after a hub was swapped, comes back under another name.
// OWNER: ui-core.
import type { DetectedDevice, DeviceId, DeviceInfo, PortInfo } from "../../api/types";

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
export function portSuggestions(device: DeviceInfo, rows: DetectedDevice[], devices: DeviceInfo[]): PortSuggestion[] {
  const link = device.config.link;
  if (link.type !== "serial") return [];
  const out: PortSuggestion[] = [];
  for (const row of rows) {
    const probe = row.probe;
    if (!probe || row.port.name === link.port) continue;
    if (probe.kind !== device.config.kind) continue;
    if (probe.profile && probe.profile !== device.config.profile) continue;
    const other = row.device && row.device !== device.config.id ? devices.find((d) => d.config.id === row.device) : undefined;
    if (other && other.connection !== "disconnected" && other.connection !== "lost") continue;
    out.push({ port: row.port.name, profile: probe.profile, sharedWith: other ? other.config.id : null });
  }
  return out;
}
