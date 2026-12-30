// Resolve a scan row without changing a project's saved port or guessing a model.
import type { DetectedDevice, DeviceInfo, ProbeResult, ProfileInfo } from "../../api/types";

function compatible(probe: ProbeResult, profile: ProfileInfo): boolean {
  if (profile.kind !== probe.kind) return false;
  // Only robots share a device kind across two different handshakes.
  if (probe.kind !== "robot") return true;
  if (probe.identity.handshake === "YesElbot") return profile.family === "elbot";
  return probe.identity.handshake === "YesDelta" && profile.family.startsWith("delta-");
}

export function detectedConnection(
  item: DetectedDevice,
  bound: DeviceInfo | undefined,
  profiles: readonly ProfileInfo[],
  choice: string,
): {
  conflict: boolean;
  unmatched: boolean;
  detected: ProfileInfo | undefined;
  choices: ProfileInfo[];
  selected: ProfileInfo | undefined;
} {
  const { probe } = item;
  const detected = probe && profiles.find((p) => p.id === probe.profile && p.id !== "welder-sim" && compatible(probe, p));
  // A null registry match can also mean an unsupported model or firmware.
  // Only a bare family reply is an invitation to choose a model by hand.
  const unmatched = !!(probe && !detected && (probe.profile || probe.identity.model || probe.identity.firmware));
  if (bound) {
    // A busy port reports its current session's identity, not a fresh scan.
    const idle = bound.connection === "disconnected" || bound.connection === "lost";
    const saved = profiles.find((p) => p.id === bound.config.profile);
    const conflict = idle && probe !== null && (
      probe.kind !== bound.config.kind ||
      (probe.profile !== null && probe.profile !== bound.config.profile) ||
      (saved !== undefined && !compatible(probe, saved))
    );
    return { conflict, unmatched: idle && unmatched, detected: undefined, choices: [], selected: undefined };
  }

  if (detected || unmatched) return { conflict: false, unmatched, detected: detected ?? undefined, choices: [], selected: undefined };

  // A response can identify a family without enough information to pick a
  // model. Keep the registry order and let ModelSelect group the sizes.
  const choices = profiles.filter((p) => p.id !== "welder-sim" && (!probe || compatible(probe, p)));
  return { conflict: false, unmatched: false, detected: undefined, choices, selected: choices.find((p) => p.id === choice) };
}
