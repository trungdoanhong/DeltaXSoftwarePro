// Pure checks for the device dialogs (network address, port number, device name).
// OWNER: ui-workspace.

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
