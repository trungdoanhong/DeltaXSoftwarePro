// Follow: while the left button is held over the workspace view, the robot goes after the
// pointer. The core plans a smooth path and stops it when the targets stop coming, so this
// only keeps a lease, sends the latest target at most once per frame (each one is also the
// heartbeat), repeats it while the pointer rests, and lets go on release. OWNER: ui-core.
import { useCallback, useEffect, useRef, useState } from "react";
import { api } from "../../api";
import type { FollowTarget } from "../../api/types";
import { useT } from "../../i18n";
import { ui } from "../../store/ui";

/** The latest target is sent again this often while the pointer rests (the heartbeat). */
const PULSE_MS = 120;

export type FollowState = "idle" | "starting" | "on";

export interface Follow {
  state: FollowState;
  /** Press: start following, first toward `first`. */
  start(first: FollowTarget): void;
  /** The pointer moved. */
  move(to: FollowTarget): void;
  /** Release: the robot slows down and stops. */
  stop(): void;
}

export function useFollow(device: string, feed: number): Follow {
  const t = useT();
  const [state, setState] = useState<FollowState>("idle");
  const lease = useRef<number | null>(null);
  const latest = useRef<FollowTarget | null>(null);
  /** The press this session belongs to; a release bumps it. */
  const press = useRef(0);
  const frame = useRef<number | null>(null);
  const pulse = useRef<ReturnType<typeof setInterval> | null>(null);
  const sentAt = useRef(0);

  const quiet = useCallback(() => {
    if (frame.current != null) cancelAnimationFrame(frame.current);
    frame.current = null;
    if (pulse.current != null) clearInterval(pulse.current);
    pulse.current = null;
  }, []);

  const ended = useCallback(
    (which: number) => {
      if (which !== press.current) return;
      press.current += 1;
      quiet();
      lease.current = null;
      setState("idle");
      ui.toast("warning", t("workspace.follow.ended"), t("workspace.follow.endedDetail"));
    },
    [quiet, t],
  );

  const send = useCallback(() => {
    frame.current = null;
    const id = lease.current;
    const to = latest.current;
    if (id == null || !to) return;
    const which = press.current;
    sentAt.current = performance.now();
    api.followTarget(id, to).catch(() => ended(which));
  }, [ended]);

  const stop = useCallback(() => {
    press.current += 1;
    quiet();
    const id = lease.current;
    lease.current = null;
    latest.current = null;
    setState("idle");
    if (id != null) void api.followStop(id).catch(() => {});
  }, [quiet]);

  const start = useCallback(
    (first: FollowTarget) => {
      stop();
      const which = press.current;
      latest.current = first;
      setState("starting");
      api
        .followStart({ device, feed })
        .then((granted) => {
          if (which !== press.current) {
            // Released before the lease came: give it back at once.
            void api.followStop(granted.id).catch(() => {});
            return;
          }
          lease.current = granted.id;
          setState("on");
          send();
          pulse.current = setInterval(() => {
            if (performance.now() - sentAt.current >= PULSE_MS - 10) send();
          }, PULSE_MS);
        })
        .catch((e) => {
          if (which !== press.current) return;
          press.current += 1;
          setState("idle");
          ui.toastError(e);
        });
    },
    [device, feed, send, stop],
  );

  const move = useCallback(
    (to: FollowTarget) => {
      latest.current = to;
      if (lease.current != null && frame.current == null) frame.current = requestAnimationFrame(send);
    },
    [send],
  );

  // Let go when the view goes away or the window loses focus (a release may never come).
  useEffect(() => {
    const blur = () => stop();
    window.addEventListener("blur", blur);
    return () => {
      window.removeEventListener("blur", blur);
      stop();
    };
  }, [stop]);

  return { state, start, move, stop };
}
