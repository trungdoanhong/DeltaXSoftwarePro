// The start screen's list: what the port scan found, merged with the devices of the open
// project. Pure, so the merging rules can be tested. OWNER: ui-core.
import type { ApiError, DetectedDevice, DeviceInfo, PortInfo, ProbeResult, ProfileInfo } from "../../api/types";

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
      displaced: boolean;
    }
  /** A port where a known device answered and that is not in the project yet. */
  | { type: "detected"; key: string; port: PortInfo; probe: ProbeResult; profile: ProfileInfo }
  /** A port where nothing recognisable answered (or that could not be opened). */
  | { type: "unknown"; key: string; port: PortInfo; error: ApiError | null };

function boundTo(devices: DeviceInfo[], found: DetectedDevice): DeviceInfo | undefined {
  return devices.find(
    (d) =>
      d.config.id === found.device || (d.config.link.type === "serial" && d.config.link.port === found.port.name),
  );
}

const live = (d: DeviceInfo) => d.connection !== "disconnected" && d.connection !== "lost";

/** What answered on the port is not the device saved there (another kind or model). */
function answersAsOther(probe: ProbeResult, device: DeviceInfo): boolean {
  return probe.kind !== device.config.kind || (probe.profile !== null && probe.profile !== device.config.profile);
}

/** A project device that is not connected, whose saved serial port is not in the scan, and
 *  that is the kind (and model, when the reply tells it) of what answered on `found`. */
function movedHere(devices: DeviceInfo[], scan: DetectedDevice[], found: DetectedDevice): DeviceInfo | undefined {
  const probe = found.probe;
  if (!probe) return undefined;
  return devices.find((d) => {
    const link = d.config.link;
    return (
      link.type === "serial" &&
      !live(d) &&
      !scan.some((f) => f.port.name === link.port) &&
      !answersAsOther(probe, d)
    );
  });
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
    // A USB port is named after the socket it is in: a device plugged into another socket
    // comes back on a port that may be saved for another device of the project.
    const moved =
      (!bound || (!live(bound) && found.probe && answersAsOther(found.probe, bound))) &&
      movedHere(devices, scan, found);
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
        displaced: false,
      });
      continue;
    }
    const profile = found.probe?.profile ? profiles.find((p) => p.id === found.probe?.profile) : undefined;
    if (found.probe && profile) {
      cards.push({ type: "detected", key: `port:${found.port.name}`, port: found.port, probe: found.probe, profile });
    } else {
      // "Nothing answered" is the normal state of an unknown port, not an error to shout about.
      const error = found.error && found.error.code !== "notRecognized" ? found.error : null;
      cards.push({ type: "unknown", key: `port:${found.port.name}`, port: found.port, error });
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
    });
  }

  return cards
    .map((card, index) => ({ card, index }))
    .sort((a, b) => rank(a.card) - rank(b.card) || a.index - b.index)
    .map((entry) => entry.card);
}

/** The profile offered first when the user has to pick a model by hand. */
export function defaultProfileChoice(profiles: ProfileInfo[]): string {
  return (profiles.find((p) => p.kind === "robot") ?? profiles[0])?.id ?? "";
}

/** The model the simulator button starts with: Delta X 3 when the core offers it. */
export function defaultSimulatorChoice(profiles: ProfileInfo[]): string {
  const simulated = profiles.filter((p) => p.simulated);
  return (simulated.find((p) => p.id === "delta-x-3") ?? simulated[0])?.id ?? "";
}
