// React side of jogging: binds the pure JogPress controller to the API and makes sure a
// press ends when the window loses focus, the panel closes, the device changes or motion
// stops being allowed. OWNER: ui-core.
import { useEffect, useMemo, useRef, useState } from "react";
import { api } from "../../api";
import type { DeviceId } from "../../api/types";
import { ui } from "../../store/ui";
import { JogPress, isQuietJogError, type JogTarget } from "./jog";

export type JogSource = "pointer" | "key";

export interface JogControls {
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
): JogControls {
  const [pressed, setPressed] = useState<JogControls["pressed"]>(null);
  const latest = useRef({ device, step, feed, holdFeed, enabled });
  latest.current = { device, step, feed, holdFeed, enabled };
  const source = useRef<JogSource | null>(null);

  const press = useMemo(
    () =>
      new JogPress({
        step: (t) =>
          api.deviceAction(latest.current.device, {
            type: "jog",
            axis: t.axis,
            distance: t.direction * latest.current.step,
            feed: latest.current.feed,
          }),
        start: (t) =>
          api.jogStart({
            device: latest.current.device,
            axis: t.axis,
            direction: t.direction,
            feed: latest.current.holdFeed,
          }),
        pulse: (lease) => api.jogPulse(lease),
        stop: (lease) => api.jogStop(lease),
        onError: (e, from) => {
          if (!isQuietJogError(e, from)) ui.toastError(e);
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
    };
  }, [press]);

  // …nor once motion is no longer allowed, or another device is shown.
  useEffect(() => {
    if (!enabled) press.cancel();
  }, [enabled, press]);
  useEffect(() => () => press.cancel(), [device, press]);

  return useMemo<JogControls>(
    () => ({
      pressed,
      down(target, from) {
        if (!latest.current.enabled) return;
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
    [pressed, press],
  );
}
