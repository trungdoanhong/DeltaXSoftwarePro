// Pure checks behind the settings fields. Nothing is sent to the core until a value passes;
// the reason codes map to `settings.error.<reason>` texts.
// OWNER: ui-workspace.

import type { JogSettings } from "../../api/types";
import { LIMITS } from "./limits";

export type FieldProblem = "notNumber" | "notWhole" | "tooSmall" | "tooLarge" | "duplicate" | "tooMany" | "lastOne";

export type Checked<T> = { ok: true; value: T } | { ok: false; problem: FieldProblem; min?: number; max?: number };

/** Parse what people type: "0.5", "0,5" (decimal comma), surrounding spaces. No thousands separators. */
export function parseDecimal(text: string): number | null {
  const cleaned = text.trim().replace(",", ".");
  if (!/^[+-]?(\d+\.?\d*|\.\d+)$/.test(cleaned)) return null;
  const value = Number(cleaned);
  return Number.isFinite(value) ? value : null;
}

export function checkNumber(text: string, range: { min: number; max: number }, whole = false): Checked<number> {
  const value = parseDecimal(text);
  if (value == null) return { ok: false, problem: "notNumber" };
  if (whole && !Number.isInteger(value)) return { ok: false, problem: "notWhole" };
  if (value < range.min) return { ok: false, problem: "tooSmall", min: range.min, max: range.max };
  if (value > range.max) return { ok: false, problem: "tooLarge", min: range.min, max: range.max };
  return { ok: true, value };
}

/** A range in milliseconds as seconds: time limits are typed in seconds. */
const inSeconds = (range: { min: number; max: number }) => ({ min: range.min / 1000, max: range.max / 1000 });
/** Time limits are typed in seconds and stored in whole milliseconds. */
export const secondsToMs = (seconds: number) => Math.round(seconds * 1000);
export const checkCommandTimeout = (text: string) => checkNumber(text, inSeconds(LIMITS.commandTimeoutMs));
export const checkMotionTimeout = (text: string) => checkNumber(text, inSeconds(LIMITS.motionTimeoutMs));
export const checkFeed = (text: string) => checkNumber(text, LIMITS.feed);
export const checkPort = (text: string) => checkNumber(text, LIMITS.port, true);

/** Round away float noise ("0.1 + 0.2") without changing what was typed. */
function tidy(value: number): number {
  return Math.round(value * 1000) / 1000;
}

/** Add a jog step: sorted, unique, at most `LIMITS.maxSteps`. */
export function addStep(jog: JogSettings, text: string): Checked<JogSettings> {
  const checked = checkNumber(text, LIMITS.step);
  if (!checked.ok) return checked;
  const value = tidy(checked.value);
  if (value < LIMITS.step.min) return { ok: false, problem: "tooSmall", ...LIMITS.step };
  if (jog.steps.includes(value)) return { ok: false, problem: "duplicate" };
  if (jog.steps.length >= LIMITS.maxSteps) return { ok: false, problem: "tooMany", max: LIMITS.maxSteps };
  return { ok: true, value: { ...jog, steps: [...jog.steps, value].sort((a, b) => a - b) } };
}

/** Remove a jog step. The last one stays; a removed default moves to the nearest step. */
export function removeStep(jog: JogSettings, value: number): Checked<JogSettings> {
  if (!jog.steps.includes(value)) return { ok: true, value: jog };
  if (jog.steps.length <= 1) return { ok: false, problem: "lastOne" };
  const steps = jog.steps.filter((s) => s !== value);
  const step =
    jog.step === value || !steps.includes(jog.step)
      ? steps.reduce((best, s) => (Math.abs(s - value) < Math.abs(best - value) ? s : best), steps[0])
      : jog.step;
  return { ok: true, value: { ...jog, steps, step } };
}

/** Short display of a step or feed: no trailing zeros, at most three decimals. */
export function formatNumber(value: number): string {
  return String(tidy(value));
}

/** Milliseconds as a friendly duration for hints: 5000 → "5 s", 1500 → "1.5 s", 250 → "250 ms". */
export function formatDuration(ms: number): string {
  if (ms < 1000) return `${ms} ms`;
  const seconds = ms / 1000;
  if (seconds < 120) return `${tidy(seconds)} s`;
  return `${tidy(seconds / 60)} min`;
}

/** Bullets standing in for a secret; the length is capped so the field stays compact. */
export function maskToken(token: string): string {
  return "•".repeat(Math.min(Math.max(token.length, 8), 28));
}

/** Hide every occurrence of `secret` in `text` (the client configuration contains the token). */
export function maskSecret(text: string, secret: string | null): string {
  if (!secret) return text;
  return text.split(secret).join(maskToken(secret));
}
