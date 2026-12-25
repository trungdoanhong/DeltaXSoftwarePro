// One icon per device kind, used on cards, headers and selectors. OWNER: ui-core.
import { IconArrowsHorizontal, IconCpu, IconGauge, IconPlayerTrackNext, IconPlugConnected, IconRobot } from "@tabler/icons-react";
import type { DeviceKind } from "../api/types";

const ICONS = {
  robot: IconRobot,
  conveyor: IconPlayerTrackNext,
  encoder: IconGauge,
  slider: IconArrowsHorizontal,
  generic: IconCpu,
  io: IconPlugConnected,
} satisfies Record<DeviceKind, unknown>;

export function DeviceIcon({ kind, size = 18, stroke = 1.6 }: { kind: DeviceKind; size?: number; stroke?: number }) {
  const Icon = ICONS[kind];
  return <Icon size={size} stroke={stroke} aria-hidden />;
}
