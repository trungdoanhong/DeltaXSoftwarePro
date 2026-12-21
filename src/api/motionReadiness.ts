import type { HomeState } from "./types";

export type ReferenceBlock = "stopped" | "homing" | "notHomed";

// A disabled initial Home requirement never clears a STOP latch. During Home,
// wait for the next device snapshot before offering either Home or Run.
export function referenceBlock(homed: HomeState, stopped: boolean, requireHome: boolean): ReferenceBlock | null {
  if (homed === "homing") return "homing";
  if (stopped) return "stopped";
  return requireHome && homed !== "homed" ? "notHomed" : null;
}
