// The dock: registered panels as movable tabs (dockview). Shows the layout read by
// layoutStore, falls back to the default when a stored layout cannot be used, and reports
// every change so the layout saves itself.
// OWNER: ui-workspace.
import {
  Component,
  createContext,
  useCallback,
  useContext,
  useEffect,
  useRef,
  useState,
  type ErrorInfo,
  type FunctionComponent,
  type ReactNode,
} from "react";
import { deviceInUse } from "../../store/inUse";
import {
  DockviewReact,
  type DockviewApi,
  type DockviewReadyEvent,
  type DockviewTheme,
  type IDockviewHeaderActionsProps,
  type IDockviewPanelHeaderProps,
  type IDockviewPanelProps,
  type IWatermarkPanelProps,
  type SerializedDockview,
} from "dockview-react";
import "dockview-react/dist/styles/dockview.css";
import { IconAlertTriangle, IconLayoutBoardSplit, IconMaximize, IconMinimize, IconX } from "@tabler/icons-react";
import { useT } from "../../i18n";
import { getPanel, listPanels, type PanelDef } from "../../workspace/panels";
import { openPanel, resetDockLayout, setDockHost, useDock, type OpenPanelOptions } from "../../workspace/dockHost";
import { defaultPlan, makePanelId, panelKindOf } from "../../workspace/layout";
import { flushLayoutSave, markDockReset, markLayoutShown, noteDockChange, setLiveDock, useLayout } from "../../workspace/layoutStore";
import { panelTitle } from "../../workspace/panelTitle";
import { deviceList, useApp, useProfile } from "../../store/app";
import { useUi } from "../../store/ui";
import { armPair, canSplit, followTask } from "./taskLayout";
import { useNarrow } from "./useNarrow";
import "./dock.css";

const THEME: DockviewTheme = {
  name: "deltax",
  className: "dockview-theme-deltax",
  colorScheme: undefined,
  gap: 0,
  dndOverlayMounting: "absolute",
  dndPanelOverlay: "group",
  dndTabIndicator: "line",
  tabGroupIndicator: "none",
};

const MIN_WIDTH = 220;
const MIN_HEIGHT = 120;

// ── panel content ──

class PanelBoundary extends Component<{ children: ReactNode; onClose(): void }, { error: Error | null }> {
  state = { error: null as Error | null };
  static getDerivedStateFromError(error: Error) {
    return { error };
  }
  componentDidCatch(error: Error, info: ErrorInfo) {
    console.error("[workbench] a panel stopped working", error, info.componentStack);
  }
  render() {
    if (!this.state.error) return this.props.children;
    return (
      <PanelProblem
        message={this.state.error.message}
        onRetry={() => this.setState({ error: null })}
        onClose={this.props.onClose}
      />
    );
  }
}

function PanelProblem({ message, onRetry, onClose }: { message: string; onRetry?: () => void; onClose(): void }) {
  const t = useT();
  return (
    <div className="wb-panel-problem" role="alert">
      <IconAlertTriangle size={22} aria-hidden />
      <div className="wb-panel-problem-title">{t("dock.crash.title")}</div>
      <div className="wb-panel-problem-detail selectable">{message}</div>
      <div className="row">
        {onRetry && (
          <button type="button" className="btn sm" onClick={onRetry}>
            {t("common.retry")}
          </button>
        )}
        <button type="button" className="btn sm" onClick={onClose}>
          {t("dock.closePanel")}
        </button>
      </div>
    </div>
  );
}

function makePanelComponent(kind: string): FunctionComponent<IDockviewPanelProps> {
  function DockPanel({ api, params }: IDockviewPanelProps) {
    const t = useT();
    const def = getPanel(kind);
    if (!def) return <PanelProblem message={t("dock.missing", { id: kind })} onClose={() => api.close()} />;
    const Panel = def.component;
    return (
      <div className="wb-panel">
        <PanelBoundary onClose={() => api.close()}>
          <Panel panelId={api.id} params={params as Record<string, unknown> | undefined} />
        </PanelBoundary>
      </div>
    );
  }
  DockPanel.displayName = `DockPanel(${kind})`;
  return DockPanel;
}

/** Shared, growing component map: a panel registered later gets its renderer on demand. */
const COMPONENTS: Record<string, FunctionComponent<IDockviewPanelProps>> = {};
function ensureComponent(kind: string) {
  if (!COMPONENTS[kind]) COMPONENTS[kind] = makePanelComponent(kind);
}

