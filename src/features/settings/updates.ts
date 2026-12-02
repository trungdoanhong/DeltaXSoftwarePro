// In-app updates: what the last check found, and installing. The core refuses to install
// while a device is connected or a program runs; `installBlocker` says the same up front so
// the button can explain itself. OWNER: ui-workspace.
import { create } from "zustand";
import { api } from "../../api";
import type { ApiError, DeviceInfo, UpdateCheck, WorkerInfo, WorkerState } from "../../api/types";
import { toApiError } from "../../api/errors";
import { t } from "../../i18n";
import { useApp } from "../../store/app";
import { ui } from "../../store/ui";

interface UpdateState {
  check: UpdateCheck | null;
  checking: boolean;
  installing: boolean;
  error: ApiError | null;
}

export const useUpdate = create<UpdateState>(() => ({
  check: null,
  checking: false,
  installing: false,
  error: null,
}));

/** Ask the core. `announce`: tell the operator (once) when a newer version exists. */
export async function checkForUpdate(announce = false): Promise<void> {
  if (useUpdate.getState().checking) return;
  useUpdate.setState({ checking: true, error: null });
  try {
    const check = await api.checkUpdate();
    useUpdate.setState({ check, checking: false });
    if (announce && check.status === "available") {
      ui.toast("info", t("update.available", { version: check.version }), t("update.where"));
    }
  } catch (e) {
    // A failed background check (offline) stays quiet; Settings shows it.
    useUpdate.setState({ checking: false, error: toApiError(e) });
  }
}

/** Download, install and restart. Only returns when it failed. */
export async function installUpdate(): Promise<void> {
  useUpdate.setState({ installing: true, error: null });
  try {
    await api.installUpdate();
  } catch (e) {
    useUpdate.setState({ installing: false, error: toApiError(e) });
  }
}

export type InstallBlocker = { kind: "program" } | { kind: "devices"; names: string[] };

/** Same rule as the core: nothing connected, no program running. */
export function installBlocker(devices: DeviceInfo[], workers: WorkerInfo[]): InstallBlocker | null {
  // `WorkerState::is_active` in the core: anything but these is a program at work.
  const finished: WorkerState[] = ["idle", "completed", "failed", "faulted"];
  if (workers.some((w) => !finished.includes(w.state))) return { kind: "program" };
  const names = devices
    .filter((d) => d.connection !== "disconnected" && d.connection !== "lost")
    .map((d) => d.config.name);
  return names.length ? { kind: "devices", names } : null;
}

export function useInstallBlocker(): InstallBlocker | null {
  const devices = useApp((s) => s.devices);
  const workers = useApp((s) => s.workers);
  return installBlocker(Object.values(devices), Object.values(workers));
}
