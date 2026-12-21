// React side of jogging: binds the pure JogPress controller to the API and makes sure a
// press ends when the window loses focus, the panel closes, the device changes or motion
// stops being allowed. OWNER: ui-core.
import { useEffect, useMemo, useRef, useState } from "react";
import { api } from "../../api";
import type { DeviceId } from "../../api/types";
import { toApiError } from "../../api/errors";
import { taskReporter } from "../../workspace/tasks";
import { ui } from "../../store/ui";
import { JogPress, isQuietJogError, jointStepLine, type JogTarget } from "./jog";

export type JogSource = "pointer" | "key";

/** How long "outside the reachable area" stays under the pad. */
const REACH_NOTE_MS = 6000;

export interface JogControls {
  /**
   * A step the robot refused because it would leave the reachable area: shown next to the
   * pad, not as a note that covers the screen. Cleared by the next press, or after a while.
   */
  outOfReach: boolean;
  /** What is pressed right now (for highlighting), and whether it became a hold. */
  pressed: { target: JogTarget; holding: boolean } | null;
  down(target: JogTarget, source: JogSource): void;
  /** The press ended normally: a short one is a single step. */
  up(): void;
  /** Abandon the press without stepping. */
  cancel(): void;
  /** The pointer left the control: abandons a press that was started with the pointer. */
  pointerGone(): void;
  /**
   * Focus left the control or the panel: abandons a press that was started from the keyboard
   * (its key-up would never arrive). A pointer press is not touched: pressing a button moves
   * focus by itself, and the pointer events end that press.
   */
  focusGone(): void;
}

/**
 * `feed` is the speed of a step; `holdFeed` the speed while a button is held, gentle so the
 * tool can be brought onto a mark.
 */
export function useJog(
  device: DeviceId,
  step: number,
  feed: number | null,
  holdFeed: number | null,
  enabled: boolean,
  joints: readonly number[] | null = null,
  toolFrame = false,
): JogControls {
  const [pressed, setPressed] = useState<JogControls["pressed"]>(null);
  const [outOfReach, setOutOfReach] = useState(false);
  const reachTimer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const latest = useRef({ device, step, feed, holdFeed, enabled, joints, toolFrame });
  latest.current = { device, step, feed, holdFeed, enabled, joints, toolFrame };
  const source = useRef<JogSource | null>(null);

  const press = useMemo(
    () =>
      new JogPress({
        step: (t) => {
          const { device: dev, step: by, joints: q } = latest.current;
          if (t.joint != null) {
            const from = q?.[t.joint - 1];
            if (from == null) return Promise.reject(new Error("joint angles unknown"));
            return api.sendCommandWait(dev, jointStepLine(t.joint, from, t.direction * by)).then((record) => {
              if (record.error) throw record.error;
              return record;
            });
          }
          const record = taskReporter();
          return api.deviceAction(dev, {
            type: latest.current.toolFrame ? "toolJog" : "jog",
            axis: t.axis,
            distance: t.direction * by,
            feed: latest.current.feed,
          }).then(result => {
            record("jog", t.axis + (t.direction > 0 ? "+" : "-"));
            return result;
          });
        },
        // A joint turns at the core's gentle default speed (degrees/s, not the mm/s here).
        start: (t) =>
          api.jogStart({
            device: latest.current.device,
            axis: t.axis,
            direction: t.direction,
            feed: t.joint != null ? null : latest.current.holdFeed,
            joint: t.joint ?? null,
            toolFrame: t.joint == null && latest.current.toolFrame,
          }),
        pulse: (lease) => api.jogPulse(lease),
        stop: (lease) => api.jogStop(lease),
        onError: (e, from) => {
          if (isQuietJogError(e, from)) return;
          if (toApiError(e).code === "outOfWorkspace") {
            setOutOfReach(true);
            if (reachTimer.current) clearTimeout(reachTimer.current);
            reachTimer.current = setTimeout(() => setOutOfReach(false), REACH_NOTE_MS);
            return;
          }
          ui.toastError(e);
        },
        onChange: (target, holding) => {
          if (!target) source.current = null;
          setPressed(target ? { target, holding } : null);
        },
      }),
    [],
  );

  // Nothing keeps moving once the window is in the background or the panel is gone.
  useEffect(() => {
    const cancel = () => press.cancel();
    window.addEventListener("blur", cancel);
    document.addEventListener("visibilitychange", cancel);
    return () => {
      window.removeEventListener("blur", cancel);
      document.removeEventListener("visibilitychange", cancel);
      press.cancel();
      if (reachTimer.current) clearTimeout(reachTimer.current);
    };
  }, [press]);

  // …nor once motion is no longer allowed, or another device is shown.
  useEffect(() => {
    if (!enabled) press.cancel();
  }, [enabled, press]);
  useEffect(() => () => press.cancel(), [device, press]);

  return useMemo<JogControls>(
    () => ({
      outOfReach,
      pressed,
      down(target, from) {
        if (!latest.current.enabled) return;
        setOutOfReach(false);
        press.press(target);
        source.current = from;
      },
      up: () => press.release(),
      cancel: () => press.cancel(),
      pointerGone() {
        if (source.current === "pointer") press.cancel();
      },
      focusGone() {
        if (source.current === "key") press.cancel();
      },
    }),
    [outOfReach, pressed, press],
  );
}
