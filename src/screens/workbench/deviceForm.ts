// Pure checks for the device dialogs (network address, port number, device name, model).
// OWNER: ui-workspace.
import type { DeviceConfig, ProfileInfo } from "../../api/types";
import { modelPicks } from "../../components/modelPicks";

export const BAUD_RATES = [9600, 19200, 38400, 57600, 115200, 230400, 250000, 500000, 921600];

export const MAX_DEVICE_NAME = 40;

/** Why a host cannot be used, as an i18n key; null when it is fine. */
export function hostProblem(text: string): string | null {
  const host = text.trim();
  if (!host) return "device.error.host.empty";
  // An address or name only: no scheme, path, port or spaces.
  if (/[\s/\\:@?#]/.test(host) || host.length > 253) return "device.error.host.invalid";
  return null;
}

/** A TCP port typed by the operator, or null when it is not a whole number in 1…65535. */
export function parseTcpPort(text: string): number | null {
  const trimmed = text.trim();
  if (!/^\d{1,5}$/.test(trimmed)) return null;
  const port = Number(trimmed);
  return port >= 1 && port <= 65535 ? port : null;
}

/** A Modbus unit (slave) number typed by the user, or null when it is not 0…255. */
export function parseUnit(text: string): number | null {
  const trimmed = text.trim();
  if (!/^\d{1,3}$/.test(trimmed)) return null;
  const unit = Number(trimmed);
  return unit <= 255 ? unit : null;
}

/** Why a device name cannot be used, as an i18n key; null when it is fine. */
export function deviceNameProblem(text: string, taken: string[]): string | null {
  const name = text.trim();
  if (!name) return "device.error.name.empty";
  if (name.length > MAX_DEVICE_NAME) return "device.error.name.long";
  if (taken.some((other) => other.trim().toLowerCase() === name.toLowerCase())) return "device.error.name.taken";
  return null;
}

/**
 * The models a device can be changed to: those of its own kind (its id says what it is, and
 * programs know it by the id) and the plain device, in the order of the profile list. A plain
 * device can become anything but a PLC or I/O module, which talks Modbus.
 */
export function modelChoices(profiles: readonly ProfileInfo[], device: DeviceConfig): ProfileInfo[] {
  const plain = (kind: ProfileInfo["kind"]) => kind === "generic";
  const fits = (p: ProfileInfo) => p.kind === device.kind || (p.kind !== "io" && device.kind !== "io" && (plain(p.kind) || plain(device.kind)));
  return profiles.filter((p) => fits(p) && (p.id === "welder-sim") === (device.profile === "welder-sim"));
}

/**
 * The sizes a simulated robot can play instead of its own: the simulated profiles of the
 * same robot (Delta X S D400, D600, D800). Empty for a device that is not simulated or a
 * robot that comes in one size: a simulator plays one model, only its size can change.
 */
export function simulatorSizes(profiles: readonly ProfileInfo[], device: DeviceConfig): ProfileInfo[] {
  if (device.link.type !== "simulated") return [];
  const simulated = profiles.filter((p) => p.simulated);
  const pick = modelPicks(simulated).find((c) => c.sizes.some((s) => s.id === device.profile));
  if (!pick || pick.sizes.length < 2) return [];
  return pick.sizes.map((s) => simulated.find((p) => p.id === s.id) as ProfileInfo);
}

/**
 * The device as another model. What was set for the old model (a tighter workspace, a safe
 * Z, the tool) is dropped, as the core does; a name or a serial speed that was the old
 * model's own becomes the new model's.
 */
export function asModel(device: DeviceConfig, from: ProfileInfo | undefined, to: ProfileInfo): DeviceConfig {
  const link = device.link;
  const keepsBaud = link.type === "serial" && from !== undefined && link.baud !== from.baud;
  return {
    ...device,
    name: from !== undefined && device.name === from.name ? to.name : device.name,
    profile: to.id,
    kind: to.kind,
    // A simulator plays the model it is: it becomes a simulator of the new one.
    link: link.type === "serial" && !keepsBaud ? { ...link, baud: to.baud } : link.type === "simulated" ? { ...link, model: to.id } : link,
    options: { workspace: null, safeZ: null, endEffector: "none", ...(device.options.signals ? { signals: device.options.signals } : {}) },
  };
}
