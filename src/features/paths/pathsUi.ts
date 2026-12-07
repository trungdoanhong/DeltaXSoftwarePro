// Which path tool is open, and whether the workspace view draws paths. Global, so the
// Program panel's menu and the palette can open the tools. OWNER: ui-paths.
import { create } from "zustand";

export type PathTool = "tray" | "drawing";

const SHOW_KEY = "deltax.paths.show";

function storedShow(): boolean {
  try {
    return globalThis.localStorage?.getItem(SHOW_KEY) !== "0";
  } catch {
    return true;
  }
}

interface PathsUiState {
  tool: PathTool | null;
  /** The workspace view draws the open program's path and the lists of places. */
  show: boolean;
}

export const usePathsUi = create<PathsUiState>(() => ({ tool: null, show: storedShow() }));

export const pathsUi = {
  open: (tool: PathTool) => usePathsUi.setState({ tool }),
  close: () => usePathsUi.setState({ tool: null }),
  setShow(show: boolean) {
    usePathsUi.setState({ show });
    try {
      globalThis.localStorage?.setItem(SHOW_KEY, show ? "1" : "0");
    } catch {
      // Nowhere to keep it: the choice lasts until the window closes.
    }
  },
};
