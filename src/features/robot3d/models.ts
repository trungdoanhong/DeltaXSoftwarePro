// The 3D model of each robot profile that has one. The files are made from the robots' CAD
// by scripts/models/build.sh; see scripts/models/README.md.
// OWNER: ui-robot3d.
import deltaX2 from "./models/delta-x-2.glb?url";
import deltaX3 from "./models/delta-x-3.glb?url";

/** Model file (in ./models) of each profile. */
export const MODEL_FILES: Record<string, string> = {
  "delta-x-2": "delta-x-2.glb",
  "delta-x-3": "delta-x-3.glb",
};

const URLS: Record<string, string> = {
  "delta-x-2": deltaX2,
  "delta-x-3": deltaX3,
};

/** Where the app loads the model of a profile from; null when the profile has none. */
export function modelUrl(profile: string): string | null {
  return URLS[profile] ?? null;
}
