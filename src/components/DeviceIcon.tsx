// One icon per device kind, used on cards, headers and selectors. OWNER: ui-core.
import { IconArrowsRightLeft, IconCpu, IconGauge, IconArrowAutofitWidth, IconPlugConnected, IconRobot } from "@tabler/icons-react";
import type { DeviceKind } from "../api/types";

const ICONS = {
  robot: IconRobot,
  conveyor: IconArrowsRightLeft,
  encoder: IconGauge,
  slider: IconArrowAutofitWidth,
  generic: IconCpu,
  io: IconPlugConnected,
} satisfies Record<DeviceKind, unknown>;

export function DeviceIcon({ kind, size = 18 }: { kind: DeviceKind; size?: number }) {
  const Icon = ICONS[kind];
  return <Icon size={size} stroke={1.6} aria-hidden />;
}
