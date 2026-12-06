// Global keyboard shortcuts of the shell: the palette, settings and STOP.
// OWNER: ui-workspace.

import { ui, useUi } from "../../store/ui";
import { stopEverything } from "../stop/stop";
import { isDialogOpen } from "../ui/Dialog";
import { isPopoverOpen } from "../ui/Menu";
import { isModKey, isTypingTarget } from "../ui/platform";

/** Something is open that Esc should close instead of stopping the cell. */
function overlayOpen(): boolean {
  const state = useUi.getState();
  if (state.paletteOpen || state.settingsOpen || state.importOpen) return true;
  if (isDialogOpen() || isPopoverOpen()) return true;
  // Overlays of other modules (their own Esc handling closes them). Only roles that are
  // always transient are listed: a permanent list in a panel must not disable STOP.
  return document.querySelector('.modal-backdrop, [aria-modal="true"], [role="dialog"], [role="alertdialog"], [role="menu"]') !== null;
}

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

  // Bubble phase: Esc is STOP only when nothing else wanted it — not while typing in a text
  // field, not while a dialog, menu or the palette is open (there it closes that instead).
  const onEscape = (e: KeyboardEvent) => {
    if (e.key !== "Escape" || e.defaultPrevented || e.isComposing || e.repeat) return;
    if (e.metaKey || e.ctrlKey || e.altKey || e.shiftKey) return;
    if (isTypingTarget(e.target) || overlayOpen()) return;
    e.preventDefault();
    void stopEverything();
  };

  window.addEventListener("keydown", onModKey, true);
  window.addEventListener("keydown", onEscape);
  return () => {
    window.removeEventListener("keydown", onModKey, true);
    window.removeEventListener("keydown", onEscape);
  };
}
