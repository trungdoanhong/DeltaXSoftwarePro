// The robot's tip follows the phone (roadmap stage 39): while the button on the phone is
// held, the tip goes where it was when the hold began plus the phone's move since then,
// scaled, turned with the sheet and kept within a box, through the core's follow (smooth,
// speed-capped, stopped by the core when the targets stop coming). The tool's direction is
// kept. It lets go when the button is released, the phone is not seen for STALE_MS, the
// link drops, the switch goes off, Esc is pressed or the window loses focus. OWNER: ui-phone.
import { useEffect, useRef, useState } from "react";
import type { Position } from "../../api/types";
import { useFollow } from "../../panels/workspace/useFollow";
import { phoneTarget, type SheetTurn, type V3, type Xyz } from "./motion";
import { usePhone } from "./phoneLink";

export interface DriveOptions {
  device: string | null;
  /** The switch at the computer. */
  on: boolean;
  /** Why the robot cannot move now (shown), or null. */
  blocked: string | null;
  position: Position | null;
  scale: number;
  turn: SheetTurn;
  feed: number;
}

export interface Drive {
  moving: boolean;
  /** The target is at the edge of the box. */
  atEdge: boolean;
  /** Where the tip is asked to go now. */
  target: Xyz | null;
  /** The follow ended while the button was still held (refused, out of reach, stopped):
   *  the robot waits for the button to be let go and pressed again. */
  ended: boolean;
}

export function usePhoneDrive(o: DriveOptions): Drive {
  const follow = useFollow(o.device ?? "", o.feed);
  const session = useRef<{ base: Xyz; phoneBase: V3 } | null>(null);
  const position = useRef(o.position);
  position.current = o.position;
  const [atEdge, setAtEdge] = useState(false);
  const [target, setTarget] = useState<Xyz | null>(null);
  const [holding, setHolding] = useState(false);
  const followRef = useRef(follow);
  followRef.current = follow;

  const can = o.on && !o.blocked && !!o.device;
  const { scale, turn, device, feed } = o;

  useEffect(() => {
    const letGo = () => {
      if (!session.current) return;
      session.current = null;
      followRef.current.stop();
      setTarget(null);
      setAtEdge(false);
      setHolding(false);
    };
    const step = (s = usePhone.getState()) => {
      const pose = s.pose;
      const ready = can && s.status === "connected" && s.hold && s.tracking && !!pose?.found && !!pose.position;
      if (!ready) {
        letGo();
        return;
      }
      const now = pose!.position!;
      if (!session.current) {
        const p = position.current;
        if (!p) return;
        const base = { x: p.x, y: p.y, z: p.z };
        session.current = { base, phoneBase: now };
        setTarget(base);
        setHolding(true);
        followRef.current.start(base);
        return;
      }
      const next = phoneTarget(session.current.base, session.current.phoneBase, now, scale, turn);
      setTarget(next.target);
      setAtEdge(next.held);
      followRef.current.move(next.target);
    };
    step();
    let lastPose = usePhone.getState().pose;
    const unsubscribe = usePhone.subscribe((s, prev) => {
      // A new pose moves the target; a button, the link or the freshness may end it.
      if (s.pose !== lastPose || s.hold !== prev.hold || s.tracking !== prev.tracking || s.status !== prev.status) {
        lastPose = s.pose;
        step(s);
      }
    });
    return () => {
      unsubscribe();
      letGo();
    };
    // A new robot, speed, scale or turn: let go, and start again from where the tip is.
  }, [can, scale, turn, device, feed]);

  return { moving: follow.state !== "idle", atEdge, target, ended: holding && follow.state === "idle" };
}
