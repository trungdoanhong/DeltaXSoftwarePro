// The trail of the tool's tip while the robot moves: whether it is kept, and one per robot.
// It lives here, not in the 3D view, so it goes on while the view is closed. OWNER: ui-robot3d.
import { useEffect } from "react";
import { create } from "zustand";
import type { Position } from "../../api/types";
import { TcpTrail, type Vec3 } from "./tcpTrail";

const trails = new Map<string, TcpTrail>();

function trailOf(device: string): TcpTrail {
  let trail = trails.get(device);
  if (!trail) {
    trail = new TcpTrail();
    trails.set(device, trail);
  }
  return trail;
}

export const useTrailStore = create<{ on: boolean; version: number }>(() => ({ on: false, version: 0 }));

const bump = () => useTrailStore.setState((s) => ({ version: s.version + 1 }));

export const trailUi = {
  /** Keep a trail from now on, or stop and forget it. */
  setOn(on: boolean) {
    if (!on) trails.clear();
    useTrailStore.setState((s) => ({ on, version: s.version + 1 }));
  },
  clear(device: string) {
    trails.get(device)?.clear();
    bump();
  },
};

/**
 * Keep the trail of `device` while it is on: `pos` is where the robot reports its tool's tip
 * (null while it is not known: the trail breaks there), `tool` the tip in the flange's frame
 * on an arm with a tool. Returns the trail to draw, or null while it is off.
 */
export function useTcpTrail(
  device: string,
  pos: Position | null,
  tool: Vec3 | null,
): { points: readonly (Vec3 | null)[]; version: number } | null {
  const { on, version } = useTrailStore();
  const toolKey = tool?.join(",") ?? "";
  useEffect(() => {
    if (!on) return;
    const trail = trailOf(device);
    if (!pos) {
      trail.break();
      return;
    }
    if (trail.add(pos, tool)) bump();
    // `tool` is read through its key; a new array each render must not add a point.
  }, [on, device, pos?.x, pos?.y, pos?.z, pos?.w, pos?.u, pos?.v, toolKey]); // eslint-disable-line react-hooks/exhaustive-deps
  return on ? { points: trailOf(device).points, version } : null;
}
