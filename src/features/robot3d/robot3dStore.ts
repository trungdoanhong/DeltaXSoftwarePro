// Whether the workspace view shows the robot in 3D instead of from above and from the side.
// OWNER: ui-robot3d.
import { create } from "zustand";

const SHOW_KEY = "deltax.robot3d.show";

function storedShow(): boolean {
  try {
    return globalThis.localStorage?.getItem(SHOW_KEY) === "1";
  } catch {
    return false;
  }
}

export const useRobot3dStore = create<{ show: boolean }>(() => ({ show: storedShow() }));

export const robot3dUi = {
  setShow(show: boolean) {
    useRobot3dStore.setState({ show });
    try {
      globalThis.localStorage?.setItem(SHOW_KEY, show ? "1" : "0");
    } catch {
      // Nowhere to keep it: the choice lasts until the window closes.
    }
  },
};
