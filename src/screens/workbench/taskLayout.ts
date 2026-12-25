import type { DockviewApi } from "dockview-react";
import { getPanel, listPanels } from "../../workspace/panels";
import { panelKindOf } from "../../workspace/layout";
import { NARROW_QUERY } from "./useNarrow";

export function armPair() {
  const main = listPanels().find(def => def.armSplitPanel);
  return main?.armSplitPanel ? { main: main.id, companion: main.armSplitPanel } : undefined;
}

export function canSplit(dock: DockviewApi, pair: ReturnType<typeof armPair>) {
  if (!pair) return false;
  const main = dock.getPanel(pair.main);
  const other = dock.getPanel(pair.companion);
  return !!main && !!other && main.group !== other.group && other.group.activePanel === other;
}

export function taskLayout(id: string, narrow: boolean, guided = false, arm = false, split = false, beside = false) {
  const def = getPanel(panelKindOf(id));
  if (narrow || (!beside && (def?.expand || (guided && def?.expandGuided)))) return { expand: true };
  if (arm && def?.armSplitPanel) return { expand: !split && !beside };
  return { expand: false, side: def?.companion };
}

/** A panel that stays beside the others is on show in another group than this one. */
function hasBeside(dock: DockviewApi, group: unknown) {
  return listPanels().some((def) => {
    const panel = def.staysBeside ? dock.getPanel(def.id) : undefined;
    return !!panel && panel.group !== group && panel.group.activePanel === panel;
  });
}

// Keep the same panel instances and split sizes through task and viewport changes.
// Only undo a maximize that we initiated. A manual restore wins until the next tab.
export function followTask(dock: DockviewApi, host: HTMLElement, automatic: { current: boolean }, guided = false, arm = false) {
  const narrow = window.matchMedia(NARROW_QUERY);
  let frame = 0;
  // A panel in the default layout can be open behind a maximized group. Only
  // pair it after the operator brings it forward or restores the split.
  const pair = arm ? armPair() : undefined;
  let paired = false;
  // Below the combined minimum widths the grid loses the original split ratios.
  // Remember actual desktop sizes, including any manual divider adjustments.
  let compact = narrow.matches;
  const ratios = new Map<string, { width: number; height: number }>();
  const remember = () => {
    if (compact || narrow.matches || dock.hasMaximizedGroup() || !dock.width || !dock.height) return;
    ratios.clear();
    for (const group of dock.groups) {
      ratios.set(group.id, { width: group.api.width / dock.width, height: group.api.height / dock.height });
    }
  };
  const layout = dock.onDidLayoutChange(remember);
  remember();
  const update = () => {
    const panel = dock.activePanel;
    if (!panel) return;
    if (panel.id === pair?.companion) paired = canSplit(dock, pair);
    const { expand, side } = taskLayout(panel.id, narrow.matches, guided, arm, paired && canSplit(dock, pair), hasBeside(dock, panel.group));
    if (dock.hasMaximizedGroup() && (!panel.api.isMaximized() || (automatic.current && !expand))) {
      dock.exitMaximizedGroup();
    }
    if (compact && !narrow.matches && !dock.hasMaximizedGroup()) {
      // Media changes can precede Dockview's debounced ResizeObserver.
      dock.layout(host.clientWidth, host.clientHeight);
      for (const group of dock.groups) {
        const ratio = ratios.get(group.id);
        if (ratio) group.api.setSize({
          width: Math.round(ratio.width * dock.width),
          height: Math.round(ratio.height * dock.height),
        });
      }
      compact = false;
    }
    if (narrow.matches) compact = true;
    if (expand && !dock.hasMaximizedGroup()) {
      panel.api.maximize();
      automatic.current = true;
    }
    if (!side || dock.hasMaximizedGroup()) return;
    const other = dock.getPanel(side);
    const group = other?.group;
    // Never replace a reference panel or the main tab in a custom arrangement.
    if (!other || !group || group === panel.group || group.activePanel === other) return;
    const visible = group.activePanel?.id;
    if (!visible || !listPanels().some((def) => def.companion === visible)) return;
    group.model.openPanel(other, { skipSetGroupActive: true });
  };
  const schedule = () => {
    cancelAnimationFrame(frame);
    frame = requestAnimationFrame(update);
  };
  const active = dock.onDidActivePanelChange(schedule);
  const resized = dock.onDidMaximizedGroupChange(({ isMaximized }) => {
    if (!narrow.matches && pair && dock.activePanel?.id === pair.main) {
      paired = !isMaximized && canSplit(dock, pair);
    }
    if (!isMaximized) {
      automatic.current = false;
      if (narrow.matches) schedule();
    }
  });
  narrow.addEventListener("change", schedule);
  schedule();
  return () => {
    layout.dispose();
    active.dispose();
    resized.dispose();
    narrow.removeEventListener("change", schedule);
    cancelAnimationFrame(frame);
  };
}
