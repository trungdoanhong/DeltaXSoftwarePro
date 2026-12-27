// STOP: every device and every program, from the top-bar button, the Esc shortcut and the
// palette. Always allowed, never debounced, never asks.
// OWNER: ui-workspace.

import { create } from "zustand";
import { programsHoldCell } from "../../api/motionReadiness";
import { dryView, useDryView } from "../dryview/store";
import { api } from "../../api";
import { t } from "../../i18n";
import { useApp } from "../../store/app";
import { setStopAction } from "../../store/stopAction";
import { ui } from "../../store/ui";

/** Shown on the button and in the palette. */
export const STOP_SHORTCUT = "Esc";

interface StopState {
  /** Calls to `stopAll` that have not answered yet. */
  sending: number;
  /** When STOP was last pressed (ms since epoch); 0 = never. Drives the button flash. */
  lastAt: number;
}

export const useStop = create<StopState>(() => ({ sending: 0, lastAt: 0 }));

function somethingToStop(): boolean {
  const app = useApp.getState();
  return (
    programsHoldCell(app.cell) ||
    Object.values(app.devices).some((d) => d.connection === "connected")
  );
}

export async function stopEverything(): Promise<void> {
  const active = somethingToStop();
  useStop.setState((s) => ({ sending: s.sending + 1, lastAt: Date.now() }));
  try {
    const sent = api.stopAll();
    if (useDryView.getState().shown?.scene?.weld) dryView.close();
    await sent;
    // Say that it went out; stay quiet when nothing was connected or running.
    if (active) ui.toast("info", t("stop.sent"));
  } catch (e) {
    ui.toastError(e);
  } finally {
    useStop.setState((s) => ({ sending: Math.max(0, s.sending - 1) }));
  }
}

setStopAction(() => void stopEverything());
