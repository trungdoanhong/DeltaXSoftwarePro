// Lines that ask the operator first: the profile marks them (an arm that can fall, a Home
// reference that moves every taught point, stored settings). OWNER: ui-core.
import type { ConfirmCommand, ConfirmReason, ProfileInfo } from "../api/types";

/** The confirmation a console line needs on this profile, or null. Matched on its first word. */
export function confirmFor(profile: ProfileInfo | undefined, line: string): ConfirmCommand | null {
  const first = line.trim().split(/\s+/)[0]?.toUpperCase();
  if (!profile?.confirm || !first) return null;
  return profile.confirm.find((c) => c.words.some((w) => w.toUpperCase() === first)) ?? null;
}

/** Whether this profile asks before something with this reason (the Motors switch). */
export function asksFirst(profile: ProfileInfo | undefined, reason: ConfirmReason): boolean {
  return profile?.confirm?.some((c) => c.reason === reason) ?? false;
}
