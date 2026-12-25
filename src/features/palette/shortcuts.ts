// Global keyboard shortcuts of the shell: the palette and settings.
// OWNER: ui-workspace.

import { ui, useUi } from "../../store/ui";
import { isModKey } from "../../components/platform";

export function installGlobalShortcuts(): () => void {
  // Capture phase: Ctrl/Cmd+K and Ctrl/Cmd+, work wherever the focus is, editors included.
  const onModKey = (e: KeyboardEvent) => {
    if (e.isComposing || e.altKey || e.shiftKey || !isModKey(e)) return;
    const key = e.key.toLowerCase();
    // The operator screen is locked: no palette, no settings (its lock button leaves it).
    if (useUi.getState().view === "operator") {
      if (key === "k" || key === ",") {
        e.preventDefault();
        e.stopPropagation();
      }
      return;
    }
    if (key === "k") {
      e.preventDefault();
      e.stopPropagation();
      ui.togglePalette();
    } else if (key === ",") {
      e.preventDefault();
      e.stopPropagation();
      ui.closePalette();
      ui.openSettings();
    }
  };

  window.addEventListener("keydown", onModKey, true);
  return () => window.removeEventListener("keydown", onModKey, true);
}