// Header actions share the same automatic maximize flag as the layout saver.
// A temporary focus change must not become the project's saved layout.
const ArmFocus = createContext<{ current: boolean } | null>(null);

function PanelShortcut({ containerApi: dock, activePanel, narrow }: IDockviewHeaderActionsProps & { narrow: boolean }) {
  const t = useT();
  const automatic = useContext(ArmFocus);
  const pair = automatic ? armPair() : undefined;
  const main = pair?.main;
  const companion = pair?.companion;
  const id = activePanel?.id;
  const [action, setAction] = useState<"show" | "hide" | "back">();
  useEffect(() => {
    if (!main || !companion || (id !== main && id !== companion)) return;
    const update = () => {
      const stacked = dock.getPanel(main)?.group === dock.getPanel(companion)?.group;
      if (id === main) {
        const split = !narrow && !dock.hasMaximizedGroup() && canSplit(dock, { main, companion });
        setAction(split ? "hide" : "show");
      } else {
        // A narrow window or a custom tab stack shows one panel at a time.
        setAction(narrow || stacked || dock.getPanel(companion)?.api.isMaximized() ? "back" : undefined);
      }
    };
    update();
    const layout = dock.onDidLayoutChange(update);
    const size = dock.onDidMaximizedGroupChange(update);
    return () => { layout.dispose(); size.dispose(); };
  }, [dock, id, main, companion, narrow]);
  if (!pair || !automatic || !activePanel || !action) return null;
  // The list of panels beside it opens the console too; only the way back is worth the room.
  if (narrow && action !== "back") return null;
  if (id !== (action === "back" ? pair.companion : pair.main)) return null;
  const target = getPanel(action === "back" ? pair.main : pair.companion);
  if (!target) return null;
  const hide = action === "hide";
  const Icon = target.icon;
  const name = panelTitle(target);
  const title = t(hide ? "dock.hidePanel" : "dock.showPanel", { name });
  return (
    <button type="button" className="btn ghost sm wb-panel-shortcut" title={title}
      aria-label={title} aria-pressed={hide} onPointerDown={e => e.stopPropagation()}
      onMouseDown={e => e.stopPropagation()} onClick={e => {
        e.stopPropagation();
        if (!hide) { openPanel(target.id); return; }
        // Keep the command draft, log selection and splitter sizes alive.
        activePanel.api.setActive();
        activePanel.api.maximize();
        automatic.current = true;
      }}>
      <Icon size={15} stroke={1.8} />{name}
    </button>
  );
}

function PanelSwitcher(props: IDockviewHeaderActionsProps) {
  const { containerApi, isGroupActive } = props;
  const t = useT();
  const narrow = useNarrow();
  const ids = useDock((s) => s.openIds);
  if (narrow && !isGroupActive) return null;
  return <>
    <PanelShortcut {...props} narrow={narrow} />
    {narrow && <select
      className="select wb-switch"
      aria-label={t("palette.group.panels")}
      value=""
      onChange={(e) => containerApi.getPanel(e.target.value)?.api.setActive()}
    >
      <option value="" disabled>{t("dock.switch")}</option>
      {ids.map((id) => {
        const def = getPanel(panelKindOf(id));
        // `api.getParameters()` is empty until the tab was shown once: a restored layout has it here.
        const title = containerApi.getPanel(id)?.params?.title;
        return <option key={id} value={id}>{typeof title === "string" ? title : def ? panelTitle(def) : id}</option>;
      })}
    </select>}
  </>;
}

