import type { SerializedDockview } from "dockview-react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { api } from "../../api";
import { registerPanel } from "../../workspace/panels";
import { LAYOUT_VERSION } from "./layout";
import {
  flushLayoutSave,
  loadLayout,
  markDockReset,
  markLayoutShown,
  noteDockChange,
  SAVE_DEBOUNCE_MS,
  scheduleLayoutSave,
  setLiveDock,
  setRailCollapsed,
  useLayout,
} from "./layoutStore";

const Nothing = () => null;
for (const id of ["control", "console"]) {
  registerPanel({ id, titleKey: `panel.${id}.title`, icon: Nothing, component: Nothing, defaultPosition: "center", defaultOpen: true });
}

function dock(size = 500): SerializedDockview {
  return {
    grid: {
      root: {
        type: "branch",
        data: [
          { type: "leaf", data: { views: ["control"], activeView: "control", id: "1" }, size },
          { type: "leaf", data: { views: ["console"], activeView: "console", id: "2" }, size: 200 },
        ],
        size: 800,
      },
      width: 800,
      height: 700,
      orientation: "VERTICAL",
    },
    panels: {
      control: { id: "control", contentComponent: "control" },
      console: { id: "console", contentComponent: "console" },
    },
    activeGroup: "1",
  } as unknown as SerializedDockview;
}

let stored: unknown = null;
let saves: unknown[] = [];

beforeEach(async () => {
  vi.useFakeTimers();
  stored = null;
  saves = [];
  vi.spyOn(api, "getLayout").mockImplementation(async () => stored);
  vi.spyOn(api, "setLayout").mockImplementation(async (layout) => {
    saves.push(layout);
    stored = layout;
  });
  vi.spyOn(console, "warn").mockImplementation(() => {});
  setLiveDock(null);
  await loadLayout({ fresh: true });
});

afterEach(() => {
  setLiveDock(null);
  vi.useRealTimers();
  vi.restoreAllMocks();
});

describe("loadLayout", () => {
  it("shows the default when nothing was stored", () => {
    expect(useLayout.getState()).toMatchObject({ loaded: true, railCollapsed: false, dock: null });
  });

  it("restores what was stored and asks the dock to show it", async () => {
    stored = { v: LAYOUT_VERSION, railCollapsed: true, dock: dock() };
    const before = useLayout.getState().revision;
    await loadLayout();
    expect(useLayout.getState()).toMatchObject({ loaded: true, railCollapsed: true, dock: dock() });
    expect(useLayout.getState().revision).toBe(before + 1);
  });

  it("falls back to the default for a corrupt or outdated layout", async () => {
    for (const bad of ["garbage", { v: 99, dock: dock() }, { v: LAYOUT_VERSION, dock: { grid: 1 } }]) {
      stored = bad;
      await loadLayout();
      expect(useLayout.getState().dock).toBeNull();
      expect(useLayout.getState().loaded).toBe(true);
    }
  });

  it("falls back to the default for a panel this build does not have", async () => {
    const withCamera = dock() as unknown as { panels: Record<string, unknown>; grid: { root: { data: { data: { views: string[] } }[] } } };
    withCamera.panels.camera = { id: "camera", contentComponent: "camera" };
    withCamera.grid.root.data[0].data.views.push("camera");
    stored = { v: LAYOUT_VERSION, railCollapsed: false, dock: withCamera };
    await loadLayout();
    expect(useLayout.getState().dock).toBeNull();
  });

  it("falls back to the default when the layout cannot be read", async () => {
    vi.mocked(api.getLayout).mockRejectedValueOnce({ code: "io", message: "disk" });
    await loadLayout();
    expect(useLayout.getState()).toMatchObject({ loaded: true, dock: null });
  });

  it("keeps the panels on screen when the same layout is read again", async () => {
    stored = { v: LAYOUT_VERSION, railCollapsed: false, dock: dock() };
    await loadLayout();
    setLiveDock(() => dock());
    const before = useLayout.getState().revision;
    await loadLayout(); // e.g. the project was renamed
    expect(useLayout.getState().revision).toBe(before);
    stored = { v: LAYOUT_VERSION, railCollapsed: false, dock: dock(300) };
    await loadLayout(); // another project: a different layout
    expect(useLayout.getState().revision).toBe(before + 1);
  });

  it("lets only the latest read win", async () => {
    let releaseFirst: (value: unknown) => void = () => {};
    vi.mocked(api.getLayout).mockImplementationOnce(() => new Promise((resolve) => (releaseFirst = resolve)));
    const first = loadLayout();
    stored = { v: LAYOUT_VERSION, railCollapsed: true, dock: null };
    await loadLayout();
    releaseFirst({ v: LAYOUT_VERSION, railCollapsed: false, dock: dock() });
    await first;
    expect(useLayout.getState()).toMatchObject({ railCollapsed: true, dock: null });
  });
});

