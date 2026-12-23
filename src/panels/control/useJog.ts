// React side of jogging: binds the pure JogPress controller to the API and makes sure a
// press ends when the window loses focus, the panel closes, the device changes or motion
// stops being allowed. OWNER: ui-core.
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { api } from "../../api";
import type { Axis, DeviceId } from "../../api/types";
import { toApiError } from "../../api/errors";
import { taskReporter } from "../../workspace/tasks";
import { ui } from "../../store/ui";
import { isTypingTarget, jogKey, JogPress, isQuietJogError, jointStepLine, type JogTarget } from "./jog";

export type JogSource = "pointer" | "key";

/** How long "outside the reachable area" stays under the pad. */
const REACH_NOTE_MS = 6000;

export interface JogControls {
  stepOnly?: boolean;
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
  arm?: { angularStep: number; angularFeed: number; workFrame?: string; jointMode: boolean },
): JogControls {
  const [pressed, setPressed] = useState<JogControls["pressed"]>(null);
  const [outOfReach, setOutOfReach] = useState(false);
  const reachTimer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const latest = useRef({ device, step, feed, holdFeed, enabled, joints, toolFrame, arm });
  latest.current = { device, step, feed, holdFeed, enabled, joints, toolFrame, arm };
  const source = useRef<JogSource | null>(null);

  const press = useMemo(
    () =>
      new JogPress({
        step: (t) => {
          const { device: dev, step, joints: q, arm } = latest.current;
          const by = arm && (t.joint || "wuv".includes(t.axis)) ? arm.angularStep : step;
          if (t.joint != null) {
            const from = q?.[t.joint - 1];
            if (from == null) return Promise.reject(new Error("joint angles unknown"));
            const line = jointStepLine(t.joint, from, t.direction * by, arm?.angularFeed);
            return api.sendCommandWait(dev, line).then((record) => {
              if (record.error) throw record.error;
              return record;
            });
          }
          const record = taskReporter();
          const base = !arm?.workFrame && !latest.current.toolFrame;
          return api.deviceAction(dev, {
            ...(arm?.workFrame
              ? { type: "frameJog" as const, frame: arm.workFrame }
              : { type: latest.current.toolFrame ? "toolJog" as const : "jog" as const }),
            axis: t.axis,
            distance: t.direction * by,
            feed: latest.current.feed,
          }).then(result => {
            if (base) record("baseStep", t.axis + (t.direction * by));
            record("jog", t.axis + (t.direction > 0 ? "+" : "-"));
            return result;
          });
        },
        // Angular holds use degrees per second. Cartesian steps use the linear planner.
        start: (t) =>
          api.jogStart({
            device: latest.current.device,
            axis: t.axis,
            direction: t.direction,
            feed: t.joint != null || (latest.current.arm && "wuv".includes(t.axis))
              ? latest.current.arm?.angularFeed ?? null : latest.current.holdFeed,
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
    // Do not let the release of a step-only key queue motion after Esc.
    // Leave the event untouched for the application's STOP handler.
    const stop = (event: KeyboardEvent) => { if (event.key === "Escape") cancel(); };
    window.addEventListener("keydown", stop, true);
    window.addEventListener("blur", cancel);
    document.addEventListener("visibilitychange", cancel);
    return () => {
      window.removeEventListener("keydown", stop, true);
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
  useLayoutEffect(() => () => press.cancel(), [device, press, toolFrame, arm?.workFrame, arm?.jointMode, enabled]);

  return useMemo<JogControls>(
    () => ({
      stepOnly: !!arm?.workFrame,
      outOfReach,
      pressed,
      down(target, from) {
        if (!latest.current.enabled) return;
        setOutOfReach(false);
        press.press(target, !!latest.current.arm?.workFrame && !target.joint);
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
    [outOfReach, pressed, press, arm?.workFrame],
  );
}

export function useJogKeys(axes: Axis[], blocked: boolean, jog: JogControls) {
  // Keyboard jogging: only while focus is inside this panel, never while typing. The keys are
  // heard on the whole panel (header included), which is an ancestor of this component.
  const rootRef = useRef<HTMLDivElement>(null);
  const keys = useRef({ axes, blocked, jog });
  keys.current = { axes, blocked, jog };
  useEffect(() => {
    const panel = rootRef.current?.closest<HTMLElement>(".ctl");
    if (!panel) return;
    let held: string | null = null;
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.defaultPrevented || e.altKey || e.ctrlKey || e.metaKey || isTypingTarget(e.target)) return;
      const target = jogKey(e.key, keys.current.axes);
      if (!target || keys.current.blocked) return;
      e.preventDefault();
      if (e.repeat) return;
      held = e.key;
      keys.current.jog.down(target, "key");
    };
    const onKeyUp = (e: KeyboardEvent) => {
      if (held !== e.key) return;
      held = null;
      keys.current.jog.up();
    };
    const onFocusOut = (e: FocusEvent) => {
      if (e.relatedTarget instanceof Node && panel.contains(e.relatedTarget)) return;
      held = null;
      keys.current.jog.focusGone();
    };
    panel.addEventListener("keydown", onKeyDown);
    panel.addEventListener("keyup", onKeyUp);
    panel.addEventListener("focusout", onFocusOut);
    return () => {
      panel.removeEventListener("keydown", onKeyDown);
      panel.removeEventListener("keyup", onKeyUp);
      panel.removeEventListener("focusout", onFocusOut);
    };
  }, []);

  return rootRef;
}
