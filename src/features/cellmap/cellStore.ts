// Whether the workspace view draws the cell around the robot, and a sign that the vision
// jobs or calibrations changed (the Vision panel raises it; the view then reads them again).
// OWNER: ui-cellmap.
import { create } from "zustand";

const SHOW_KEY = "deltax.cellmap.show";

function storedShow(): boolean {
  try {
    return globalThis.localStorage?.getItem(SHOW_KEY) !== "0";
  } catch {
    return true;
  }
}

interface CellStore {
  show: boolean;
  /** Goes up whenever the vision jobs or calibrations may have changed. */
  changes: number;
}

export const useCellStore = create<CellStore>(() => ({ show: storedShow(), changes: 0 }));

export const cellUi = {
  setShow(show: boolean) {
    useCellStore.setState({ show });
    try {
      globalThis.localStorage?.setItem(SHOW_KEY, show ? "1" : "0");
    } catch {
      // Nowhere to keep it: the choice lasts until the window closes.
    }
  },
  /** The vision jobs or calibrations changed. */
  visionChanged: () => useCellStore.setState((s) => ({ changes: s.changes + 1 })),
};
