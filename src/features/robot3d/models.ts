// The 3D model of each robot profile that has one. The files are made from the robots' CAD
// by scripts/models/build.sh, and the six-joint arm's from its URDF description by
// scripts/models/build_urdf.py; see scripts/models/README.md.
// OWNER: ui-robot3d.
import deltaX2 from "./models/delta-x-2.glb?url";
import deltaX3 from "./models/delta-x-3.glb?url";
import deltaXsD400 from "./models/delta-x-s-d400.glb?url";
import deltaXsD600 from "./models/delta-x-s-d600.glb?url";
import deltaXsD800 from "./models/delta-x-s-d800.glb?url";
import elbot from "../../../shared/robot3d/models/elbot.glb?url";

/** Model file (in ./models) of each delta robot profile. */
export const MODEL_FILES: Record<string, string> = {
  "delta-x-2": "delta-x-2.glb",
  "delta-x-3": "delta-x-3.glb",
  "delta-x-s-d400": "delta-x-s-d400.glb",
  "delta-x-s-d600": "delta-x-s-d600.glb",
  "delta-x-s-d800": "delta-x-s-d800.glb",
};

/** Model file (in shared/robot3d/models) of each six-joint arm profile. */
export const ARM_MODEL_FILES: Record<string, string> = {
  elbot: "elbot.glb",
};

const URLS: Record<string, string> = {
  "delta-x-2": deltaX2,
  "delta-x-3": deltaX3,
  "delta-x-s-d400": deltaXsD400,
  "delta-x-s-d600": deltaXsD600,
  "delta-x-s-d800": deltaXsD800,
  elbot,
};

/** Where the app loads the model of a profile from; null when the profile has none. */
export function modelUrl(profile: string): string | null {
  return URLS[profile] ?? null;
}
