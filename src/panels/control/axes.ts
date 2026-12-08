// Which axes a robot has: its model's X, Y, Z and the extra axes (W, U, V) the user says
// are fitted. Only what the app shows; nothing is sent to the device. OWNER: ui-core.
import type { Axis, DeviceOptions, ProfileInfo } from "../../api/types";

const MAIN: readonly Axis[] = ["x", "y", "z"];

/** The model's extra axes, in order (W, U, V). */
export function extraAxesOf(profile: Pick<ProfileInfo, "axes">): Axis[] {
  return profile.axes.filter((axis) => !MAIN.includes(axis));
}

/** The axes the robot has: the model's main ones and the first `extraAxes` extra ones. */
export function fittedAxes(profile: Pick<ProfileInfo, "axes">, options: Pick<DeviceOptions, "extraAxes">): Axis[] {
  const extra = extraAxesOf(profile);
  const n = options.extraAxes;
  if (n == null || !Number.isFinite(n)) return profile.axes;
  const kept = extra.slice(0, Math.max(0, Math.min(extra.length, Math.floor(n))));
  return profile.axes.filter((axis) => MAIN.includes(axis) || kept.includes(axis));
}

/** The choices of the axis count: 3 (X, Y, Z) up to every axis of the model. */
export function axisCounts(profile: Pick<ProfileInfo, "axes">): number[] {
  const main = profile.axes.filter((axis) => MAIN.includes(axis)).length;
  return Array.from({ length: extraAxesOf(profile).length + 1 }, (_, i) => main + i);
}
