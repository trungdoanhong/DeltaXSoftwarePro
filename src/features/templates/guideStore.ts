// Which step of the cell guide is open. Kept between runs of the app: setting up a cell
// takes longer than one sitting. Each project has its own. OWNER: ui-templates.
import { create } from "zustand";
import { useApp } from "../../store/app";
import { openPanel } from "../../workspace/panels";

const KEY = "deltax.cellGuide.step";

/** Steps of guide/packing-cartons.md that the wizard opens. */
export const GUIDE_STEP = { signals: 2, connect: 5 } as const;

const projectNow = () => useApp.getState().project?.path ?? "";

function stored(project: string): number {
  try {
    const step = Number(globalThis.localStorage?.getItem(`${KEY}:${project}`));
    return Number.isInteger(step) && step > 0 ? step : 0;
  } catch {
    return 0;
  }
}

const useSteps = create<Record<string, number>>(() => ({}));

/** The open step of the open project. */
export function useGuideStep(): number {
  const project = useApp((s) => s.project?.path ?? "");
  return useSteps((s) => s[project]) ?? stored(project);
}

/** `project`: its folder, when the store may not have it yet (it was just made). */
export function setGuideStep(step: number, project = projectNow()) {
  useSteps.setState({ [project]: step });
  try {
    globalThis.localStorage?.setItem(`${KEY}:${project}`, String(step));
  } catch {
    /* no storage: the step lasts until the app closes */
  }
}

export function openCellGuide(step: number, project?: string) {
  setGuideStep(step, project);
  openPanel("cell-guide");
}
