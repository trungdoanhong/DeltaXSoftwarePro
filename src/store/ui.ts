// UI-only state shared by every module: which view is showing, selection, global modals,
// toasts. Use the `ui` actions; never mutate the store directly.
// OWNER: lead (contract).

import { create } from "zustand";
import { isDeclined } from "../api/connectGate";
import { toApiError } from "../api/errors";
import { errorText } from "../components/format";
import type { DeviceId, ProgramId } from "../api/types";
import { t } from "../i18n";

export type ToastKind = "info" | "success" | "warning" | "error";

export interface Toast {
  id: number;
  kind: ToastKind;
  text: string;
  detail?: string;
}

/** Sections of the settings dialog. */
export type SettingsSection = "general" | "safety" | "access" | "ai" | "line" | "about";

export interface UiState {
  /** `operator`: the locked screen for the people who run the cell. */
  view: "start" | "workbench" | "operator";
  activeDevice: DeviceId | null;
  activeProgram: ProgramId | null;
  settingsOpen: boolean;
  settingsSection: SettingsSection;
  paletteOpen: boolean;
  importOpen: boolean;
  toasts: Toast[];
}

export const useUi = create<UiState>(() => ({
  view: "start",
  activeDevice: null,
  activeProgram: null,
  settingsOpen: false,
  settingsSection: "general",
  paletteOpen: false,
  importOpen: false,
  toasts: [],
}));

let nextToast = 1;

export const ui = {
  showStart: () => useUi.setState({ view: "start" }),
  /** Open the workbench, optionally selecting a device. */
  showWorkbench: (device?: DeviceId) =>
    useUi.setState((s) => ({ view: "workbench", activeDevice: device ?? s.activeDevice })),
  showOperator: () => useUi.setState({ view: "operator", paletteOpen: false, settingsOpen: false }),
  setActiveDevice: (device: DeviceId | null) => useUi.setState({ activeDevice: device }),
  setActiveProgram: (program: ProgramId | null) => useUi.setState({ activeProgram: program }),

  openSettings: (section: SettingsSection = "general") =>
    useUi.setState({ settingsOpen: true, settingsSection: section }),
  closeSettings: () => useUi.setState({ settingsOpen: false }),
  openPalette: () => useUi.setState({ paletteOpen: true }),
  closePalette: () => useUi.setState({ paletteOpen: false }),
  togglePalette: () => useUi.setState((s) => ({ paletteOpen: !s.paletteOpen })),
  openImport: () => useUi.setState({ importOpen: true }),
  closeImport: () => useUi.setState({ importOpen: false }),

  toast(kind: ToastKind, text: string, detail?: string): number {
    const id = nextToast++;
    useUi.setState((s) => ({ toasts: [...s.toasts, { id, kind, text, detail }].slice(-5) }));
    if (kind !== "error") setTimeout(() => ui.dismissToast(id), 5000);
    return id;
  },
  /** Show a rejected API call: localized by error code, the core's message as detail. */
  toastError(e: unknown): number {
    // The operator called the connection off themselves: nothing to report.
    if (isDeclined(e)) return 0;
    const error = toApiError(e);
    const text = errorText(error, t);
    return ui.toast("error", text, text === error.message ? undefined : error.message);
  },
  dismissToast: (id: number) =>
    useUi.setState((s) => ({ toasts: s.toasts.filter((x) => x.id !== id) })),
};
