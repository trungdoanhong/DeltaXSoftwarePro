// Run typed device actions from the control panel: one place that reports rejected calls
// and tells the buttons which action is still on its way. OWNER: ui-core.
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { api } from "../../api";
import type { DeviceAction, DeviceId } from "../../api/types";
import { ui } from "../../store/ui";

export interface DeviceActions {
  /** Send an action; resolves to false when the core rejected it (already shown as a toast). */
  run(key: string, action: DeviceAction): Promise<boolean>;
  /** Run any other call the same way (connect, stop, recover…). */
  call(key: string, task: () => Promise<unknown>): Promise<boolean>;
  isPending(key: string): boolean;
}

export function useDeviceActions(device: DeviceId): DeviceActions {
  const [pending, setPending] = useState<ReadonlySet<string>>(() => new Set());
  const mounted = useRef(true);
  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
    };
  }, []);

  const call = useCallback(async (key: string, task: () => Promise<unknown>) => {
    setPending((p) => new Set(p).add(key));
    try {
      await task();
      return true;
    } catch (e) {
      ui.toastError(e);
      return false;
    } finally {
      if (mounted.current) {
        setPending((p) => {
          const next = new Set(p);
          next.delete(key);
          return next;
        });
      }
    }
  }, []);

  const run = useCallback(
    (key: string, action: DeviceAction) => call(key, () => api.deviceAction(device, action)),
    [call, device],
  );

  return useMemo(() => ({ run, call, isPending: (key: string) => pending.has(key) }), [run, call, pending]);
}
