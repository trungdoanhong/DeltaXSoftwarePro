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
  /** How many times the same note came; shown as ×n from 2. */
  count: number;
}

/** Sections of the settings dialog. */
/** The pages of Settings, in order: the dialog, the command palette and a test read this list. */
export const SETTINGS_SECTIONS = ["general", "safety", "access", "ai", "line", "about"] as const;
export type SettingsSection = (typeof SETTINGS_SECTIONS)[number];

export interface ControlRequest {
  device: DeviceId;
  project: string | undefined;
  destination: "points" | "recovery";
}

export interface UiState {
  controlRequest: ControlRequest | null;
  /** `operator`: the locked screen for the people who run the cell. */
  view: "start" | "workbench" | "operator";
  activeDevice: DeviceId | null;
  activeProgram: ProgramId | null;
  settingsOpen: boolean;
  settingsSection: SettingsSection;
  paletteOpen: boolean;
  /** The Add device dialog of the workbench (also opened from New project). */
  addDeviceOpen: boolean;
  /** The arms jogged in their tool's frame (the Control panel's switch; the 3D view draws the
   *  axes the jog buttons go along). Not listed: the robot's frame. */
  toolFrameJog: Partial<Record<DeviceId, boolean>>;
  toasts: Toast[];
}

export const useUi = create<UiState>(() => ({
  view: "start",
  controlRequest: null,
  activeDevice: null,
  activeProgram: null,
  settingsOpen: false,
  settingsSection: "general",
  paletteOpen: false,
  addDeviceOpen: false,
  toolFrameJog: {},
  toasts: [],
}));

let nextToast = 1;

/**
 * How long a note stays. An error stays longer, but goes too: a lasting problem (a fault, a
 * stopped program) has its own place on screen, and a pile of old notes covers the buttons.
 */
const TOAST_MS: Record<ToastKind, number> = { info: 5000, success: 5000, warning: 8000, error: 10000 };
const timers = new Map<number, ReturnType<typeof setTimeout>>();

function closeLater(id: number, kind: ToastKind) {
  clearTimeout(timers.get(id));
  timers.set(
    id,
    setTimeout(() => ui.dismissToast(id), TOAST_MS[kind]),
  );
}

export const ui = {
  requestControl: (request: ControlRequest) => useUi.setState({ controlRequest: request }),
  finishControlRequest: (request: ControlRequest) => {
    if (useUi.getState().controlRequest === request) useUi.setState({ controlRequest: null });
  },
  showStart: () => useUi.setState({ view: "start", controlRequest: null }),
  /** Open the workbench, optionally selecting a device. */
  showWorkbench: (device?: DeviceId) =>
    useUi.setState((s) => ({ view: "workbench", activeDevice: device ?? s.activeDevice })),
  showOperator: () => useUi.setState({ view: "operator", controlRequest: null, paletteOpen: false, settingsOpen: false }),
  /** The workbench with its Add device dialog open. */
  openAddDevice: () => useUi.setState({ view: "workbench", addDeviceOpen: true }),
  closeAddDevice: () => useUi.setState({ addDeviceOpen: false }),
  setActiveDevice: (device: DeviceId | null) => useUi.setState({ activeDevice: device, controlRequest: null }),
  setActiveProgram: (program: ProgramId | null) => useUi.setState({ activeProgram: program }),
  setToolFrameJog: (device: DeviceId, on: boolean) =>
    useUi.setState((s) => ({ toolFrameJog: { ...s.toolFrameJog, [device]: on } })),

  openSettings: (section: SettingsSection = "general") =>
    useUi.setState({ settingsOpen: true, settingsSection: section }),
  closeSettings: () => useUi.setState({ settingsOpen: false }),
  openPalette: () => useUi.setState({ paletteOpen: true }),
  closePalette: () => useUi.setState({ paletteOpen: false }),
  togglePalette: () => useUi.setState((s) => ({ paletteOpen: !s.paletteOpen })),

  toast(kind: ToastKind, text: string, detail?: string): number {
    // The same note again (a button pressed twice): count it on the one that shows.
    const same = useUi.getState().toasts.find((x) => x.kind === kind && x.text === text && x.detail === detail);
    if (same) {
      useUi.setState((s) => ({ toasts: s.toasts.map((x) => (x.id === same.id ? { ...x, count: x.count + 1 } : x)) }));
      closeLater(same.id, kind);
      return same.id;
    }
    const id = nextToast++;
    useUi.setState((s) => {
      const toasts = [...s.toasts, { id, kind, text, detail, count: 1 }];
      for (const gone of toasts.slice(0, -5)) clearTimeout(timers.get(gone.id));
      return { toasts: toasts.slice(-5) };
    });
    closeLater(id, kind);
    return id;
  },
  /** Keep a note while the pointer or focus is on it; `false` lets it go again. */
  holdToast(id: number, held: boolean) {
    const toast = useUi.getState().toasts.find((x) => x.id === id);
    if (!toast) return;
    if (held) {
      clearTimeout(timers.get(id));
      timers.delete(id);
    } else closeLater(id, toast.kind);
  },
  /** Show a rejected API call: localized by error code, the core's message as detail. */
  toastError(e: unknown): number {
    // The operator called the connection off themselves: nothing to report.
    if (isDeclined(e)) return 0;
    const error = toApiError(e);
    const text = errorText(error, t);
    return ui.toast("error", text, text === error.message ? undefined : error.message);
  },
  dismissToast: (id: number) => {
    clearTimeout(timers.get(id));
    timers.delete(id);
    useUi.setState((s) => ({ toasts: s.toasts.filter((x) => x.id !== id) }));
  },
};