function PanelTab({ api, params, containerApi }: IDockviewPanelHeaderProps) {
  const [expanded, setExpanded] = useState(false);
  useEffect(() => {
    const update = () => setExpanded(api.isMaximized());
    const sub = containerApi.onDidMaximizedGroupChange(update);
    update();
    return () => sub.dispose();
  }, [containerApi, api]);
  const SizeIcon = expanded ? IconMinimize : IconMaximize;
  const t = useT();
  const def = getPanel(panelKindOf(api.id));
  const Icon = def?.icon;
  const custom = (params as { title?: unknown } | undefined)?.title;
  const title = typeof custom === "string" && custom ? custom : def ? panelTitle(def) : api.id;
  return (
    <div
      className="wb-tab"
      title={title}
      onMouseDown={(e) => {
        if (e.button === 1) {
          e.preventDefault();
          api.close();
        }
      }}
    >
      {Icon && (
        <span className="wb-tab-icon" aria-hidden>
          <Icon size={14} stroke={1.8} />
        </span>
      )}
      <span className="wb-tab-title">{title}</span>
      <button
        type="button"
        className="wb-tab-close wb-tab-size"
        title={t(expanded ? "dock.restore" : "dock.expand")}
        aria-label={t(expanded ? "dock.restore" : "dock.expand")}
        onPointerDown={(e) => e.stopPropagation()}
        onMouseDown={(e) => e.stopPropagation()}
        onClick={(e) => {
          e.stopPropagation();
          if (api.isMaximized()) api.exitMaximized();
          else { api.setActive(); api.maximize(); }
        }}
      >
        <SizeIcon size={13} stroke={1.8} />
      </button>
      <button
        type="button"
        className="wb-tab-close"
        aria-label={t("dock.closePanelNamed", { name: title })}
        title={t("dock.closePanel")}
        onPointerDown={(e) => e.stopPropagation()}
        onMouseDown={(e) => e.stopPropagation()}
        onClick={(e) => {
          e.stopPropagation();
          api.close();
        }}
      >
        <IconX size={12} />
      </button>
    </div>
  );
}

/** Shown when every panel is closed: the way back in one click. */
function EmptyDock(_props: IWatermarkPanelProps) {
  const t = useT();
  return (
    <div className="wb-empty">
      <IconLayoutBoardSplit size={28} stroke={1.5} aria-hidden />
      <div className="wb-empty-title">{t("dock.empty.title")}</div>
      <div className="wb-empty-hint">{t("dock.empty.hint")}</div>
      <div className="wb-empty-panels">
        {listPanels().map((def) => {
          const Icon = def.icon;
          return (
            <button key={def.id} type="button" className="btn" onClick={() => openPanel(def.id)}>
              <Icon size={15} stroke={1.8} />
              {panelTitle(def)}
            </button>
          );
        })}
      </div>
      <button type="button" className="btn ghost sm" onClick={resetDockLayout}>
        {t("dock.reset")}
      </button>
    </div>
  );
}

// ── layout operations ──

function kindPosition(panelId: string): PanelDef["defaultPosition"] | undefined {
  return getPanel(panelKindOf(panelId))?.defaultPosition;
}

/**
 * In a narrow window a group's tabs scroll sideways (no drop-down list that hides the open
 * one): bring each group's open tab into its strip.
 */
function revealActiveTabs() {
  for (const tab of document.querySelectorAll<HTMLElement>(".wb-dock .dv-tab.dv-active-tab")) {
    const strip = tab.parentElement;
    if (!strip || strip.scrollWidth <= strip.clientWidth) continue;
    const left = tab.offsetLeft - strip.offsetLeft;
    if (left < strip.scrollLeft) strip.scrollLeft = left;
    else if (left + tab.offsetWidth > strip.scrollLeft + strip.clientWidth) strip.scrollLeft = left + tab.offsetWidth - strip.clientWidth;
  }
}

function clamp(value: number, min: number, max: number) {
  return Math.max(min, Math.min(value, max));
}

function buildDefault(dv: DockviewApi) {
  const plan = defaultPlan(listPanels());
  const width = dv.width || 1000;
  const height = dv.height || 640;
  const base = { minimumWidth: MIN_WIDTH, minimumHeight: MIN_HEIGHT };
  const anchor = plan.center[0];
  plan.center.forEach((id, i) => {
    ensureComponent(id);
    dv.addPanel({ id, component: id, ...base, inactive: i > 0, ...(i > 0 ? { position: { referencePanel: anchor } } : {}) });
  });
  plan.bottom.forEach((id, i) => {
    ensureComponent(id);
    dv.addPanel({
      id,
      component: id,
      ...base,
      inactive: true,
      ...(i === 0
        ? { position: { referencePanel: anchor, direction: "below" as const }, initialHeight: clamp(Math.round(height * 0.24), 120, 220) }
        : { position: { referencePanel: plan.bottom[0] } }),
    });
  });
  plan.right.forEach((id, i) => {
    ensureComponent(id);
    dv.addPanel({
      id,
      component: id,
      ...base,
      inactive: true,
      ...(i === 0
        ? { position: { direction: "right" as const }, initialWidth: clamp(Math.round(width * 0.3), 260, 380) }
        : { position: { referencePanel: plan.right[0] } }),
    });
  });
  const companion = anchor && getPanel(anchor)?.companion;
  if (companion) dv.getPanel(companion)?.api.setActive();
  if (anchor) dv.getPanel(anchor)?.api.setActive();
}

