// Pure checks behind the settings fields. Nothing is sent to the core until a value passes;
// the reason codes map to `settings.error.<reason>` texts.
// OWNER: ui-workspace.

import type { JogSettings } from "../../api/types";
import { checkNumber, type Checked } from "../../components/format";
import { LIMITS } from "./limits";

/** Time limits are typed in seconds and stored in whole milliseconds. */
export const secondsToMs = (seconds: number) => Math.round(seconds * 1000);
/** A range in milliseconds as seconds. */
export const inSeconds = (range: { min: number; max: number }) => ({ min: range.min / 1000, max: range.max / 1000 });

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
