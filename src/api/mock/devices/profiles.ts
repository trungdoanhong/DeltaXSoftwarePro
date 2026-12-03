// Device profiles of the mock backend: exactly the app's built-in profiles, exported from
// `profiles/*.toml` by the Rust registry into profiles.json. A test in deltax-protocol
// (`tests/ui_mock_profiles.rs`) fails when the file falls behind the profiles.
import type { EndEffectorKind, ProfileInfo } from "../../types";
import builtin from "./profiles.json";

export const DEFAULT_DEMO_MODEL = "delta-x-3";

export const mockProfiles: ProfileInfo[] = builtin as ProfileInfo[];

export function findProfile(id: string): ProfileInfo | undefined {
  return mockProfiles.find((p) => p.id === id);
}

/** Travel of the Slider X (mm), from its profile. */
export const SLIDER_TRAVEL_MM = findProfile("slider-x")?.travel?.max ?? 300;

/** `M360 E<n>` codes (docs/reference/devices/robot-x2.md, robot-x3.md). */
export const END_EFFECTOR_CODES: Partial<Record<EndEffectorKind, number>> = {
  vacuum: 0,
  gripper: 1,
  pen: 2,
  laser: 3,
  custom: 5,
};

export function endEffectorFromCode(code: number): EndEffectorKind | null {
  for (const [kind, value] of Object.entries(END_EFFECTOR_CODES)) {
    if (value === code) return kind as EndEffectorKind;
  }
  return null;
}
