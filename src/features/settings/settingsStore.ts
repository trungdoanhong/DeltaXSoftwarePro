// Changing settings from the UI: every change is saved at once (`api.setSettings`); there
// is no Save button. Changes made faster than the core answers build on each other instead
// of overwriting one another.
// OWNER: ui-workspace.

import { api } from "../../api";
import type { McpStatus, Settings } from "../../api/types";
import { applyEvents, useApp } from "../../store/app";
import { applyAppearance } from "../../store/eventLoop";
import { ui } from "../../store/ui";

/** The newest settings we asked the core to save and have not seen confirmed yet. */
let draft: Settings | null = null;

/** Apply `change` to the current settings and save. Resolves to true when it was saved. */
export async function patchSettings(change: (current: Settings) => Settings): Promise<boolean> {
  const base = draft ?? useApp.getState().settings;
  if (!base) return false;
  const next = change(base);
  draft = next;
  try {
    const saved = await api.setSettings(next);
    // The core also announces the change; folding the answer in here keeps the UI right
    // even before (or without) that event.
    if (draft === next) {
      draft = null;
      applyEvents([{ kind: "settings", settings: saved }]);
      applyAppearance(saved);
    }
    return true;
  } catch (e) {
    if (draft === next) draft = null;
    ui.toastError(e);
    return false;
  }
}

/** Fold the answer of an `mcp*` call into the store (the event may arrive later or not at all). */
export function applyMcpStatus(status: McpStatus) {
  applyEvents([{ kind: "mcpStatus", status }]);
}
