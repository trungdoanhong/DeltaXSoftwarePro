import type { DockviewApi } from "dockview-react";
import { expect, it, vi } from "vitest";
import { registerPanel } from "../../workspace/panels";
import { followTask, taskLayout } from "./taskLayout";

const base = {
  titleKey: "test", icon: () => null, component: () => null,
  defaultPosition: "center" as const, defaultOpen: true,
};
registerPanel({ ...base, id: "control", armSplitPanel: "console", companion: "workspace" });
registerPanel({ ...base, id: "program", companion: "variables" });
registerPanel({ ...base, id: "workspace", expandGuided: true });
it("expands the scene only while guiding and keeps Control paired", () => {
  expect(taskLayout("control", false, false, true).expand).toBe(true);
  expect(taskLayout("workspace", false, true).expand).toBe(true);
  expect(taskLayout("workspace", false).expand).toBe(false);
  expect(taskLayout("control", false, true).side).toBe("workspace");
});
registerPanel({ ...base, id: "vision", expand: true });
registerPanel({ ...base, id: "plugins", expand: true });

it("follows a new panel without hardcoded tab names", () => {
  registerPanel({ ...base, id: "inspect", companion: "results" });
  expect(taskLayout("inspect#part", false).side).toBe("results");
});

it("keeps the editor and control paired with their respective side panel", () => {
  expect(taskLayout("control", false)).toEqual({ expand: false, side: "workspace" });
  expect(taskLayout("program#pick", false)).toEqual({ expand: false, side: "variables" });
  expect(taskLayout("console", false).side).toBeUndefined();
});

it("gives vision and plugin tabs space and makes every panel reachable alone on narrow screens", () => {
  for (const id of ["vision", "plugins", "plugins#com.deltaxrobot.weld"]) expect(taskLayout(id, false).expand).toBe(true);
  for (const id of ["control", "variables", "workspace", "console", "program"]) expect(taskLayout(id, true)).toEqual({ expand: true });
});

it("restores a custom desktop ratio once after compact mode and respects a manual maximize", () => {
  let change = () => {};
  const query = {
    matches: false,
    addEventListener: (_: string, fn: () => void) => { change = fn; },
    removeEventListener: vi.fn(),
  };
  vi.stubGlobal("window", { matchMedia: () => query });
  vi.stubGlobal("requestAnimationFrame", (fn: () => void) => { fn(); return 1; });
  vi.stubGlobal("cancelAnimationFrame", vi.fn());
  let maximized = false;
  const subscribe = () => ({ dispose: vi.fn() });
  const setSize = vi.fn();
  const dock = {
    activePanel: { id: "console", api: { isMaximized: () => maximized, maximize: () => { maximized = true; } } },
    width: 1000, height: 600,
    groups: [{ id: "custom", api: { width: 625, height: 300, setSize } }],
    hasMaximizedGroup: () => maximized,
    exitMaximizedGroup: () => { maximized = false; },
    layout(width: number, height: number) { this.width = width; this.height = height; },
    onDidLayoutChange: subscribe, onDidActivePanelChange: subscribe, onDidMaximizedGroupChange: subscribe,
  };
  const automatic = { current: false };
  const host = { clientWidth: 1200, clientHeight: 800 } as HTMLElement;
  try {
    const dispose = followTask(dock as unknown as DockviewApi, host, automatic);
    query.matches = true;
    dock.width = 342;
    change();
    expect(maximized && automatic.current).toBe(true);
    query.matches = false;
    change();
    expect(maximized).toBe(false);
    expect(setSize).toHaveBeenCalledWith({ width: 750, height: 400 });
    maximized = true;
    automatic.current = false;
    change();
    expect(maximized).toBe(true);
    expect(setSize).toHaveBeenCalledTimes(1);
    dispose();
    expect(query.removeEventListener).toHaveBeenCalledWith("change", change);
  } finally {
    vi.unstubAllGlobals();
  }
});

