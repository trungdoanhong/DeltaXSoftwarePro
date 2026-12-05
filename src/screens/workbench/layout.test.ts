import type { SerializedDockview } from "dockview-react";
import { describe, expect, it } from "vitest";
import {
  defaultPlan,
  EMPTY_LAYOUT,
  isUsableDock,
  LAYOUT_VERSION,
  makePanelId,
  openKinds,
  panelKindOf,
  parseStoredLayout,
  sameLayout,
  serializeLayout,
} from "./layout";

const KNOWN = ["control", "program", "console", "variables"];
const known = (kind: string) => KNOWN.includes(kind);

/** A dock as dockview serialises it: [control | program] over [console]. */
function sampleDock(): SerializedDockview {
  return {
    grid: {
      root: {
        type: "branch",
        data: [
          { type: "leaf", data: { views: ["control", "program"], activeView: "control", id: "1" }, size: 460 },
          { type: "leaf", data: { views: ["console"], activeView: "console", id: "2" }, size: 240 },
        ],
        size: 800,
      },
      width: 800,
      height: 700,
      orientation: "VERTICAL",
    },
    panels: {
      control: { id: "control", contentComponent: "control", title: "control" },
      program: { id: "program", contentComponent: "program", title: "program" },
      console: { id: "console", contentComponent: "console", title: "console" },
    },
    activeGroup: "1",
  } as unknown as SerializedDockview;
}

function edited(change: (dock: any) => void): unknown {
  const dock = JSON.parse(JSON.stringify(sampleDock()));
  change(dock);
  return dock;
}

describe("panel ids", () => {
  it("uses the kind as the id of the single shared instance", () => {
    expect(makePanelId("console")).toBe("console");
    expect(panelKindOf("console")).toBe("console");
  });

  it("puts extra instances behind a #", () => {
    expect(makePanelId("program", "pick-place")).toBe("program#pick-place");
    expect(panelKindOf("program#pick-place")).toBe("program");
    expect(panelKindOf("program#a#b")).toBe("program");
  });
});

describe("isUsableDock", () => {
  it("accepts a dock whose panels are all known and all placed", () => {
    expect(isUsableDock(sampleDock(), known)).toBe(true);
  });

  it("accepts extra instances of a known kind", () => {
    const dock = edited((d) => {
      d.panels["program#b"] = { id: "program#b", contentComponent: "program" };
      d.grid.root.data[0].data.views.push("program#b");
    });
    expect(isUsableDock(dock, known)).toBe(true);
  });

  it("rejects anything that is not a dock", () => {
    for (const junk of [null, undefined, 42, "dock", [], {}, { grid: {}, panels: {} }, { grid: { root: null }, panels: {} }]) {
      expect(isUsableDock(junk, known)).toBe(false);
    }
  });

  it("rejects a dock with a panel this build does not know", () => {
    const dock = edited((d) => {
      d.panels.camera = { id: "camera", contentComponent: "camera" };
      d.grid.root.data[1].data.views.push("camera");
    });
    expect(isUsableDock(dock, known)).toBe(false);
  });

  it("rejects a panel whose component is not its own kind", () => {
    expect(isUsableDock(edited((d) => (d.panels.console.contentComponent = "control")), known)).toBe(false);
    expect(isUsableDock(edited((d) => (d.panels.console.id = "other")), known)).toBe(false);
  });

  it("rejects a group that shows a panel which does not exist", () => {
    expect(isUsableDock(edited((d) => d.grid.root.data[1].data.views.push("ghost")), known)).toBe(false);
  });

  it("rejects a panel that is in no group, or in two", () => {
    expect(isUsableDock(edited((d) => (d.grid.root.data[0].data.views = ["control"])), known)).toBe(false);
    expect(isUsableDock(edited((d) => d.grid.root.data[1].data.views.push("control")), known)).toBe(false);
  });

  it("rejects a broken grid", () => {
    expect(isUsableDock(edited((d) => (d.grid.root.data[1] = { type: "leaf" })), known)).toBe(false);
    expect(isUsableDock(edited((d) => (d.grid.root.data = "oops")), known)).toBe(false);
    expect(isUsableDock(edited((d) => (d.grid.root.type = "spiral")), known)).toBe(false);
    expect(isUsableDock(edited((d) => (d.grid.root.data[1].data.views = [])), known)).toBe(false);
  });

  it("rejects an empty dock and floating or popped-out groups", () => {
    expect(isUsableDock(edited((d) => ((d.panels = {}), (d.grid.root = { type: "branch", data: [] }))), known)).toBe(false);
    expect(isUsableDock(edited((d) => (d.floatingGroups = [{ data: {}, position: {} }])), known)).toBe(false);
    expect(isUsableDock(edited((d) => (d.popoutGroups = [{ data: {} }])), known)).toBe(false);
  });
});

