// A row of the workbench between the top bar and the panels, for a tool that needs the
// panels while it works. It takes its own height, so it never covers a jog button.
// OWNER: ui-workspace.
import { create } from "zustand";

/** The row's element while the workbench is on screen; a tool renders into it with a portal. */
export const useTaskStrip = create<{ el: HTMLElement | null }>(() => ({ el: null }));

export const setTaskStrip = (el: HTMLElement | null) => useTaskStrip.setState({ el });
