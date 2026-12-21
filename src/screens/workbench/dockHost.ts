// Handle on the mounted dock for code outside it: the "+ Add panel" menu, palette actions,
// and any module that wants to bring a panel forward.
// OWNER: ui-workspace.

import { create } from "zustand";
import { ui, useUi } from "../../store/ui";
import { setPanelOpener } from "../../workspace/panels";

export interface OpenPanelOptions {
  /** Passed to the panel as `PanelProps.params`. */
  params?: Record<string, unknown>;
  /** Opens a separate instance "<kind>#<instance>" instead of the single shared one. */
  instance?: string;
  /** Where a new one goes, instead of its kind's default area (a plugin's panel says where). */
  position?: "center" | "right" | "bottom";
}

export interface DockHost {
  /** Open the panel (or bring it to the front when it is already open). */
  openPanel(kind: string, options?: OpenPanelOptions): void;
  closePanel(panelId: string): void;
  /** Back to the default arrangement. */
  resetLayout(): void;
}

interface DockState {
  /** Panel kinds currently open, for check marks in menus. */
  active?: string;
  openKinds: string[];
  /** Panel ids currently open ("plugins#labeler"), for the plugins' own panels. */
  openIds: string[];
}

export const useDock = create<DockState>(() => ({ openKinds: [], openIds: [] }));

let host: DockHost | null = null;
/** Requests made while no dock is mounted (e.g. from the start screen) run when one appears. */
let queued: ((h: DockHost) => void)[] = [];

export function setDockHost(next: DockHost | null) {
  host = next;
  if (!next) {
    useDock.setState({ active: undefined, openKinds: [], openIds: [] });
    return;
  }
  const run = queued;
  queued = [];
  run.forEach((fn) => fn(next));
}

function withHost(fn: (h: DockHost) => void) {
  if (host) {
    fn(host);
    return;
  }
  queued.push(fn);
  if (useUi.getState().view !== "workbench") ui.showWorkbench();
}

/** Open a panel from anywhere; switches to the workbench when needed. */
export function openPanel(kind: string, options?: OpenPanelOptions) {
  withHost((h) => h.openPanel(kind, options));
}

export function resetDockLayout() {
  withHost((h) => h.resetLayout());
}

// Other modules open panels through the lead-owned registry, not by importing this file.
setPanelOpener((kind, params, instance, position) => openPanel(kind, params || instance || position ? { params, instance, position } : undefined));
