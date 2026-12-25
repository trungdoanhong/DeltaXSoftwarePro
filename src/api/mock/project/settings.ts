// Settings rules of the mock backend, written the way the core treats its settings file:
// unknown or broken fields fall back to defaults when loading, and a `setSettings` call with
// values the core would refuse is rejected with `invalidArgument`. The limits of the settings
// page are tighter and its own: the core takes what AI or a file edited by hand asks for.
// OWNER: ui-workspace.

import type { Language, Settings, Theme } from "../../types";

/** The ports a door of the app may listen on. */
export const PORT = { min: 1024, max: 65535 };

const LANGUAGES: Language[] = ["en", "vi"];
const THEMES: Theme[] = ["system", "light", "dark"];

function isObj(x: unknown): x is Record<string, unknown> {
  return typeof x === "object" && x !== null && !Array.isArray(x);
}

function bool(x: unknown, fallback: boolean): boolean {
  return typeof x === "boolean" ? x : fallback;
}

const positive = (x: unknown): x is number => typeof x === "number" && Number.isFinite(x) && x > 0;
const whole = (x: unknown): x is number => positive(x) && Number.isInteger(x);

function num(x: unknown, fallback: number, ok: (x: unknown) => x is number = positive): number {
  return ok(x) ? x : fallback;
}

/** Load whatever was stored on top of the defaults; anything unusable keeps its default. */
export function sanitizeSettings(stored: unknown, defaults: Settings): Settings {
  if (!isObj(stored)) return defaults;
  const safety = isObj(stored.safety) ? stored.safety : {};
  const jog = isObj(stored.jog) ? stored.jog : {};
  const con = isObj(stored.console) ? stored.console : {};
  const updates = isObj(stored.updates) ? stored.updates : {};
  return {
    language: LANGUAGES.includes(stored.language as Language) ? (stored.language as Language) : defaults.language,
    theme: THEMES.includes(stored.theme as Theme) ? (stored.theme as Theme) : defaults.theme,
    safety: {
      requireHome: bool(safety.requireHome, defaults.safety.requireHome),
      cautiousMotion: bool(safety.cautiousMotion, defaults.safety.cautiousMotion),
      commandTimeoutMs: num(safety.commandTimeoutMs, defaults.safety.commandTimeoutMs, whole),
      motionTimeoutMs: num(safety.motionTimeoutMs, defaults.safety.motionTimeoutMs, whole),
      autoProbePorts: bool(safety.autoProbePorts, defaults.safety.autoProbePorts),
      limitSpeed: bool(safety.limitSpeed, defaults.safety.limitSpeed),
      speedLimit: num(safety.speedLimit, defaults.safety.speedLimit),
    },
    jog: {
      // One bad step and the whole list is the default again.
      steps: Array.isArray(jog.steps) && jog.steps.length > 0 && jog.steps.every(positive) ? jog.steps : defaults.jog.steps,
      step: num(jog.step, defaults.jog.step),
      feed: num(jog.feed, defaults.jog.feed),
      holdFeed: num(jog.holdFeed, defaults.jog.holdFeed),
    },
    console: {
      timestamps: bool(con.timestamps, defaults.console.timestamps),
      showSystem: bool(con.showSystem, defaults.console.showSystem),
    },
    mcp: defaults.mcp,
    line: sanitizeLine(stored.line, defaults.line),
    remote: defaults.remote,
    updates: { autoCheck: bool(updates.autoCheck, defaults.updates.autoCheck) },
    safetyIntroDone: bool(stored.safetyIntroDone, defaults.safetyIntroDone),
    plugins: { developerMode: bool(isObj(stored.plugins) ? stored.plugins.developerMode : undefined, defaults.plugins.developerMode) },
  };
}

function sanitizeLine(stored: unknown, defaults: Settings["line"]): Settings["line"] {
  if (!isObj(stored)) return defaults;
  return {
    plcDoor: bool(stored.plcDoor, defaults.plcDoor),
    plcPort: num(stored.plcPort, defaults.plcPort, (x): x is number => whole(x) && x >= PORT.min && x <= PORT.max),
    plcOnlyFrom: typeof stored.plcOnlyFrom === "string" && stored.plcOnlyFrom.trim() ? stored.plcOnlyFrom.trim() : null,
  };
}

/** Why the core would refuse these settings, or null when they are acceptable. */
export function settingsProblem(s: Settings): string | null {
  if (!LANGUAGES.includes(s.language)) return `unknown language "${String(s.language)}"`;
  if (!THEMES.includes(s.theme)) return `unknown theme "${String(s.theme)}"`;
  // The rules and words of `validate` in crates/deltax-project/src/settings.rs.
  if (!whole(s.safety.commandTimeoutMs)) return "safety.commandTimeoutMs must be greater than 0";
  if (!whole(s.safety.motionTimeoutMs)) return "safety.motionTimeoutMs must be greater than 0";
  if (!positive(s.safety.speedLimit)) return "safety.speedLimit must be a finite number greater than 0";
  if (!Array.isArray(s.jog.steps) || s.jog.steps.length === 0) return "jog.steps must list at least one step size";
  if (!s.jog.steps.every(positive)) return "jog.steps must be finite numbers greater than 0";
  if (!positive(s.jog.step)) return "jog.step must be a finite number greater than 0";
  if (!positive(s.jog.feed)) return "jog.feed must be a finite number greater than 0";
  if (!positive(s.jog.holdFeed)) return "jog.holdFeed must be a finite number greater than 0";
  return null;
}
