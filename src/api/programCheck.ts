// Does a program wait for a check by a person, and on which real devices? The core decides
// (crates/deltax-gscript/src/check.rs, Engine::check_for_run); this reads the text the same
// way, for the reason shown before Run is pressed. Both are tested with the cases of
// fixtures/gscript/program-check.json.
import type { DeviceId, DeviceInfo } from "./types";

/** `opened`: a line above the guard sets `#Checked = 1` itself. */
export type TextCheck = "none" | "asked" | "opened";

/** The code of a line, without its comment. */
export function code(line: string): string {
  let quoted = false;
  for (let i = 0; i < line.length; i++) {
    if (line[i] === '"') quoted = !quoted;
    else if (line[i] === ";" && !quoted) return line.slice(0, i);
  }
  return line;
}

const GUARD = /^\s*(?:M98\s*P)?assert\s*\(/i;
const CHECKED = /(?:^|[^\w.])#Checked(?:[^\w.]|$)/;
const SET = /(?:^|\bTHEN\b|\bELSE\b)\s*#Checked\s*=\s*([^=\s][^;]*)/gi;

export function textCheck(source: string): TextCheck {
  let opened = false;
  for (const raw of source.split("\n")) {
    const line = code(raw);
    if (GUARD.test(line) && CHECKED.test(line)) return opened ? "opened" : "asked";
    for (const set of line.matchAll(SET)) opened = Number(set[1]) === 1 || set[1].trim().toLowerCase() === "true";
  }
  return "none";
}

/** The devices the text names (`robot1`, `conveyor0`), and whether it runs "the" belt or slider. */
export function namedDevices(source: string): { ids: Set<string>; conveyors: boolean; sliders: boolean } {
  const ids = new Set<string>();
  let conveyors = false;
  let sliders = false;
  for (const raw of source.split("\n")) {
    const line = code(raw);
    for (const word of line.match(/[#\w.]+/g) ?? []) {
      if (/^(?:robot|conveyor|encoder|slider|device|io)\d+$/i.test(word)) ids.add(word.toLowerCase());
    }
    conveyors ||= /\bM31[0-5]\b/i.test(line);
    sliders ||= /\bM32[0-3]\b/i.test(line);
  }
  return { ids, conveyors, sliders };
}

/** The variables the text names, and the points of its MOVE lines. */
export function variablesNamed(source: string): Set<string> {
  const names = new Set<string>();
  for (const raw of source.split("\n")) {
    const line = code(raw);
    for (const m of line.matchAll(/#([A-Za-z_][\w.]*)/g)) names.add(m[1].replace(/\.+$/, ""));
    for (const m of line.matchAll(/\bMOVE(?:TO)?\s+#?([A-Za-z_][\w.]*)/gi)) names.add(m[1].replace(/\.+$/, ""));
  }
  return names;
}

type Known = Pick<DeviceInfo, "config">;

/** The real devices the text moves when it runs on `target`. */
export function realDevices<D extends Known>(source: string, target: DeviceId | null, devices: readonly D[]): D[] {
  const named = namedDevices(source);
  return devices.filter(({ config }) => {
    if (config.link.type === "simulated" || config.kind === "encoder") return false;
    if (config.kind === "conveyor" && named.conveyors) return true;
    if (config.kind === "slider" && named.sliders) return true;
    return config.id === target || named.ids.has(config.id);
  });
}

/** The real devices the program must still be checked on; empty when it may run. */
export function unchecked<D extends Known>(
  source: string,
  target: DeviceId | null,
  checkedOn: readonly DeviceId[] | undefined,
  devices: readonly D[],
): D[] {
  if (textCheck(source) !== "asked") return [];
  return realDevices(source, target, devices).filter((d) => !checkedOn?.includes(d.config.id));
}
