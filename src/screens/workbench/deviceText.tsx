// How a device is named, drawn and described in the rail and its dialogs.
// OWNER: ui-workspace.
import { IconArrowsHorizontal, IconCpu, IconGauge, IconPlayerTrackNext, IconPlugConnected, IconRobot } from "@tabler/icons-react";
import type { ComponentType } from "react";
import type { ConnectionState, DeviceInfo, DeviceKind, LinkConfig, ProgramMeta } from "../../api/types";

type IconType = ComponentType<{ size?: number | string; stroke?: number | string }>;

export const KIND_ICON: Record<DeviceKind, IconType> = {
  robot: IconRobot,
  conveyor: IconPlayerTrackNext,
  encoder: IconGauge,
  slider: IconArrowsHorizontal,
  generic: IconCpu,
  io: IconPlugConnected,
};

/** Short, human description of where a device is reached. */
export function linkText(link: LinkConfig, simulatedLabel: string): string {
  switch (link.type) {
    case "serial":
      // "/dev/cu.usbserial-1420" → "cu.usbserial-1420"; "COM5" stays.
      return link.port.split("/").pop() || link.port;
    case "tcp":
      return `${link.host}:${link.port}`;
    case "simulated":
      return simulatedLabel;
    case "modbusTcp":
      return `${link.host}:${link.port} · ${link.unit}`;
    case "modbusRtu":
      return `${link.port.split("/").pop() || link.port} · ${link.unit}`;
  }
}

export type DeviceTone = "ok" | "busy" | "bad" | "held" | "off";

/** One colour per situation; a held (quarantined) device outranks its connection state. */
export function deviceTone(device: DeviceInfo, quarantined: boolean): DeviceTone {
  if (quarantined) return "held";
  const map: Record<ConnectionState, DeviceTone> = {
    connected: "ok",
    connecting: "busy",
    identifying: "busy",
    lost: "bad",
    disconnected: "off",
  };
  return map[device.connection];
}

export function isQuarantined(device: DeviceInfo, cellQuarantined: string[]): boolean {
  return device.queue.quarantined || cellQuarantined.includes(device.config.id);
}

/** The name the user gave a program; its id when it has none. */
export function programName(meta: Pick<ProgramMeta, "id" | "name">): string {
  return meta.name.trim() || meta.id;
}
