// Loads and saves the workbench layout of the open project. The layout saves itself: every
// change is written ~500 ms later with `api.setLayout`; there is no Save button.
// OWNER: ui-workspace.

import type { SerializedDockview } from "dockview-react";
import { create } from "zustand";
import { api } from "../../api";
import { getPanel } from "../../workspace/panels";
import { parseStoredLayout, sameLayout, serializeLayout, type StoredLayout } from "./layout";

export const SAVE_DEBOUNCE_MS = 500;

interface LayoutState {
  /** False until the first layout of this session was read. */
  loaded: boolean;
  /** Bumped every time a layout was read and the dock should show it. */
  revision: number;
  railCollapsed: boolean;
  /** The dock layout as it was read (null = default). The live layout is inside dockview. */
  dock: SerializedDockview | null;
  /** Programs whose tab is closed (they stay in the project). */
  closedPrograms: string[];
}

export const useLayout = create<LayoutState>(() => ({
  loaded: false,
  revision: 0,
  railCollapsed: false,
  dock: null,
  closedPrograms: [],
}));

const isKnownKind = (kind: string) => getPanel(kind) !== undefined;

/**
 * Reads the live dock layout; set by the mounted dock. `undefined` = the dock is not showing
 * a layout yet (nothing to save), `null` = every panel is closed (saves as "default").
 */
let liveDock: (() => SerializedDockview | null | undefined) | null = null;
let lastSaved: StoredLayout | null = null;
/**
 * Set while the dock still shows a layout exactly as it was applied (read from the project,
 * the default, or after "Reset layout"). `shown` is what the dock reported right after,
 * `source` is what belongs in the project for it (null = "use the default"). An untouched
 * layout is never written back as a snapshot: opening a project writes nothing, and a
 * project whose panels were never rearranged keeps following the default layout.
 */
let untouched: { shown: string; source: SerializedDockview | null } | null = null;
let timer: ReturnType<typeof setTimeout> | null = null;
let loadSeq = 0;
/** Reads in flight: while one runs, nothing is saved (it could land in the wrong project). */
let loading = 0;
let saveFailed = false;

export function setLiveDock(source: (() => SerializedDockview | null | undefined) | null) {
  liveDock = source;
  if (!source) untouched = null;
}

/** The dock just applied a layout: `source` is what was applied (null = the default). */
export function markLayoutShown(source: SerializedDockview | null) {
  const live = liveDock?.();
  untouched = live === undefined ? null : { shown: JSON.stringify(live), source };
}

/**
 * The dock reports that its layout changed. `resized` = the dock itself got another size
 * since the last report (window resized, rail folded, fault banner shown): the same
 * arrangement, laid out again.
 */
export function noteDockChange(resized: boolean) {
  if (untouched) {
    const live = liveDock?.();
    if (live === undefined) return;
    const now = JSON.stringify(live);
    if (now === untouched.shown) return; // an echo of applying the layout
    if (resized) {
      untouched.shown = now;
      return;
    }
    untouched = null; // the operator rearranged something: from here on the live layout counts
  }
  scheduleLayoutSave();
}

function currentLayout(): StoredLayout {
  const state = useLayout.getState();
  const live = liveDock?.();
  // Without a dock on screen, keep what was stored: never overwrite it with "nothing".
  if (live === undefined) {
    return serializeLayout(lastSaved?.dock ?? state.dock, state.railCollapsed, state.closedPrograms);
  }
  return serializeLayout(untouched ? untouched.source : live, state.railCollapsed, state.closedPrograms);
}

function cancelPendingSave() {
  if (timer != null) {
    clearTimeout(timer);
    timer = null;
  }
}

function saveNow() {
  timer = null;
  if (!useLayout.getState().loaded || loading > 0) return;
  const next = currentLayout();
  if (sameLayout(next, lastSaved)) return;
  lastSaved = next;
  api.setLayout(next).then(
    () => {
      saveFailed = false;
    },
    (e) => {
      // A layout that cannot be saved must not interrupt work: say it once in the log.
      if (!saveFailed) console.warn("[workbench] the layout could not be saved", e);
      saveFailed = true;
      lastSaved = null;
    },
  );
}

/** Save soon; repeated calls within the debounce window collapse into one write. */
export function scheduleLayoutSave() {
  cancelPendingSave();
  timer = setTimeout(saveNow, SAVE_DEBOUNCE_MS);
}

/** Write a pending change right away (before the project changes or the workbench closes). */
export function flushLayoutSave() {
  if (timer == null) return;
  cancelPendingSave();
  saveNow();
}

/**
 * Read the open project's layout. Pending changes of the previous project are dropped
 * unless they were flushed first: after a project switch they would be saved into the
 * wrong project.
 *
 * `fresh` is for a workbench that just appeared: its dock waits for this read instead of
 * first showing what an earlier visit left in memory.
 */
export async function loadLayout(options?: { fresh?: boolean }): Promise<void> {
  cancelPendingSave();
  if (options?.fresh) {
    untouched = null;
    useLayout.setState({ loaded: false });
  }
  const seq = ++loadSeq;
  let raw: unknown = null;
  loading++;
  try {
    raw = await api.getLayout();
  } catch (e) {
    console.warn("[workbench] the layout could not be read; using the default", e);
  } finally {
    loading--;
  }
  if (seq !== loadSeq) return;
  const parsed = parseStoredLayout(raw, isKnownKind);
  const before = useLayout.getState();
  const live = liveDock?.();
  if (before.loaded && live && sameLayout(parsed, currentLayout())) {
    // Exactly this layout is on screen already (the project was renamed or moved):
    // keep the panels as they are instead of building them again.
    lastSaved = parsed;
    useLayout.setState({ dock: parsed.dock, closedPrograms: parsed.closedPrograms ?? [] });
    return;
  }
  lastSaved = parsed;
  untouched = null; // the dock shows the layout next and marks it itself
  useLayout.setState((s) => ({
    loaded: true,
    revision: s.revision + 1,
    railCollapsed: parsed.railCollapsed,
    dock: parsed.dock,
    closedPrograms: parsed.closedPrograms ?? [],
  }));
}

/** Take a program's tab out of the tab row; the program stays in the project. */
export function closeProgramTab(id: string) {
  const closed = useLayout.getState().closedPrograms;
  if (closed.includes(id)) return;
  useLayout.setState({ closedPrograms: [...closed, id] });
  scheduleLayoutSave();
}

/** Put a program's tab back in the tab row. */
export function openProgramTab(id: string) {
  const closed = useLayout.getState().closedPrograms;
  if (!closed.includes(id)) return;
  useLayout.setState({ closedPrograms: closed.filter((c) => c !== id) });
  scheduleLayoutSave();
}

export function setRailCollapsed(collapsed: boolean) {
  if (useLayout.getState().railCollapsed === collapsed) return;
  useLayout.setState({ railCollapsed: collapsed });
  scheduleLayoutSave();
}

/**
 * The dock was reset to the default (the dock calls `markLayoutShown(null)` first): store
 * "use the default" instead of a snapshot of it.
 */
export function markDockReset() {
  useLayout.setState({ dock: null });
  scheduleLayoutSave();
}
