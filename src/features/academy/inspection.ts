import type { PracticeWorld } from "../../api/types";
import { feederSlots, type FeederTray } from "../templates/feeder";

// These are training tolerances in the virtual world, not manufacturing tolerances.
export function inspectTray(world: PracticeWorld, tray: FeederTray) {
  const bars = world.feeder ?? [];
  const slots = feederSlots(tray);
  const cells = slots.map(p => {
    const here = bars.filter(([x, y]) => Math.hypot(x - p.x, y - p.y) <= 1);
    if (!here.length) return "missing";
    if (here.length !== 1) return "duplicate";
    const angle = here[0][2];
    return Number.isFinite(angle) && Math.abs(Math.sin(angle * Math.PI / 180)) <= Math.sin(Math.PI / 90) ? "ok" : "angle";
  });
  return { cells, passed: !world.holding.length && cells.every(c => c === "ok") };
}

export function inspectionKey(run: string, tray: FeederTray) {
  return JSON.stringify([run, tray.rows, tray.columns, tray.pitch, tray.offset]);
}