describe("saving", () => {
  it("writes one layout a moment after the last change", async () => {
    setLiveDock(() => dock());
    scheduleLayoutSave();
    await vi.advanceTimersByTimeAsync(SAVE_DEBOUNCE_MS - 100);
    scheduleLayoutSave();
    await vi.advanceTimersByTimeAsync(SAVE_DEBOUNCE_MS - 100);
    expect(saves).toEqual([]);
    await vi.advanceTimersByTimeAsync(100);
    expect(saves).toEqual([{ v: LAYOUT_VERSION, railCollapsed: false, dock: dock() }]);
  });

  it("does not write a layout that did not change", async () => {
    setLiveDock(() => dock());
    scheduleLayoutSave();
    await vi.advanceTimersByTimeAsync(SAVE_DEBOUNCE_MS);
    scheduleLayoutSave();
    await vi.advanceTimersByTimeAsync(SAVE_DEBOUNCE_MS);
    expect(saves).toHaveLength(1);
  });

  it("saves the rail choice without losing the stored dock while no dock is on screen", async () => {
    stored = { v: LAYOUT_VERSION, railCollapsed: false, dock: dock() };
    await loadLayout();
    setLiveDock(() => undefined); // mounted, but not showing a layout yet
    setRailCollapsed(true);
    await vi.advanceTimersByTimeAsync(SAVE_DEBOUNCE_MS);
    expect(saves).toEqual([{ v: LAYOUT_VERSION, railCollapsed: true, dock: dock() }]);
  });

  it("saves an empty dock and a reset as “use the default”", async () => {
    stored = { v: LAYOUT_VERSION, railCollapsed: false, dock: dock() };
    await loadLayout();
    setLiveDock(() => null);
    markDockReset();
    await vi.advanceTimersByTimeAsync(SAVE_DEBOUNCE_MS);
    expect(saves).toEqual([{ v: LAYOUT_VERSION, railCollapsed: false, dock: null }]);
  });

  it("flushes a pending change at once, and only a pending one", () => {
    setLiveDock(() => dock());
    flushLayoutSave();
    expect(saves).toEqual([]);
    scheduleLayoutSave();
    flushLayoutSave();
    expect(saves).toHaveLength(1);
  });

  it("drops a pending change when another project's layout is read", async () => {
    setLiveDock(() => dock());
    scheduleLayoutSave();
    stored = { v: LAYOUT_VERSION, railCollapsed: true, dock: null };
    await loadLayout();
    await vi.advanceTimersByTimeAsync(SAVE_DEBOUNCE_MS * 2);
    expect(saves).toEqual([]);
  });

  it("writes nothing while a layout is being read", async () => {
    let release: (value: unknown) => void = () => {};
    vi.mocked(api.getLayout).mockImplementationOnce(() => new Promise((resolve) => (release = resolve)));
    const reading = loadLayout();
    setLiveDock(() => dock());
    scheduleLayoutSave();
    await vi.advanceTimersByTimeAsync(SAVE_DEBOUNCE_MS);
    expect(saves).toEqual([]);
    release(null);
    await reading;
  });

  it("tries again after a failed write", async () => {
    setLiveDock(() => dock());
    vi.mocked(api.setLayout).mockRejectedValueOnce({ code: "io", message: "disk full" });
    scheduleLayoutSave();
    await vi.advanceTimersByTimeAsync(SAVE_DEBOUNCE_MS);
    expect(saves).toEqual([]);
    scheduleLayoutSave();
    await vi.advanceTimersByTimeAsync(SAVE_DEBOUNCE_MS);
    expect(saves).toHaveLength(1);
  });
});

