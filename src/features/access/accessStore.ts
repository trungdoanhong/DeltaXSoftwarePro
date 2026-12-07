// Who is at this interface: the door it came through (the app's window, or a paired browser)
// and its role (operator or engineer). The core decides; this store mirrors its answer.
// OWNER: ui-access.
import { create } from "zustand";
import { api } from "../../api";
import type { AccessStatus } from "../../api/types";
import { ui } from "../../store/ui";

export interface AccessState {
  /** Null until the app has started. */
  status: AccessStatus | null;
  /** A browser at the remote door that must be paired before anything else. */
  needsPairing: boolean;
  /** A paired browser that lost its live connection: what it shows may be out of date. */
  offline: boolean;
}

export const useAccess = create<AccessState>(() => ({
  status: null,
  needsPairing: false,
  offline: false,
}));

/** A paired browser that is an operator: it gets the operator screen and nothing else. */
export function isRemoteOperator(status: AccessStatus | null): boolean {
  return status?.door === "remote" && status.role === "operator";
}

/** How the operator screen is left. */
export type LeaveBy = "password" | "pin" | "nothing" | "notPossible";

/**
 * What leaving the operator screen asks for. With an engineer password: the password. Without
 * one, the app's own window asks the project's old PIN if it has one, else nothing; a paired
 * browser cannot leave at all (somebody at the computer sets the password first).
 */
export function leaveBy(status: AccessStatus | null, hasPin: boolean): LeaveBy {
  if (status?.hasPassword) return "password";
  if (status?.door === "remote") return "notPossible";
  return hasPin ? "pin" : "nothing";
}

export const access = {
  set(status: AccessStatus) {
    useAccess.setState({ status });
  },
  async load(): Promise<AccessStatus> {
    const status = await api.accessStatus();
    access.set(status);
    return status;
  },
  /** Open the operator screen: whoever is at this interface is an operator from now on. */
  async enterOperator() {
    ui.showOperator();
    try {
      access.set(await api.accessLock());
    } catch (e) {
      ui.toastError(e);
    }
  },
  /** Become the engineer (rejects when the password is wrong). The screen is not changed. */
  async unlock(password: string): Promise<AccessStatus> {
    const status = await api.accessUnlock(password);
    access.set(status);
    return status;
  },
};

/** How often a paired browser asks whether it still is the engineer (the role runs out). */
const ROLE_CHECK_MS = 60_000;
let watching = false;

/** Keep a paired browser's role current; when it runs out, the operator screen comes back. */
export function watchRemoteRole() {
  if (watching) return;
  watching = true;
  setInterval(() => {
    const status = useAccess.getState().status;
    if (status?.door !== "remote" || status.role !== "engineer") return;
    void access.load().catch(() => {});
  }, ROLE_CHECK_MS);
}
