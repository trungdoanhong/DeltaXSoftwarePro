// Whether the workspace view draws the cell around the robot.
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
}

export const useCellStore = create<CellStore>(() => ({ show: storedShow() }));

export const cellUi = {
  setShow(show: boolean) {
    useCellStore.setState({ show });
    try {
      globalThis.localStorage?.setItem(SHOW_KEY, show ? "1" : "0");
    } catch {
      // Nowhere to keep it: the choice lasts until the window closes.
    }
  },
};
