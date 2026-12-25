// Tiny i18n runtime shared by all UI modules. English is the default and the fallback.
// Dictionaries are split by owner so agents never edit the same file:
//   shared.ts    (lead)         — common words, error codes, state names
//   core.ts      (ui-core)      — start screen, control panel, console
//   program.ts   (ui-program)   — program editor, runtime, variables
//   workspace.ts (ui-workspace) — workbench shell, palette, settings, import, AI control
//   vision.ts    (ui-vision)    — the Vision panel
//   operator.ts  (ui-operator)  — the operator screen and its setup
//   production.ts (ui-production) — the Production panel, its setup, the operator totals
//   line.ts      (ui-line)      — PLC and I/O signals, text devices, the PLC door, buttons
//   paths.ts     (ui-paths)     — tray / pallet, drawing from SVG / DXF, the path in the workspace view
//   cellmap.ts   (ui-cellmap)   — the cell around the robot in the workspace view
//   robot3d.ts   (ui-robot3d)   — the robot drawn in 3D in the workspace view
//   dryview.ts   (ui-dryview)   — a dry run played on the robot in the workspace view
//   access.ts    (ui-access)    — roles, the engineer password, the remote door and pairing
//   templates.ts (ui-templates) — app templates of "New project" and the programs they write
//   plugins.ts   (ui-plugins)   — the Plugins panel, installing a plugin, the frame it runs in
//   touch.ts     (ui-touch)     — touch mode and the app's own on-screen keyboard
//   phone.ts     (ui-phone)     — a phone linked by a plugin moves a robot: why it cannot
// Keys are dotted: "start.title". Vars: t("x", { n: 3 }) with "{n}" in the text.
// Adding a language = one more key in every dictionary + `Language` in the contract.
// OWNER: lead (contract).

import { useApp } from "../store/app";
import type { Language } from "../api/types";
import { packing } from "./packing";
import { guide } from "./guide";
import { elbotAcademy } from "./elbotAcademy";
import { academy } from "./academy";
import { access } from "./access";
import { cellmap } from "./cellmap";
import { core } from "./core";
import { dryview } from "./dryview";
import { line } from "./line";
import { operator } from "./operator";
import { paths } from "./paths";
import { phone } from "./phone";
import { plugins } from "./plugins";
import { production } from "./production";
import { program } from "./program";
import { robot3d } from "./robot3d";
import { shared } from "./shared";
import { templates } from "./templates";
import { touch } from "./touch";
import { vision } from "./vision";
import { workspace } from "./workspace";

export type Dict = Record<string, string>;
export type Dicts = Record<Language, Dict>;

export const dicts: Dicts = {
  en: { ...academy.en, ...elbotAcademy.en, ...guide.en, ...packing.en, ...shared.en, ...core.en, ...program.en, ...workspace.en, ...vision.en, ...operator.en, ...production.en, ...line.en, ...paths.en, ...cellmap.en, ...robot3d.en, ...dryview.en, ...access.en, ...templates.en, ...plugins.en, ...touch.en, ...phone.en },
  vi: { ...academy.vi, ...elbotAcademy.vi, ...guide.vi, ...packing.vi, ...shared.vi, ...core.vi, ...program.vi, ...workspace.vi, ...vision.vi, ...operator.vi, ...production.vi, ...line.vi, ...paths.vi, ...cellmap.vi, ...robot3d.vi, ...dryview.vi, ...access.vi, ...templates.vi, ...plugins.vi, ...touch.vi, ...phone.vi },
};

let current: Language = "en";

export function setLanguage(lang: Language) {
  current = lang;
}

export function getLanguage(): Language {
  return current;
}

export function t(key: string, vars?: Record<string, string | number>): string {
  // A count of one takes the key's ".one" form when it has one ("1 variable", not "1 variables").
  const one = vars && (vars.n === 1 || (vars.n === undefined && vars.count === 1)) ? `${key}.one` : null;
  let s = (one && (dicts[current][one] ?? dicts.en[one])) || (dicts[current][key] ?? dicts.en[key] ?? key);
  if (vars) for (const [k, v] of Object.entries(vars)) s = s.split(`{${k}}`).join(String(v));
  return s;
}

/** Hook: re-renders when the language setting changes. */
export function useT() {
  const lang = useApp((s) => s.settings?.language ?? "en");
  if (lang !== current) current = lang;
  return t;
}

/** Keys present in English but missing in another language (used by a unit test). */
export function missingKeys(lang: Language): string[] {
  return Object.keys(dicts.en).filter((k) => !(k in dicts[lang]));
}
