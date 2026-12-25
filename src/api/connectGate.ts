// A hook in front of the calls that connect to a device, so the UI can ask the operator for
// something first (the one-time safety checklist before the first real device). Installed
// once by the UI; without one, connecting goes straight through.
// OWNER: lead (contract).
import type { Api } from "./commands";
import type { ApiError, DeviceId, LinkConfig } from "./types";

/** What is about to be connected: a device already in the project, a new link, or every device
 *  of the open project that connects by itself. */
export type ConnectTarget = { device: DeviceId } | { link: LinkConfig } | { project: true };

/** Resolves true to go ahead, false to call the connection off. */
export type ConnectGate = (target: ConnectTarget) => Promise<boolean>;

/** The message of the error a call-off rejects with; toasts leave it out. */
export const CONNECT_DECLINED = "the safety checklist was not confirmed";

/** The operator called the connection off at the gate: nothing to report as an error. */
export function isDeclined(e: unknown): boolean {
  const error = e as Partial<ApiError> | null;
  return error?.code === "cancelled" && error.message === CONNECT_DECLINED;
}

let gate: ConnectGate | null = null;

export function setConnectGate(next: ConnectGate | null) {
  gate = next;
}

async function pass(target: ConnectTarget) {
  if (gate && !(await gate(target))) {
    const error: ApiError = { code: "cancelled", message: CONNECT_DECLINED };
    throw error;
  }
}

export function gatedApi(base: Api): Api {
  return {
    ...base,
    connectDevice: async (id) => {
      await pass({ device: id });
      return base.connectDevice(id);
    },
    quickConnect: async (link, profile) => {
      await pass({ link });
      return base.quickConnect(link, profile);
    },
    connectProjectDevices: async () => {
      await pass({ project: true });
      return base.connectProjectDevices();
    },
  };
}
