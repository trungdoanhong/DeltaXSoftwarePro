// Follow: while a button is held (the left button over the workspace view, the button on a
// phone), the robot goes after a target. The core plans a smooth path and stops it when the
// targets stop coming, so each target also acts as a heartbeat. Mouse moves are batched per
// frame and repeated at rest. A live pose stream supplies its own heartbeat, independent
// of display frames. `Follower` is the plain object (the phone's drive keeps one outside any view);
// `useFollow` holds one for a view and lets go when the window loses focus. OWNER: ui-core.
import { useEffect, useMemo, useState } from "react";
import { api } from "../../api";
import type { FollowRequest, FollowTarget, JogLease } from "../../api/types";
import { t } from "../../i18n";
import { ui } from "../../store/ui";

/** The latest target is sent again this often while the pointer rests (the heartbeat). */
const PULSE_MS = 120;

export type FollowState = "idle" | "starting" | "on";

export interface Follow {
  state: FollowState;
  /** Press: start following, first toward `first`. */
  start(first: FollowTarget): void;
  /** The target moved. */
  move(to: FollowTarget): void;
  /** Release: the robot slows down and stops. */
  stop(): void;
}

export class Follower {
  state: FollowState = "idle";
  private lease: number | null = null;
  private latest: FollowTarget | null = null;
  /** The press this session belongs to; a release bumps it. */
  private press = 0;
  private frame: number | null = null;
  private pulse: ReturnType<typeof setInterval> | null = null;
  private sentAt = 0;

  constructor(
    private readonly device: string,
    private readonly feed: number,
    private readonly changed: (state: FollowState) => void = () => {},
    /** A live stream must still be fresh when a delayed lease arrives. */
    private readonly streamFresh?: () => boolean,
    /** Who starts it: the person here, or a plugin (the phone's drive) in its own name. */
    private readonly begin: (request: FollowRequest) => Promise<JogLease> = (request) => api.followStart(request),
  ) {}

  private set(state: FollowState) {
    this.state = state;
    this.changed(state);
  }

  private quiet() {
    if (this.frame != null) cancelAnimationFrame(this.frame);
    this.frame = null;
    if (this.pulse != null) clearInterval(this.pulse);
    this.pulse = null;
  }

  private ended(which: number) {
    if (which !== this.press) return;
    this.press += 1;
    this.quiet();
    this.lease = null;
    this.set("idle");
    ui.toast("warning", t("workspace.follow.ended"), t("workspace.follow.endedDetail"));
  }

  private send = () => {
    this.frame = null;
    const id = this.lease;
    const to = this.latest;
    if (id == null || !to) return;
    const which = this.press;
    this.sentAt = performance.now();
    api.followTarget(id, to).catch(() => this.ended(which));
  };

  stop = () => {
    this.press += 1;
    this.quiet();
    const id = this.lease;
    this.lease = null;
    this.latest = null;
    if (this.state !== "idle") this.set("idle");
    if (id != null) void api.followStop(id).catch(() => {});
  };

  start = (first: FollowTarget) => {
    this.stop();
    const which = this.press;
    this.latest = first;
    this.set("starting");
    this.begin({ device: this.device, feed: this.feed })
      .then((granted) => {
        if (which !== this.press) {
          // Released before the lease came: give it back at once.
          void api.followStop(granted.id).catch(() => {});
          return;
        }
        this.lease = granted.id;
        if (this.streamFresh && !this.streamFresh()) {
          this.stop();
          return;
        }
        this.set("on");
        this.send();
        if (this.streamFresh) return;
        this.pulse = setInterval(() => {
          if (performance.now() - this.sentAt >= PULSE_MS - 10) this.send();
        }, PULSE_MS);
      })
      .catch((e) => {
        if (which !== this.press) return;
        this.press += 1;
        this.set("idle");
        ui.toastError(e);
      });
  };

  move = (to: FollowTarget) => {
    this.latest = to;
    if (this.lease == null) return;
    if (this.streamFresh) {
      if (this.streamFresh()) this.send();
      else this.stop();
    } else if (this.frame == null) this.frame = requestAnimationFrame(this.send);
  };
}

export function useFollow(device: string, feed: number): Follow {
  const [state, setState] = useState<FollowState>("idle");
  const follower = useMemo(() => new Follower(device, feed, setState), [device, feed]);

  // Let go when the view goes away or the window loses focus (a release may never come).
  useEffect(() => {
    const blur = () => follower.stop();
    window.addEventListener("blur", blur);
    return () => {
      window.removeEventListener("blur", blur);
      follower.stop();
    };
  }, [follower]);

  return useMemo(() => ({ state, start: follower.start, move: follower.move, stop: follower.stop }), [state, follower]);
}
