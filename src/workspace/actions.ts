// Action registry for the command palette (Ctrl/Cmd+K) and global shortcuts. Any module can
// register actions at import time; the palette (ui-workspace) lists whatever is registered.
// OWNER: lead (contract).

export interface Action {
  /** Stable id: "device.home", "program.run", "view.settings". */
  id: string;
  /** i18n key of the label. */
  titleKey: string;
  /** i18n key of the group heading ("palette.group.device"). */
  groupKey: string;
  /** Extra search words (not shown). */
  keywords?: string[];
  /** Exact terms used for navigation. */
  aliases?: string[];
  /** Display string such as "⌘K" / "Ctrl+K"; the registering module binds the key itself. */
  shortcut?: string;
  /** Hide the action when this returns false (e.g. no device connected). */
  when?: () => boolean;
  run: () => void | Promise<void>;
}

const actions = new Map<string, Action>();

export function registerAction(action: Action) {
  actions.set(action.id, action);
}

export function unregisterAction(id: string) {
  actions.delete(id);
}

/** Actions currently applicable, in registration order. */
export function listActions(): Action[] {
  return [...actions.values()].filter((a) => !a.when || a.when());
}
