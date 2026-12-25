// Which step of the cell guide is open. Kept between runs of the app: setting up a cell
// takes longer than one sitting. OWNER: ui-templates.
import { create } from "zustand";
import { openPanel } from "../../workspace/panels";

const KEY = "deltax.cellGuide.step";

/** Steps of guide/packing-cartons.md that the wizard opens. */
export const GUIDE_STEP = { signals: 2, connect: 5 } as const;

function stored(): number {
  try {
    const step = Number(globalThis.localStorage?.getItem(KEY));
    return Number.isInteger(step) && step > 0 ? step : 0;
  } catch {
    return 0;
  }
}

export const useCellGuide = create<{ step: number }>(() => ({ step: stored() }));

export function setGuideStep(step: number) {
  useCellGuide.setState({ step });
  try {
    globalThis.localStorage?.setItem(KEY, String(step));
  } catch {
    /* no storage: the step lasts until the app closes */
  }
}

export function openCellGuide(step: number) {
  setGuideStep(step);
  openPanel("cell-guide");
}
