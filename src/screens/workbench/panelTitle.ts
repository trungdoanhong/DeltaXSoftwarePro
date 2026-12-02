// Title of a registered panel. A panel names its own title key (`PanelDef.titleKey`); while
// that key has no text yet, the shell shows its own stand-in (`dock.panel.<id>`) instead of
// a raw key in a tab.
// OWNER: ui-workspace.

import { t } from "../../i18n";

interface Titled {
  id: string;
  titleKey: string;
}

const hasText = (key: string) => t(key) !== key;

/** The i18n key to show for this panel: its own when it has text, else the stand-in. */
export function panelTitleKey(def: Titled): string {
  if (hasText(def.titleKey)) return def.titleKey;
  const standIn = `dock.panel.${def.id}`;
  return hasText(standIn) ? standIn : def.titleKey;
}

/** "variables" → "Variables", "tool-offsets" → "Tool offsets". */
export function humanizeId(id: string): string {
  const words = id.replace(/[-_.]+/g, " ").trim();
  return words ? words.charAt(0).toUpperCase() + words.slice(1) : id;
}

/** The title in the current language (call from a component that uses `useT()`). */
export function panelTitle(def: Titled): string {
  const key = panelTitleKey(def);
  return hasText(key) ? t(key) : humanizeId(def.id);
}
