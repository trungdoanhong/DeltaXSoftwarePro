import type { DockviewApi } from "dockview-react";
import { expect, it, vi } from "vitest";
import { registerPanel } from "../../workspace/panels";
import { followTask, taskLayout } from "./taskLayout";

const base = {
  titleKey: "test", icon: () => null, component: () => null,
  defaultPosition: "center" as const, defaultOpen: true,
};
registerPanel({ ...base, id: "control", expandForArm: true, companion: "workspace" });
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
