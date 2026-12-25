import type { CellState, DeviceId, DeviceInfo, HomeState, InterlockReason } from "./types";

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
  return cell.interlock?.reason ?? modeBlock(cell);
}

/** `cellBlock` without the interlock, for what stays allowed while an emergency stop is pressed. */
export function modeBlock(cell: Pick<CellState, "mode" | "running">): Exclude<CellBlock, InterlockReason> | null {
  switch (cell.mode) {
    case "faulted":
      return "fault";
    case "stopping":
    case "recovering":
      return "cellBusy";
    case "autoRunning":
      return "programRunning";
    case "ready":
      // A program that is being checked before its first line is already in the list.
      return cell.running.length > 0 ? "programRunning" : null;
  }
}

/** A program runs or is about to, in any mode: what it uses is not changed, and STOP has work. */
export function programsHoldCell(cell: Pick<CellState, "mode" | "running">): boolean {
  return cell.mode === "autoRunning" || cell.running.length > 0;
}

/** There is a fault to deal with; while a device is connected again for it, there still is. */
export function faultShown(cell: CellState): boolean {
  return cell.mode === "faulted" || (cell.mode === "recovering" && (cell.fault !== null || cell.quarantined.length > 0));
}

/** The device was taken out of use after a failed command: its queue or the cell says so. */
export function isQuarantined(device: DeviceInfo, cell: Pick<CellState, "quarantined">): boolean {
  return device.queue.quarantined || cell.quarantined.includes(device.config.id);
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
