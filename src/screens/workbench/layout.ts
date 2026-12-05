// Pure helpers for the workbench layout blob stored with `api.setLayout` (opaque to the core).
//
// Stored shape (version 1):
//   { "v": 1, "railCollapsed": false, "dock": <dockview SerializedDockview> | null,
//     "closedPrograms"?: ["pick-place", …] }
//
// `dock: null` means "use the default layout". Anything that cannot be trusted — another
// version, a broken grid, a panel this build does not know — also falls back to the default,
// so a bad layout can never leave the operator with an unusable workbench.
// OWNER: ui-workspace.

import type { SerializedDockview } from "dockview-react";

export const LAYOUT_VERSION = 1;

export interface StoredLayout {
  v: typeof LAYOUT_VERSION;
  railCollapsed: boolean;
  dock: SerializedDockview | null;
  /** Programs whose tab was closed: still in the project, out of the tab row. Absent: none. */
  closedPrograms?: string[];
}

export const EMPTY_LAYOUT: StoredLayout = { v: LAYOUT_VERSION, railCollapsed: false, dock: null };

/** The part of a panel definition the default layout needs. */
export interface PanelPlacement {
  id: string;
  defaultPosition: "center" | "right" | "bottom";
  defaultOpen: boolean;
}

function isObj(x: unknown): x is Record<string, unknown> {
  return typeof x === "object" && x !== null && !Array.isArray(x);
}

function isStringArray(x: unknown): x is string[] {
  return Array.isArray(x) && x.every((s) => typeof s === "string");
}

// ── panel ids ──
// One instance per panel kind uses the kind's id ("console"). Extra instances opened with
// parameters are "<kind>#<key>" ("program#pick-place"); the dockview component is the kind.

export function makePanelId(kind: string, instance?: string): string {
  return instance ? `${kind}#${instance}` : kind;
}

export function panelKindOf(panelId: string): string {
  const hash = panelId.indexOf("#");
  return hash < 0 ? panelId : panelId.slice(0, hash);
}

// ── validation ──

function isDockJson(x: unknown): x is SerializedDockview {
  return isObj(x) && isObj(x.grid) && isObj((x.grid as Record<string, unknown>).root) && isObj(x.panels);
}

/** Panel ids of every group (leaf) in a dockview grid; null when the tree is malformed. */
function leafViews(node: unknown, out: string[][] = []): string[][] | null {
  if (!isObj(node)) return null;
  if (node.type === "leaf") {
    if (!isObj(node.data) || !isStringArray(node.data.views)) return null;
    out.push(node.data.views);
    return out;
  }
  if (node.type === "branch") {
    if (!Array.isArray(node.data)) return null;
    for (const child of node.data) if (!leafViews(child, out)) return null;
    return out;
  }
  return null;
}

/**
 * A stored dock is usable when every panel is of a kind this build knows, every group lists
 * only existing panels (each exactly once), at least one panel is open, and nothing floats
 * or lives in another window (the workbench keeps everything docked).
 */
export function isUsableDock(json: unknown, isKnownKind: (kind: string) => boolean): json is SerializedDockview {
  if (!isDockJson(json)) return false;
  const panels = json.panels as Record<string, unknown>;
  const ids = Object.keys(panels);
  if (ids.length === 0) return false;
  for (const id of ids) {
    const panel = panels[id];
    if (!isObj(panel)) return false;
    if (panel.id !== undefined && panel.id !== id) return false;
    const component = typeof panel.contentComponent === "string" ? panel.contentComponent : panelKindOf(id);
    if (component !== panelKindOf(id) || !isKnownKind(component)) return false;
  }
  const leaves = leafViews(json.grid.root);
  if (!leaves || leaves.length === 0) return false;
  const seen = new Set<string>();
  for (const views of leaves) {
    if (views.length === 0) return false;
    for (const view of views) {
      if (!(view in panels) || seen.has(view)) return false;
      seen.add(view);
    }
  }
  if (seen.size !== ids.length) return false;
  const extra = json as { floatingGroups?: unknown[]; popoutGroups?: unknown[] };
  if ((extra.floatingGroups?.length ?? 0) > 0 || (extra.popoutGroups?.length ?? 0) > 0) return false;
  return true;
}

/** Read the stored blob. Never throws: whatever cannot be used becomes the default. */
export function parseStoredLayout(raw: unknown, isKnownKind: (kind: string) => boolean): StoredLayout {
  if (!isObj(raw) || raw.v !== LAYOUT_VERSION) return EMPTY_LAYOUT;
  return {
    v: LAYOUT_VERSION,
    railCollapsed: raw.railCollapsed === true,
    dock: isUsableDock(raw.dock, isKnownKind) ? raw.dock : null,
    ...closedPart(isStringArray(raw.closedPrograms) ? raw.closedPrograms : []),
  };
}

/** `closedPrograms` as stored: sorted, once each, left out when empty. */
function closedPart(closed: readonly string[]): Pick<StoredLayout, "closedPrograms"> {
  const ids = [...new Set(closed)].sort();
  return ids.length ? { closedPrograms: ids } : {};
}

/** What gets saved: a deep copy without window-specific groups. An empty dock saves as "default". */
export function serializeLayout(
  dock: SerializedDockview | null,
  railCollapsed: boolean,
  closedPrograms: readonly string[] = [],
): StoredLayout {
  if (!dock || !isDockJson(dock) || Object.keys(dock.panels).length === 0) {
    return { v: LAYOUT_VERSION, railCollapsed, dock: null, ...closedPart(closedPrograms) };
  }
  const copy = JSON.parse(JSON.stringify(dock)) as SerializedDockview;
  delete copy.floatingGroups;
  delete copy.popoutGroups;
  return { v: LAYOUT_VERSION, railCollapsed, dock: copy, ...closedPart(closedPrograms) };
}

/** Equal blobs need no write (dockview reports layout changes that change nothing). */
export function sameLayout(a: StoredLayout | null, b: StoredLayout | null): boolean {
  return JSON.stringify(a) === JSON.stringify(b);
}

// ── default layout ──

export interface DefaultPlan {
  /** Tabs of the main group, the first one in front. */
  center: string[];
  /** Tabs of a column on the right. */
  right: string[];
  /** Tabs of a strip under the main group. */
  bottom: string[];
}

/**
 * Where the panels that are open by default go, in registration order. With no "center"
 * panel the first panel of another position takes the middle so the dock is never hollow.
 */
export function defaultPlan(defs: PanelPlacement[]): DefaultPlan {
  const open = defs.filter((d) => d.defaultOpen);
  const plan: DefaultPlan = {
    center: open.filter((d) => d.defaultPosition === "center").map((d) => d.id),
    right: open.filter((d) => d.defaultPosition === "right").map((d) => d.id),
    bottom: open.filter((d) => d.defaultPosition === "bottom").map((d) => d.id),
  };
  if (plan.center.length === 0) {
    const from = plan.right.length ? plan.right : plan.bottom;
    const first = from.shift();
    if (first) plan.center.push(first);
    else if (defs.length) plan.center.push(defs[0].id);
  }
  return plan;
}

/** Kinds that are open in a stored dock (for the "+ Add panel" menu check marks). */
export function openKinds(dock: SerializedDockview | null): string[] {
  if (!dock) return [];
  return [...new Set(Object.keys(dock.panels).map(panelKindOf))];
}
