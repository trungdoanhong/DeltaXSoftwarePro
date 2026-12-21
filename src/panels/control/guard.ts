// Why a control is disabled. The panel disables controls with a reason instead of letting
// calls fail; the core still enforces the same rules. Pure. OWNER: ui-core.
import { referenceBlock, type ReferenceBlock } from "../../api/motionReadiness";
import type {
  Axis,
  AxisRange,
  CellState,
  DeviceInfo,
  EndEffectorKind,
  HomeState,
  MotionParams,
  ProfileInfo,
} from "../../api/types";

/** Reasons that block everything on a device (i18n: `control.block.<reason>`). */
export type DeviceBlock =
  | "connecting"
  | "lost"
  | "notConnected"
  | "quarantined"
  | "fault"
  | "programRunning"
  | "cellBusy";

/** A stopped robot takes nothing but Home (which resumes it), questions and Stop. */
export type ControlBlock = DeviceBlock | "stopped";

/** Extra reasons that block motion only. */
export type MotionBlock = DeviceBlock | ReferenceBlock;

/** What stops manual control of this device right now, or null. */
export function deviceBlock(device: DeviceInfo, cell: CellState): DeviceBlock | null {
  if (device.connection === "connecting" || device.connection === "identifying") return "connecting";
  if (device.connection === "lost") return "lost";
  if (device.connection !== "connected") return "notConnected";
  if (device.queue.quarantined || cell.quarantined.includes(device.config.id)) return "quarantined";
  if (cell.mode === "faulted") return "fault";
  if (cell.mode === "autoRunning") return "programRunning";
  if (cell.mode === "stopping" || cell.mode === "recovering") return "cellBusy";
  return null;
}

/** What stops every robot control except Home: the device block, then the firmware's stop. */
export function controlBlock(block: DeviceBlock | null, stopped: boolean): ControlBlock | null {
  return block ?? (stopped ? "stopped" : null);
}

/** Reading a value is harmless while a program runs. */
export function readBlock<B extends ControlBlock>(block: B | null): B | null {
  return block === "programRunning" ? null : block;
}

/** What stops motion: the control block, then homing state when the safety setting asks for it. */
export function motionBlock(block: ControlBlock | null, homed: HomeState, requireHome: boolean): MotionBlock | null {
  if (block && block !== "stopped") return block;
  return referenceBlock(homed, block === "stopped", requireHome);
}

/** Stop works whenever there is a link, in every cell mode. */
export function canStop(device: DeviceInfo): boolean {
  return device.connection === "connected";
}

/** Limits of one axis from the profile's workspace (XY: the cylinder's radius). */
export function axisRange(profile: ProfileInfo, axis: Axis): AxisRange | null {
  const ws = profile.workspace;
  if (!ws) return null;
  switch (axis) {
    case "x":
    case "y":
      return { min: -ws.radius, max: ws.radius };
    case "z":
      return { min: ws.zMin, max: ws.zMax };
    default:
      return ws[axis];
  }
}

export const MOTION_KEYS = ["feed", "accel", "jerk", "startSpeed", "endSpeed"] as const;
export type MotionKey = (typeof MOTION_KEYS)[number];

/** Motion parameters this model has (a null maximum means "not supported"). */
export function supportedMotion(profile: ProfileInfo): MotionKey[] {
  const max = profile.motion?.max;
  if (!max) return [];
  return MOTION_KEYS.filter((key) => max[key] != null);
}

/** Only the parameters the model supports and the user filled in. */
export function pickMotion(values: MotionParams, keys: MotionKey[]): MotionParams {
  const picked: MotionParams = {};
  for (const key of keys) {
    const value = values[key];
    if (value != null) picked[key] = value;
  }
  return picked;
}

/** Range of the level of a tool on this model, or null when the tool is just on/off. */
export function toolRange(profile: ProfileInfo, kind: EndEffectorKind): AxisRange | null {
  return profile.tools.find((tool) => tool.kind === kind)?.level ?? null;
}

/** Decimals worth showing for a jog step (0.1 → 1, 5 → 0). */
export function stepLabel(step: number): string {
  return String(Math.round(step * 1000) / 1000);
}

/** Unit of an axis: X/Y/Z are lengths, the others are angles. */
export function axisUnit(axis: Axis): string {
  return axis === "x" || axis === "y" || axis === "z" ? "mm" : "°";
}
