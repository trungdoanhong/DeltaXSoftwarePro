import type { CellState, DeviceId, HomeState, InterlockReason } from "./types";

export type ReferenceBlock = "stopped" | "homing" | "notHomed";

/** Reasons of the whole cell that keep every device from moving (i18n: `control.block.<reason>`). */
export type CellBlock = InterlockReason | "fault" | "programRunning" | "cellBusy";

const INTERLOCKS: readonly string[] = ["estopPressed", "estopUnreadable", "lineSetupUnreadable", "projectOpening"] satisfies InterlockReason[];

export function isInterlock(block: string | null): block is InterlockReason {
  return block !== null && INTERLOCKS.includes(block);
}

/**
 * What keeps the whole cell from being moved by hand, or null: the one place that answers it.
 * The interlock comes first, because a fault cannot be reset while it holds.
 */
export function cellBlock(cell: CellState): CellBlock | null {
  if (cell.interlock) return cell.interlock.reason;
  switch (cell.mode) {
    case "faulted":
      return "fault";
    case "autoRunning":
      return "programRunning";
    case "stopping":
    case "recovering":
      return "cellBusy";
    case "ready":
      return null;
  }
}

/** The devices to connect again before the cell can go on: the held ones, then the one the
 *  emergency-stop signal is wired to. */
export function devicesToReconnect(cell: CellState): DeviceId[] {
  const signal = cell.interlock?.reason === "estopUnreadable" ? cell.interlock.device : null;
  return signal && !cell.quarantined.includes(signal) ? [...cell.quarantined, signal] : cell.quarantined;
}

// A disabled initial Home requirement never clears a STOP latch. During Home,
// wait for the next device snapshot before offering either Home or Run.
export function referenceBlock(homed: HomeState, stopped: boolean, requireHome: boolean): ReferenceBlock | null {
  if (homed === "homing") return "homing";
  if (stopped) return "stopped";
  return requireHome && homed !== "homed" ? "notHomed" : null;
}