describe("a layout nobody rearranged", () => {
  it("is not written back when the default is put on screen", async () => {
    setLiveDock(() => dock());
    markLayoutShown(null);
    noteDockChange(false); // dockview reports the layout it was just given
    await vi.advanceTimersByTimeAsync(SAVE_DEBOUNCE_MS);
    expect(saves).toEqual([]);
  });

  it("is not written back when a stored layout is put on screen", async () => {
    stored = { v: LAYOUT_VERSION, railCollapsed: false, dock: dock() };
    await loadLayout();
    setLiveDock(() => dock());
    markLayoutShown(dock());
    noteDockChange(false);
    await vi.advanceTimersByTimeAsync(SAVE_DEBOUNCE_MS);
    expect(saves).toEqual([]);
  });

  it("stays “use the default” when only the window size changes", async () => {
    let live = dock();
    setLiveDock(() => live);
    markLayoutShown(null);
    live = dock(420); // laid out again for a smaller window
    noteDockChange(true);
    noteDockChange(false); // the echo of that re-layout
    await vi.advanceTimersByTimeAsync(SAVE_DEBOUNCE_MS);
    expect(saves).toEqual([]);
    setRailCollapsed(true);
    await vi.advanceTimersByTimeAsync(SAVE_DEBOUNCE_MS);
    expect(saves).toEqual([{ v: LAYOUT_VERSION, railCollapsed: true, dock: null }]);
  });

  it("keeps a stored layout as it was stored when only the rail is folded", async () => {
    stored = { v: LAYOUT_VERSION, railCollapsed: false, dock: dock() };
    await loadLayout();
    let live = dock();
    setLiveDock(() => live);
    markLayoutShown(dock());
    live = dock(470); // the dock got wider
    noteDockChange(true);
    setRailCollapsed(true);
    await vi.advanceTimersByTimeAsync(SAVE_DEBOUNCE_MS);
    expect(saves).toEqual([{ v: LAYOUT_VERSION, railCollapsed: true, dock: dock() }]);
  });

  it("is saved as it is on screen once the operator rearranges it", async () => {
    let live = dock();
    setLiveDock(() => live);
    markLayoutShown(null);
    live = dock(300); // a splitter was dragged
    noteDockChange(false);
    await vi.advanceTimersByTimeAsync(SAVE_DEBOUNCE_MS);
    expect(saves).toEqual([{ v: LAYOUT_VERSION, railCollapsed: false, dock: dock(300) }]);
    live = dock(260); // from here on a window resize is saved too
    noteDockChange(true);
    await vi.advanceTimersByTimeAsync(SAVE_DEBOUNCE_MS);
    expect(saves).toHaveLength(2);
  });

  it("goes back to “use the default” after a reset", async () => {
    stored = { v: LAYOUT_VERSION, railCollapsed: false, dock: dock(300) };
    await loadLayout();
    let live = dock(300);
    setLiveDock(() => live);
    markLayoutShown(dock(300));
    live = dock(); // the dock rebuilt the default
    markLayoutShown(null);
    markDockReset();
    noteDockChange(false);
    await vi.advanceTimersByTimeAsync(SAVE_DEBOUNCE_MS);
    expect(saves).toEqual([{ v: LAYOUT_VERSION, railCollapsed: false, dock: null }]);
    expect(useLayout.getState().dock).toBeNull();
  });

  it("keeps the panels on screen when another project also uses the default", async () => {
    setLiveDock(() => dock());
    markLayoutShown(null);
    const before = useLayout.getState().revision;
    await loadLayout(); // another project, nothing stored there either
    expect(useLayout.getState().revision).toBe(before);
    noteDockChange(false);
    await vi.advanceTimersByTimeAsync(SAVE_DEBOUNCE_MS);
    expect(saves).toEqual([]);
  });
});
