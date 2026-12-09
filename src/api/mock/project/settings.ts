// Settings rules of the mock backend, written the way the core treats its settings file:
// unknown or broken fields fall back to defaults when loading, and a `setSettings` call with
// values the core would refuse is rejected with `invalidArgument`.
// OWNER: ui-workspace.

import { LIMITS } from "../../../features/settings/limits";
import type { Language, Settings, Theme } from "../../types";

export { LIMITS };

const LANGUAGES: Language[] = ["en", "vi"];
const THEMES: Theme[] = ["system", "light", "dark"];

function isObj(x: unknown): x is Record<string, unknown> {
  return typeof x === "object" && x !== null && !Array.isArray(x);
}

function bool(x: unknown, fallback: boolean): boolean {
  return typeof x === "boolean" ? x : fallback;
}

function num(x: unknown, fallback: number, min: number, max: number): number {
  return typeof x === "number" && Number.isFinite(x) && x >= min && x <= max ? x : fallback;
}

function steps(x: unknown, fallback: number[]): number[] {
  if (!Array.isArray(x)) return fallback;
  const ok = x.filter(
    (v): v is number => typeof v === "number" && Number.isFinite(v) && v >= LIMITS.step.min && v <= LIMITS.step.max,
  );
  const unique = [...new Set(ok)].sort((a, b) => a - b).slice(0, LIMITS.maxSteps);
  return unique.length ? unique : fallback;
}

/** Load whatever was stored on top of the defaults; anything unusable keeps its default. */
export function sanitizeSettings(stored: unknown, defaults: Settings): Settings {
  if (!isObj(stored)) return defaults;
  const safety = isObj(stored.safety) ? stored.safety : {};
  const jog = isObj(stored.jog) ? stored.jog : {};
  const con = isObj(stored.console) ? stored.console : {};
  const updates = isObj(stored.updates) ? stored.updates : {};
  const jogSteps = steps(jog.steps, defaults.jog.steps);
  const step = num(jog.step, defaults.jog.step, LIMITS.step.min, LIMITS.step.max);
  return {
    language: LANGUAGES.includes(stored.language as Language) ? (stored.language as Language) : defaults.language,
    theme: THEMES.includes(stored.theme as Theme) ? (stored.theme as Theme) : defaults.theme,
    safety: {
      requireHome: bool(safety.requireHome, defaults.safety.requireHome),
      cautiousMotion: bool(safety.cautiousMotion, defaults.safety.cautiousMotion),
      commandTimeoutMs: num(
        safety.commandTimeoutMs,
        defaults.safety.commandTimeoutMs,
        LIMITS.commandTimeoutMs.min,
        LIMITS.commandTimeoutMs.max,
      ),
      motionTimeoutMs: num(
        safety.motionTimeoutMs,
        defaults.safety.motionTimeoutMs,
        LIMITS.motionTimeoutMs.min,
        LIMITS.motionTimeoutMs.max,
      ),
      autoProbePorts: bool(safety.autoProbePorts, defaults.safety.autoProbePorts),
      limitSpeed: bool(safety.limitSpeed, defaults.safety.limitSpeed),
      speedLimit: num(safety.speedLimit, defaults.safety.speedLimit, LIMITS.feed.min, LIMITS.feed.max),
    },
    jog: {
      steps: jogSteps,
      step: jogSteps.includes(step) ? step : nearest(jogSteps, step),
      feed: num(jog.feed, defaults.jog.feed, LIMITS.feed.min, LIMITS.feed.max),
      holdFeed: num(jog.holdFeed, defaults.jog.holdFeed, LIMITS.feed.min, LIMITS.feed.max),
    },
    console: {
      timestamps: bool(con.timestamps, defaults.console.timestamps),
      showSystem: bool(con.showSystem, defaults.console.showSystem),
    },
    mcp: defaults.mcp,
    line: sanitizeLine(stored.line, defaults.line),
    remote: defaults.remote,
    updates: { autoCheck: bool(updates.autoCheck, defaults.updates.autoCheck) },
    legacyImportOffered: bool(stored.legacyImportOffered, defaults.legacyImportOffered),
    safetyIntroDone: bool(stored.safetyIntroDone, defaults.safetyIntroDone),
    plugins: { developerMode: bool(isObj(stored.plugins) ? stored.plugins.developerMode : undefined, defaults.plugins.developerMode) },
  };
}

function sanitizeLine(stored: unknown, defaults: Settings["line"]): Settings["line"] {
  if (!isObj(stored)) return defaults;
  return {
    plcDoor: bool(stored.plcDoor, defaults.plcDoor),
    plcPort: num(stored.plcPort, defaults.plcPort, 1024, 65535),
    plcOnlyFrom: typeof stored.plcOnlyFrom === "string" && stored.plcOnlyFrom.trim() ? stored.plcOnlyFrom.trim() : null,
  };
}

function nearest(list: number[], value: number): number {
  return list.reduce((best, v) => (Math.abs(v - value) < Math.abs(best - value) ? v : best), list[0]);
}

/** Why the core would refuse these settings, or null when they are acceptable. */
export function settingsProblem(s: Settings): string | null {
  if (!LANGUAGES.includes(s.language)) return `unknown language "${String(s.language)}"`;
  if (!THEMES.includes(s.theme)) return `unknown theme "${String(s.theme)}"`;
  const inRange = (v: number, r: { min: number; max: number }) => Number.isFinite(v) && v >= r.min && v <= r.max;
  if (!inRange(s.safety.commandTimeoutMs, LIMITS.commandTimeoutMs)) {
    return `commandTimeoutMs must be ${LIMITS.commandTimeoutMs.min}..${LIMITS.commandTimeoutMs.max}`;
  }
  if (!inRange(s.safety.motionTimeoutMs, LIMITS.motionTimeoutMs)) {
    return `motionTimeoutMs must be ${LIMITS.motionTimeoutMs.min}..${LIMITS.motionTimeoutMs.max}`;
  }
  if (!inRange(s.jog.feed, LIMITS.feed)) return `jog.feed must be ${LIMITS.feed.min}..${LIMITS.feed.max}`;
  if (!inRange(s.jog.holdFeed, LIMITS.feed)) return `jog.holdFeed must be ${LIMITS.feed.min}..${LIMITS.feed.max}`;
  if (!Array.isArray(s.jog.steps) || s.jog.steps.length === 0) return "jog.steps must not be empty";
  if (s.jog.steps.length > LIMITS.maxSteps) return `jog.steps holds at most ${LIMITS.maxSteps} values`;
  if (s.jog.steps.some((v) => !inRange(v, LIMITS.step))) {
    return `jog.steps values must be ${LIMITS.step.min}..${LIMITS.step.max}`;
  }
  if (!s.jog.steps.includes(s.jog.step)) return "jog.step must be one of jog.steps";
  return null;
}
