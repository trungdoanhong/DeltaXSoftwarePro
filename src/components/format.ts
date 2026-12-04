// Small pure formatters shared by the start screen, the control panel and the console.
// OWNER: ui-core.
import type { ApiError, LinkConfig } from "../api/types";

type Translate = (key: string, vars?: Record<string, string | number>) => string;

/** A coordinate with fixed decimals; never "-0.00". */
export function formatCoord(value: number, decimals = 2): string {
  const text = value.toFixed(decimals);
  return Number(text) === 0 ? (0).toFixed(decimals) : text;
}

/** A number as the user would type it: up to `decimals`, no trailing zeros. */
export function formatPlain(value: number, decimals = 3): string {
  const factor = 10 ** decimals;
  const rounded = Math.round(value * factor) / factor;
  return String(Object.is(rounded, -0) ? 0 : rounded);
}

/** Read what the user typed. Accepts a comma as the decimal mark. Null when not a number. */
export function parseNumber(text: string): number | null {
  const cleaned = text.trim().replace(",", ".");
  if (!cleaned || !/^[+-]?(\d+\.?\d*|\.\d+)$/.test(cleaned)) return null;
  const value = Number(cleaned);
  return Number.isFinite(value) ? value : null;
}

export function inRange(value: number | null, min?: number, max?: number): boolean {
  if (value == null) return false;
  if (min != null && value < min) return false;
  if (max != null && value > max) return false;
  return true;
}

const pad = (n: number, width = 2) => String(n).padStart(width, "0");

/** Local wall-clock time of a log line: 14:03:27.482 */
export function formatTime(ts: number, withMs = true): string {
  const d = new Date(ts);
  const base = `${pad(d.getHours())}:${pad(d.getMinutes())}:${pad(d.getSeconds())}`;
  return withMs ? `${base}.${pad(d.getMilliseconds(), 3)}` : base;
}

/** "/dev/cu.usbserial-1420" → "cu.usbserial-1420"; "COM3" stays "COM3". */
export function shortPort(name: string): string {
  const slash = name.lastIndexOf("/");
  return slash >= 0 ? name.slice(slash + 1) : name;
}

/** Where a device is reached, in a few words. */
export function describeLink(link: LinkConfig, t: Translate): string {
  if (link.type === "serial") return shortPort(link.port);
  if (link.type === "tcp") return `${link.host}:${link.port}`;
  return t("common.simulated");
}

/** The saved serial port an error says is not plugged in (the core's wording, pinned by a
 *  test in `crates/deltax-link/src/serial.rs`), or null for any other error. */
export function missingPort(error: ApiError): string | null {
  if (error.code !== "notFound") return null;
  return /^serial port (.+?) was not found/.exec(error.message)?.[1] ?? null;
}

/** The plain-language text of an error code, falling back to the core's message. */
export function errorText(error: ApiError, t: Translate): string {
  const port = missingPort(error);
  if (port) return t("error.portMissing", { port });
  const key = `error.${error.code}`;
  const text = t(key);
  return text === key ? error.message : text;
}
