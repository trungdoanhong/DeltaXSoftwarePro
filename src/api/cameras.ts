// What a camera's id says: the core's `CameraKind::of`, in one place for the interface.
import type { CameraKind } from "./types";

const KINDS: Record<string, CameraKind> = {
  usb: "usb",
  sim: "simulated",
  file: "file",
  depth: "file",
  folder: "folder",
  gige: "industrial",
  u3v: "industrial",
  "3d": "network",
};

/** The kind of camera `id` names, `rest` without its prefix, and whether its pictures have depth. */
export function cameraOf(id: string): { kind: CameraKind; rest: string; depth: boolean } {
  const at = id.indexOf(":");
  const prefix = at < 0 ? id : id.slice(0, at);
  const known = at < 0 ? (id === "sim" ? "simulated" : undefined) : KINDS[prefix];
  return {
    kind: known ?? "usb",
    rest: known && at >= 0 ? id.slice(at + 1) : id,
    depth: id === "sim:bin" || (at >= 0 && (prefix === "depth" || prefix === "3d")),
  };
}
