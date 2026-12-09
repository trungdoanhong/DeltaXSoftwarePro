// Touch mode: bigger controls and the app's own on-screen keyboard. The choice belongs to the
// screen, not to the cell (the app's window and a touch panel paired at the remote door see
// the same settings), so it is kept in this browser only. OWNER: ui-touch.
import { create } from "zustand";
import { parseChoice, touchActive, type TouchChoice } from "./model";

const CHOICE_KEY = "deltax.touch";
/** A screen that can be touched; a mouse beside it does not change that. */
const TOUCH_QUERY = "(any-pointer: coarse)";

function storedChoice(): TouchChoice {
  try {
    return parseChoice(globalThis.localStorage?.getItem(CHOICE_KEY));
  } catch {
    return "auto";
  }
}

function touchScreen(): boolean {
  return globalThis.matchMedia?.(TOUCH_QUERY).matches ?? false;
}

interface TouchState {
  choice: TouchChoice;
  /** The screen can be touched (what "auto" follows). */
  touchScreen: boolean;
  /** Touch mode is on now. */
  active: boolean;
}

const initial = storedChoice();
const initialScreen = touchScreen();

export const useTouch = create<TouchState>(() => ({
  choice: initial,
  touchScreen: initialScreen,
  active: touchActive(initial, initialScreen),
}));

/** Marks the page for the touch-mode sizes in tokens.css. */
function applyToPage(active: boolean) {
  if (typeof document === "undefined") return;
  if (active) document.documentElement.dataset.touch = "";
  else delete document.documentElement.dataset.touch;
}

applyToPage(useTouch.getState().active);
useTouch.subscribe((s) => applyToPage(s.active));
globalThis.matchMedia?.(TOUCH_QUERY).addEventListener?.("change", (e) => {
  useTouch.setState((s) => ({ touchScreen: e.matches, active: touchActive(s.choice, e.matches) }));
});

export const touch = {
  setChoice(choice: TouchChoice) {
    useTouch.setState((s) => ({ choice, active: touchActive(choice, s.touchScreen) }));
    try {
      globalThis.localStorage?.setItem(CHOICE_KEY, choice);
    } catch {
      // Nowhere to keep it: the choice lasts until the window closes.
    }
  },
};
