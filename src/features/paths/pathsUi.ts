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
  /** The tray dialog made way for the panels while its corners are taught. */
  aside: boolean;
  /** The workspace view draws the open program's path and the lists of places. */
  show: boolean;
}

export const usePathsUi = create<PathsUiState>(() => ({ tool: null, aside: false, show: storedShow() }));

export const pathsUi = {
  open: (tool: PathTool) => usePathsUi.setState({ tool, aside: false }),
  close: () => usePathsUi.setState({ tool: null, aside: false }),
  setAside: (aside: boolean) => usePathsUi.setState({ aside }),
  setShow(show: boolean) {
    usePathsUi.setState({ show });
    try {
      globalThis.localStorage?.setItem(SHOW_KEY, show ? "1" : "0");
    } catch {
      // Nowhere to keep it: the choice lasts until the window closes.
    }
  },
};
