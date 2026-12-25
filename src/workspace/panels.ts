// Panel registry: every dockable panel registers here; the workbench (ui-workspace) hosts
// them and offers them under "+ Add panel" and in the command palette.
// OWNER: lead (contract).

import type { ComponentType } from "react";

export interface PanelProps {
  /** Unique id of this panel instance in the dock. */
  panelId: string;
  /** Free-form parameters the opener passed (e.g. `{ program: "pick-place" }`). */
  params?: Record<string, unknown>;
}

export interface PanelDef {
  /** Stable id, also the layout key: "control", "console", "program", "variables". */
  id: string;
  /** i18n key of the tab title. */
  titleKey: string;
  icon: ComponentType<{ size?: number | string; stroke?: number | string }>;
  component: ComponentType<PanelProps>;
  /** Where it goes in the default layout. */
  defaultPosition: "center" | "right" | "bottom";
  /** Shown when the workbench first opens. */
  defaultOpen: boolean;
  /** Optional presentation and discovery hints. Opening a panel never runs a command. */
  expand?: boolean;
  expandGuided?: boolean;
  /** Read while working in another panel: on a wide screen, that one does not cover it. */
  staysBeside?: boolean;
  /** Six-axis Control starts expanded and can share the dock with this panel. */
  armSplitPanel?: string;
  companion?: string;
  aliases?: string[];
}

const panels = new Map<string, PanelDef>();

export function registerPanel(def: PanelDef) {
  panels.set(def.id, def);
}

export function listPanels(): PanelDef[] {
  return [...panels.values()];
}

export function getPanel(id: string): PanelDef | undefined {
  return panels.get(id);
}

/**
 * How the mounted workbench opens a panel; set by the workbench, used through `openPanel`.
 * With `instance`, a separate tab "<id>#<instance>" instead of the single shared one.
 */
export type PanelOpener = (id: string, params?: Record<string, unknown>, instance?: string, position?: PanelDef["defaultPosition"]) => void;

let opener: PanelOpener | null = null;

/** The workbench host registers itself here once (ui-workspace). */
export function setPanelOpener(next: PanelOpener | null) {
  opener = next;
}

/**
 * Open a panel (or bring it to the front) from any module, e.g. a "Open console" button.
 * Switches to the workbench when needed. Does nothing before a host has registered.
 */
export function openPanel(id: string, params?: Record<string, unknown>, instance?: string, position?: PanelDef["defaultPosition"]) {
  opener?.(id, params, instance, position);
}
