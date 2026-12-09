// The core's GScript reference, fetched once per device profile and shared by the editor's
// hover help and the GScript reference panel. OWNER: ui-program.
import { api } from "../../api";
import type { Language, ReferenceItem } from "../../api/types";

const references = new Map<string, Promise<ReferenceItem[]>>();

/** The language, plus the device commands of `profile` when given. */
export function loadReference(profile: string | null): Promise<ReferenceItem[]> {
  const key = profile ?? "";
  let pending = references.get(key);
  if (!pending) {
    pending = api.gscriptReference(profile ?? undefined);
    references.set(key, pending);
    pending.catch(() => references.delete(key));
  }
  return pending;
}

/** The summary in the app's language (device commands are documented in English only). */
export function summaryIn(item: ReferenceItem, language: Language): string {
  return language === "vi" && item.summaryVi ? item.summaryVi : item.summary;
}

/** The entries with their summary in the app's language. */
export function localized(items: readonly ReferenceItem[], language: Language): ReferenceItem[] {
  return language === "en" ? [...items] : items.map((item) => ({ ...item, summary: summaryIn(item, language) }));
}
