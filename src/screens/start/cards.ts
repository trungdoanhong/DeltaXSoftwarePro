// The start screen's list: what the port scan found, merged with the devices of the open
// project. Pure, so the merging rules can be tested. OWNER: ui-core.
import type { ApiError, DetectedDevice, DeviceInfo, PortInfo, ProbeResult, ProfileInfo } from "../../api/types";
import { detectedConnection } from "../../components/detectedConnection";

export type Card =
  /**
   * A device of the project (connected or not), with its port when it is plugged in.
   * `movedFrom`: the device answers on `port`, not on its saved port (which is not plugged
   * in); connecting saves the new port first. `displaced`: another device answers on its
   * saved port.
   */
  | {
      type: "device";
      key: string;
      device: DeviceInfo;
      port: PortInfo | null;
      unplugged: boolean;
      movedFrom: string | null;
      movedBaud?: number;
      displaced: boolean;
      unmatched: ProbeResult | null;
    }
  /** A port where a known device answered and that is not in the project yet. */
  | { type: "detected"; key: string; row: DetectedDevice; profile: ProfileInfo }
  /** A silent, partially identified or unsupported device. Keep all scan evidence. */
  | { type: "unknown"; key: string; row: DetectedDevice; error: ApiError | null };

function boundTo(devices: DeviceInfo[], found: DetectedDevice): DeviceInfo | undefined {
  return devices.find(
    (d) =>
      d.config.id === found.device || (d.config.link.type === "serial" && d.config.link.port === found.port.name),
  );
}

const live = (d: DeviceInfo) => d.connection !== "disconnected" && d.connection !== "lost";

/** A project device that is not connected, whose saved serial port is not in the scan, and
 *  that is the kind (and model, when the reply tells it) of what answered on `found`. */
function movedHere(devices: DeviceInfo[], scan: DetectedDevice[], found: DetectedDevice, profiles: ProfileInfo[]): DeviceInfo | undefined {
  if (!found.probe) return undefined;
  const candidates = devices.filter((d) => {
    const link = d.config.link;
    if (link.type !== "serial" || live(d) || scan.some((f) => f.port.name === link.port)) return false;
    const { conflict, unmatched } = detectedConnection(found, d, profiles, "");
    return !conflict && !unmatched;
  });
  // A family reply cannot decide between two missing project devices.
  if (candidates.length !== 1) return undefined;
  const [candidate] = candidates;
  // Likewise, do not reassign a saved device to the first of several possible ports.
  const ambiguous = scan.some((other) => {
    if (other === found || !other.probe) return false;
    const owner = boundTo(devices, other);
    if (owner && !detectedConnection(other, owner, profiles, "").conflict) return false;
    const { conflict, unmatched } = detectedConnection(other, candidate, profiles, "");
    return !conflict && !unmatched;
  });
  return ambiguous ? undefined : candidate;
}

const rank = (card: Card): number => {
  if (card.type === "device") return card.device.connection === "connected" ? 0 : 1;
  return card.type === "detected" ? 2 : 3;
};

/**
 * Build the cards, most useful first: connected devices, other project devices,
 * recognised ports, then ports nobody answered on. Order inside a group is stable.
 */
export function buildCards(scan: DetectedDevice[], devices: DeviceInfo[], profiles: ProfileInfo[]): Card[] {
  const cards: Card[] = [];
  const shown = new Set<string>();
  const displaced = new Set<string>();

  for (const found of scan) {
    const bound = boundTo(devices, found);
    const { detected, conflict, unmatched } = detectedConnection(found, bound, profiles, "");
    // A USB port is named after the socket it is in: a device plugged into another socket
    // comes back on a port that may be saved for another device of the project.
    const moved = !unmatched && (!bound || conflict) && movedHere(devices, scan, found, profiles);
    if (bound && moved) displaced.add(bound.config.id);
    const device = moved || bound;
    if (device) {
      if (shown.has(device.config.id)) continue;
      shown.add(device.config.id);
      // Keyed by the port, like the "detected" card it replaces: what the screen knows about
      // this slot (connecting, an error) survives the device being added or removed.
      cards.push({
        type: "device",
        key: `port:${found.port.name}`,
        device,
        port: found.port,
        unplugged: false,
        movedFrom: moved && device.config.link.type === "serial" ? device.config.link.port : null,
        movedBaud: moved && found.probe?.link.type === "serial" ? found.probe.link.baud : undefined,
        displaced: !moved && conflict,
        unmatched: unmatched ? found.probe : null,
      });
      continue;
    }
    if (detected) {
      cards.push({ type: "detected", key: `port:${found.port.name}`, row: found, profile: detected });
    } else {
      // "Nothing answered" is the normal state of an unknown port, not an error to shout about.
      const error = found.error && found.error.code !== "notRecognized" ? found.error : null;
      cards.push({ type: "unknown", key: `port:${found.port.name}`, row: found, error });
    }
  }

  for (const device of devices) {
    if (shown.has(device.config.id)) continue;
    cards.push({
      type: "device",
      key: `device:${device.config.id}`,
      device,
      port: null,
      // A serial device whose port is not in the scan is not plugged in right now.
      unplugged: device.config.link.type === "serial" && device.connection === "disconnected",
      movedFrom: null,
      displaced: displaced.has(device.config.id),
      unmatched: null,
    });
  }

  return cards
    .map((card, index) => ({ card, index }))
    .sort((a, b) => rank(a.card) - rank(b.card) || a.index - b.index)
    .map((entry) => entry.card);
}

/** The model the simulator button starts with: Delta X 3 when the core offers it. */
export function defaultSimulatorChoice(profiles: ProfileInfo[]): string {
  const simulated = profiles.filter((p) => p.simulated);
  return (simulated.find((p) => p.id === "delta-x-3") ?? simulated[0])?.id ?? "";
}