describe("parseStoredLayout", () => {
  it("falls back to the default for nothing, junk or another version", () => {
    for (const raw of [null, undefined, "x", 7, [], {}, { v: 0 }, { v: LAYOUT_VERSION + 1, dock: sampleDock() }]) {
      expect(parseStoredLayout(raw, known)).toEqual(EMPTY_LAYOUT);
    }
  });

  it("returns a valid stored layout as it is", () => {
    const raw = { v: LAYOUT_VERSION, railCollapsed: true, dock: sampleDock() };
    expect(parseStoredLayout(raw, known)).toEqual(raw);
  });

  it("keeps the rail choice but drops a dock that cannot be used", () => {
    const raw = { v: LAYOUT_VERSION, railCollapsed: true, dock: { grid: "broken" } };
    expect(parseStoredLayout(raw, known)).toEqual({ v: LAYOUT_VERSION, railCollapsed: true, dock: null });
  });

  it("drops a dock that names a panel which was removed from the app", () => {
    const raw = { v: LAYOUT_VERSION, railCollapsed: false, dock: sampleDock() };
    expect(parseStoredLayout(raw, (kind) => kind !== "console").dock).toBeNull();
  });

  it("reads anything but `true` as an expanded rail", () => {
    expect(parseStoredLayout({ v: LAYOUT_VERSION, railCollapsed: "yes", dock: null }, known).railCollapsed).toBe(false);
    expect(parseStoredLayout({ v: LAYOUT_VERSION, dock: null }, known).railCollapsed).toBe(false);
  });

  it("never throws, whatever was stored", () => {
    const cyclic: Record<string, unknown> = { v: LAYOUT_VERSION };
    cyclic.dock = cyclic;
    expect(() => parseStoredLayout(cyclic, known)).not.toThrow();
    expect(() =>
      parseStoredLayout({ v: LAYOUT_VERSION, dock: sampleDock() }, () => {
        return false;
      }),
    ).not.toThrow();
  });
});

describe("serializeLayout", () => {
  it("round-trips through parseStoredLayout", () => {
    const stored = serializeLayout(sampleDock(), true);
    expect(stored.v).toBe(LAYOUT_VERSION);
    const again = parseStoredLayout(JSON.parse(JSON.stringify(stored)), known);
    expect(again).toEqual(stored);
    expect(again.dock).toEqual(sampleDock());
  });

  it("saves a missing or empty dock as “use the default”", () => {
    expect(serializeLayout(null, false)).toEqual(EMPTY_LAYOUT);
    const empty = edited((d) => (d.panels = {})) as SerializedDockview;
    expect(serializeLayout(empty, true)).toEqual({ v: LAYOUT_VERSION, railCollapsed: true, dock: null });
  });

  it("copies the dock and leaves out floating and popped-out groups", () => {
    const live = edited((d) => {
      d.floatingGroups = [{ data: {}, position: {} }];
      d.popoutGroups = [{ data: {} }];
    }) as SerializedDockview;
    const stored = serializeLayout(live, false);
    expect(stored.dock).not.toBe(live);
    expect(stored.dock).not.toHaveProperty("floatingGroups");
    expect(stored.dock).not.toHaveProperty("popoutGroups");
    expect(live).toHaveProperty("floatingGroups"); // the live object is untouched
    expect(isUsableDock(stored.dock, known)).toBe(true);
  });
});