/**
 * Show a stored layout, or the default when there is none or it cannot be restored.
 * Returns what is on screen now: the stored layout, or null for the default.
 */
function showLayout(dv: DockviewApi, stored: SerializedDockview | null): SerializedDockview | null {
  dv.clear();
  if (stored) {
    try {
      const copy = JSON.parse(JSON.stringify(stored)) as SerializedDockview;
      Object.keys(copy.panels).forEach((id) => ensureComponent(panelKindOf(id)));
      dv.fromJSON(copy);
      if (dv.panels.length > 0) return stored;
    } catch (e) {
      console.warn("[workbench] the stored layout could not be restored; using the default", e);
    }
    dv.clear();
  }
  buildDefault(dv);
  return null;
}

/**
 * A group that already works as the side column ("right") or the bottom strip ("bottom"):
 * it lies on that edge, spans most of it, and is not the whole dock. Panels that belong
 * there join it, so adding a panel after rearranging does not squeeze in yet another column.
 */
function edgeGroup(dv: DockviewApi, edge: "right" | "bottom") {
  const boxes = dv.groups.map((group) => ({ group, box: group.element.getBoundingClientRect() }));
  if (boxes.length < 2) return undefined;
  const left = Math.min(...boxes.map((b) => b.box.left));
  const right = Math.max(...boxes.map((b) => b.box.right));
  const top = Math.min(...boxes.map((b) => b.box.top));
  const bottom = Math.max(...boxes.map((b) => b.box.bottom));
  const near = (a: number, b: number) => Math.abs(a - b) <= 2;
  return boxes.find(({ box }) =>
    edge === "right"
      ? near(box.right, right) && !near(box.left, left) && box.height >= (bottom - top) * 0.8
      : near(box.bottom, bottom) && !near(box.top, top) && box.width >= (right - left) * 0.5,
  )?.group;
}

function addPanel(dv: DockviewApi, kind: string, options?: OpenPanelOptions) {
  const def = getPanel(kind);
  if (!def) return;
  const id = makePanelId(kind, options?.instance);
  const existing = dv.getPanel(id);
  if (existing) {
    if (options?.params) existing.api.updateParameters(options.params);
    existing.api.setActive();
    return;
  }
  ensureComponent(kind);
  const base = { id, component: kind, params: options?.params, minimumWidth: MIN_WIDTH, minimumHeight: MIN_HEIGHT };
  if (dv.panels.length === 0) {
    dv.addPanel(base);
    return;
  }
  const place = options?.position ?? def.defaultPosition;
  // Join the panels that share its default area; otherwise use or open that area.
  const sibling = dv.panels.find((p) => kindPosition(p.id) === place);
  if (sibling) {
    dv.addPanel({ ...base, position: { referenceGroup: sibling.group } });
    return;
  }
  const main = dv.panels.find((p) => kindPosition(p.id) === "center") ?? dv.panels[0];
  if (place === "center") {
    dv.addPanel({ ...base, position: { referenceGroup: main.group } });
    return;
  }
  const area = edgeGroup(dv, place);
  if (area) {
    dv.addPanel({ ...base, position: { referenceGroup: area } });
  } else if (place === "right") {
    dv.addPanel({
      ...base,
      position: { direction: "right" },
      initialWidth: clamp(Math.round((dv.width || 1000) * 0.3), 260, 380),
    });
  } else {
    dv.addPanel({
      ...base,
      position: { referencePanel: main.id, direction: "below" },
      initialHeight: clamp(Math.round((dv.height || 640) * 0.34), 140, 320),
    });
  }
}

function syncOpenKinds(dv: DockviewApi) {
  const kinds = [...new Set(dv.panels.map((p) => panelKindOf(p.id)))];
  const ids = dv.panels.map((p) => p.id);
  const { openKinds: prev, openIds: prevIds } = useDock.getState();
  const same = (a: string[], b: string[]) => a.length === b.length && a.every((k, i) => k === b[i]);
  if (same(prev, kinds) && same(prevIds, ids)) return;
  useDock.setState({ openKinds: kinds, openIds: ids });
}

