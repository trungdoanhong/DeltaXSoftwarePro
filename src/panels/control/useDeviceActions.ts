// Run typed device actions from the control panel: one place that reports rejected calls
// and tells the buttons which action is still on its way. OWNER: ui-core.
import { taskReporter } from "../../workspace/tasks";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { api } from "../../api";
import type { DeviceAction, DeviceId } from "../../api/types";
import { toApiError } from "../../api/errors";
import { t } from "../../i18n";
import { useApp } from "../../store/app";
import { ui } from "../../store/ui";
import { refusedMove } from "./armControl";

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
    const record = taskReporter();
    setPending((p) => new Set(p).add(key));
    try {
      await task();
      if (key === "ready" || key === "home") record(key, device);
      return true;
    } catch (e) {
      const why = refusedMove(e, useApp.getState().devices[device]?.state.robot);
      if (why) ui.toast("error", t(why), toApiError(e).message);
      else ui.toastError(e);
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
  }, [device]);

  const run = useCallback(
    (key: string, action: DeviceAction) => call(key, async () => {
      const record = taskReporter();
      await api.deviceAction(device, action);
      if (action.type === "readInputs") record("inputs", device);
      if (action.type === "setOutput" && !action.analog) record(action.value ? "pinOn" : "pinOff", device + "/" + action.index);
    }),
    [call, device],
  );

  return useMemo(() => ({ run, call, isPending: (key: string) => pending.has(key) }), [run, call, pending]);
}