it("keeps Console beside six-axis Control across repeated focus changes and manual restores", () => {
  const query = { matches: false, addEventListener: vi.fn(), removeEventListener: vi.fn() };
  vi.stubGlobal("window", { matchMedia: () => query });
  vi.stubGlobal("requestAnimationFrame", (fn: () => void) => { fn(); return 1; });
  vi.stubGlobal("cancelAnimationFrame", vi.fn());
  let active = () => {};
  let resized = (_event: { isMaximized: boolean }) => {};
  let maximized: string | undefined;
  const maximize = (id?: string) => {
    maximized = id;
    resized({ isMaximized: !!id });
  };
  const panel = (id: string) => ({
    id, group: { activePanel: undefined as unknown },
    api: { isMaximized: () => maximized === id, maximize: () => maximize(id) },
  });
  const control = panel("control");
  const log = panel("console");
  control.group.activePanel = control;
  log.group.activePanel = log;
  const panels = [control, log];
  const sub = { dispose: vi.fn() };
  const dock = {
    activePanel: control,
    getPanel: (id: string) => panels.find(p => p.id === id),
    hasMaximizedGroup: () => !!maximized,
    exitMaximizedGroup: () => maximize(),
    onDidActivePanelChange: (fn: typeof active) => { active = fn; return sub; },
    onDidMaximizedGroupChange: (fn: typeof resized) => { resized = fn; return sub; },
    onDidLayoutChange: () => sub,
  };
  const select = (next: typeof control) => { dock.activePanel = next; active(); };
  try {
    const dispose = followTask(dock as unknown as DockviewApi, {} as HTMLElement, { current: false }, false, true);
    expect(maximized).toBe("control");
    for (const next of [log, control, log, control]) {
      select(next);
      expect(maximized).toBeUndefined();
    }
    control.api.maximize();
    select(control);
    expect(maximized).toBe("control");
    dock.exitMaximizedGroup();
    select(control);
    expect(maximized).toBeUndefined();
    // A closed console no longer prevents the arm from taking the available space.
    panels.pop();
    select(control);
    expect(maximized).toBe("control");
    dispose();
  } finally {
    vi.unstubAllGlobals();
  }
});

it("keeps a guide in view beside a panel that would take the whole dock", () => {
  const query = { matches: false, addEventListener: vi.fn(), removeEventListener: vi.fn() };
  vi.stubGlobal("window", { matchMedia: () => query });
  vi.stubGlobal("requestAnimationFrame", (fn: () => void) => { fn(); return 1; });
  vi.stubGlobal("cancelAnimationFrame", vi.fn());
  registerPanel({ ...base, id: "guide", staysBeside: true });
  let maximized: string | undefined;
  let active = () => {};
  const group = () => ({ activePanel: undefined as unknown });
  const panel = (id: string, at: ReturnType<typeof group>) => ({
    id, group: at, api: { isMaximized: () => maximized === id, maximize: () => { maximized = id; } },
  });
  const [center, right] = [group(), group()];
  const vision = panel("vision", center);
  const guide = panel("guide", right);
  const workspace = panel("workspace", right);
  center.activePanel = vision;
  right.activePanel = guide;
  const sub = { dispose: vi.fn() };
  const dock = {
    activePanel: vision,
    getPanel: (id: string) => [vision, guide, workspace].find((p) => p.id === id),
    hasMaximizedGroup: () => !!maximized,
    exitMaximizedGroup: () => { maximized = undefined; },
    onDidActivePanelChange: (fn: typeof active) => { active = fn; return sub; },
    onDidMaximizedGroupChange: () => sub,
    onDidLayoutChange: () => sub,
  };
  try {
    const dispose = followTask(dock as unknown as DockviewApi, {} as HTMLElement, { current: false });
    expect(maximized).toBeUndefined();
    // Behind another tab it is not being read: Vision has the room again.
    right.activePanel = workspace;
    active();
    expect(maximized).toBe("vision");
    // Brought forward, it takes its place back, also after a return to Vision.
    right.activePanel = guide;
    dock.activePanel = guide;
    active();
    expect(maximized).toBeUndefined();
    dock.activePanel = vision;
    active();
    expect(maximized).toBeUndefined();
    dispose();
  } finally {
    vi.unstubAllGlobals();
  }
});
