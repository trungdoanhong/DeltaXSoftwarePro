// Change one part of the settings from a panel (jog step, console toggles…). The store is
// updated at once so the control feels instant; the core's answer arrives as an event.
// OWNER: ui-core.
import { api } from "../api";
import type { Settings } from "../api/types";
import { useApp } from "../store/app";
import { ui } from "../store/ui";

export function updateSettings(change: (settings: Settings) => Settings) {
  const current = useApp.getState().settings;
  if (!current) return;
  const next = change(current);
  useApp.setState({ settings: next });
  api.setSettings(next).catch((e) => {
    useApp.setState({ settings: current });
    ui.toastError(e);
  });
}