describe("closed program tabs", () => {
  it("are stored sorted, once each, and only when there are some", () => {
    expect(serializeLayout(null, false, ["pick", "look", "pick"]).closedPrograms).toEqual(["look", "pick"]);
    expect("closedPrograms" in serializeLayout(sampleDock(), false, [])).toBe(false);
    expect(serializeLayout(null, false)).toEqual(EMPTY_LAYOUT);
  });

  it("come back from what was stored, with or without a dock", () => {
    const stored = serializeLayout(sampleDock(), true, ["pick"]);
    expect(parseStoredLayout(JSON.parse(JSON.stringify(stored)), known)).toEqual(stored);
    const plain = { v: LAYOUT_VERSION, railCollapsed: false, dock: null, closedPrograms: ["look"] };
    expect(parseStoredLayout(plain, known).closedPrograms).toEqual(["look"]);
  });

  it("are dropped when what was stored is not a list of names", () => {
    for (const junk of ["pick", [1, 2], { pick: true }, null]) {
      const raw = { v: LAYOUT_VERSION, railCollapsed: false, dock: null, closedPrograms: junk };
      expect(parseStoredLayout(raw, known)).toEqual(EMPTY_LAYOUT);
    }
  });

  it("make a layout different from the same one without them", () => {
    expect(sameLayout(serializeLayout(sampleDock(), false, ["pick"]), serializeLayout(sampleDock(), false))).toBe(false);
  });
});

describe("sameLayout", () => {
  it("compares by content", () => {
    expect(sameLayout(serializeLayout(sampleDock(), false), serializeLayout(sampleDock(), false))).toBe(true);
    expect(sameLayout(serializeLayout(sampleDock(), false), serializeLayout(sampleDock(), true))).toBe(false);
    expect(sameLayout(serializeLayout(sampleDock(), false), null)).toBe(false);
    const moved = edited((d) => (d.grid.root.data[0].size = 300)) as SerializedDockview;
    expect(sameLayout(serializeLayout(sampleDock(), false), serializeLayout(moved, false))).toBe(false);
  });
});

describe("defaultPlan", () => {
  const defs = [
    { id: "control", defaultPosition: "center" as const, defaultOpen: true },
    { id: "program", defaultPosition: "center" as const, defaultOpen: true },
    { id: "console", defaultPosition: "bottom" as const, defaultOpen: true },
    { id: "variables", defaultPosition: "right" as const, defaultOpen: false },
  ];

  it("places the panels that are open by default, in registration order", () => {
    expect(defaultPlan(defs)).toEqual({ center: ["control", "program"], right: [], bottom: ["console"] });
  });

  it("includes side panels that are open by default", () => {
    const all = defs.map((d) => ({ ...d, defaultOpen: true }));
    expect(defaultPlan(all)).toEqual({ center: ["control", "program"], right: ["variables"], bottom: ["console"] });
  });

  it("never leaves the middle empty", () => {
    const sides = defs.filter((d) => d.defaultPosition !== "center").map((d) => ({ ...d, defaultOpen: true }));
    expect(defaultPlan(sides)).toEqual({ center: ["variables"], right: [], bottom: ["console"] });
    const closed = defs.map((d) => ({ ...d, defaultOpen: false }));
    expect(defaultPlan(closed)).toEqual({ center: ["control"], right: [], bottom: [] });
    expect(defaultPlan([])).toEqual({ center: [], right: [], bottom: [] });
  });
});

describe("openKinds", () => {
  it("lists each open kind once", () => {
    expect(openKinds(null)).toEqual([]);
    expect(openKinds(sampleDock())).toEqual(["control", "program", "console"]);
    const twice = edited((d) => (d.panels["program#b"] = { id: "program#b", contentComponent: "program" })) as SerializedDockview;
    expect(openKinds(twice)).toEqual(["control", "program", "console"]);
  });
});
