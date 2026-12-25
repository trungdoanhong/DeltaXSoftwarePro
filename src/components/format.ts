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

const PLAIN = /^[+-]?(\d+\.?\d*|\.\d+)$/;
const WITH_EXPONENT = /^[+-]?(\d+\.?\d*|\.\d+)(e[+-]?\d+)?$/i;

/**
 * Read what the user typed: "0.5", "0,5" (decimal comma), spaces around it. Null when it is not
 * one number. `exponent` also takes "1e21", for values the app itself prints that way.
 */
export function parseNumber(text: string, { exponent = false } = {}): number | null {
  const cleaned = text.trim().replace(",", ".");
  if (!(exponent ? WITH_EXPONENT : PLAIN).test(cleaned)) return null;
  const value = Number(cleaned);
  return Number.isFinite(value) ? value : null;
}

export type FieldProblem =
  | "notNumber"
  | "notWhole"
  | "tooSmall"
  | "tooLarge"
  | "atLeast"
  | "atMost"
  | "duplicate"
  | "tooMany"
  | "lastOne";

/** A typed value that may be used, or why not (`settings.error.<problem>`). */
export type Checked<T> = { ok: true; value: T } | { ok: false; problem: FieldProblem; min?: number; max?: number };

/** Read a number field; either end of the range may be open. */
export function checkNumber(text: string, { min, max }: { min?: number; max?: number } = {}, whole = false): Checked<number> {
  const value = parseNumber(text);
  if (value == null) return { ok: false, problem: "notNumber" };
  if (whole && !Number.isInteger(value)) return { ok: false, problem: "notWhole" };
  if (min != null && value < min) return { ok: false, problem: max == null ? "atLeast" : "tooSmall", min, max };
  if (max != null && value > max) return { ok: false, problem: min == null ? "atMost" : "tooLarge", min, max };
  return { ok: true, value };
}

/** Text of a failed check, e.g. "Too small. Enter a number from 200 to 120000." */
export function problemText(t: Translate, problem: Extract<Checked<unknown>, { ok: false }>): string {
  return t(`settings.error.${problem.problem}`, { min: problem.min ?? "", max: problem.max ?? "" });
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
  switch (link.type) {
    case "serial":
      return shortPort(link.port);
    case "tcp":
      return `${link.host}:${link.port}`;
    case "modbusTcp":
      return `${link.host}:${link.port} · ${link.unit}`;
    case "modbusRtu":
      return `${shortPort(link.port)} · ${link.unit}`;
    case "simulated":
      return t("common.simulated");
  }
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