// ── component ──

listPanels().forEach((def) => ensureComponent(def.id));

export function Dock({ guided }: { guided: boolean }) {
  const active = useUi((s) => s.activeDevice);
  const model = useApp(s => deviceInUse(deviceList(s), active)?.config.profile);
  const arm = useProfile(model)?.joints?.length === 6;
  const [dv, setDv] = useState<DockviewApi | null>(null);
  const [shown, setShown] = useState(false);
  const loaded = useLayout((s) => s.loaded);
  const revision = useLayout((s) => s.revision);
  const restoring = useRef(false);
  const automatic = useRef(false);
  const host = useRef<HTMLDivElement>(null);
  /** True once a layout is on screen; before that there is nothing worth saving. */
  const showing = useRef(false);
  /** The dock's size at the last layout report: tells a re-layout from a rearrangement. */
  const size = useRef({ width: 0, height: 0 });

  const onReady = useCallback((e: DockviewReadyEvent) => setDv(e.api), []);

  // Report the live layout and save (debounced) every change the operator makes. Declared
  // before the effect that shows a layout: that one needs the live layout to be readable.
  useEffect(() => {
    if (!dv) return;
    setLiveDock(() => {
      if (!showing.current) return undefined;
      try {
        if (!dv.panels.length) return null;
        const layout = dv.toJSON();
        if (automatic.current && "maximizedNode" in layout.grid) delete layout.grid.maximizedNode;
        return layout;
      } catch {
        return undefined;
      }
    });
    const subs = [
      dv.onDidLayoutChange(() => {
        syncOpenKinds(dv);
        if (restoring.current) return;
        const resized = dv.width !== size.current.width || dv.height !== size.current.height;
        size.current = { width: dv.width, height: dv.height };
        noteDockChange(resized);
      }),
      dv.onDidAddPanel(() => syncOpenKinds(dv)),
      dv.onDidRemovePanel(() => syncOpenKinds(dv)),
      dv.onDidActivePanelChange(() => {
        useDock.setState({ active: dv.activePanel?.id });
        requestAnimationFrame(revealActiveTabs);
      }),
      dv.onDidLayoutChange(() => requestAnimationFrame(revealActiveTabs)),
    ];
    return () => {
      subs.forEach((s) => s.dispose());
      flushLayoutSave();
      setLiveDock(null);
      showing.current = false;
    };
  }, [dv]);

  /** Put a layout on screen (null = the default) and tell the store that nothing changed yet. */
  const show = useCallback((dock: DockviewApi, stored: SerializedDockview | null) => {
    restoring.current = true;
    automatic.current = false;
    let source: SerializedDockview | null = null;
    try {
      source = showLayout(dock, stored);
    } finally {
      restoring.current = false;
    }
    showing.current = true;
    size.current = { width: dock.width, height: dock.height };
    markLayoutShown(source);
    syncOpenKinds(dock);
  }, []);

  // Show the layout that was read: on mount and whenever another project's layout arrives.
  useEffect(() => {
    if (!dv || !loaded) return;
    show(dv, useLayout.getState().dock);
    setShown(true);
  }, [dv, loaded, revision, show]);

  useEffect(() => {
    if (dv && shown && host.current) return followTask(dv, host.current, automatic, guided, arm);
  }, [dv, shown, revision, guided, arm]);

  // Let menus, the palette and other modules open panels once a layout is on screen.
  useEffect(() => {
    if (!dv || !shown) return;
    setDockHost({
      openPanel: (kind, options) => addPanel(dv, kind, options),
      closePanel: (id) => dv.getPanel(id)?.api.close(),
      resetLayout: () => {
        show(dv, null);
        markDockReset();
      },
    });
    return () => setDockHost(null);
  }, [dv, shown, show]);

  return (
    <ArmFocus.Provider value={arm ? automatic : null}>
      <div ref={host} className="wb-dock">
        <DockviewReact
          theme={THEME}
          components={COMPONENTS}
          defaultTabComponent={PanelTab}
          rightHeaderActionsComponent={PanelSwitcher}
          watermarkComponent={EmptyDock}
          onReady={onReady}
          disableFloatingGroups
          // Tabs that do not fit scroll sideways: a drop-down list hid the tab that was open.
          disableTabsOverflowList
          singleTabMode="default"
          scrollbars="native"
        />
      </div>
    </ArmFocus.Provider>
  );
}
