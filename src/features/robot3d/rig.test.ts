// The 3D robot's pose: the arm angles agree with the core's kinematics, and the models' rods
// stay joined to the arms and the platform wherever the platform goes.
import { describe, expect, it } from "vitest";
import builtin from "../../api/mock/devices/profiles.json";
import type { ProfileInfo } from "../../api/types";
import { MODEL_FILES } from "./models";
import { apply, armAngles, platformAt, pose, readRig, type DeltaRig, type Vec3 } from "./rig";

const profiles = builtin as ProfileInfo[];

const files = import.meta.glob<string>("./models/*.glb", { query: "?inline", import: "default", eager: true });

/** The rig a model file carries, read the way three.js would (scene extras). */
function rigOf(file: string): DeltaRig {
  const data = files[`./models/${file}`];
  expect(data, file).toBeDefined();
  const bytes = Uint8Array.from(atob(data.slice(data.indexOf(",") + 1)), (c) => c.charCodeAt(0));
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  expect(view.getUint32(0, true)).toBe(0x46546c67); // "glTF"
  const jsonLength = view.getUint32(12, true);
  const json = JSON.parse(new TextDecoder().decode(bytes.subarray(20, 20 + jsonLength)));
  const rig = readRig(json.scenes[json.scene ?? 0].extras);
  expect(rig).not.toBeNull();
  return rig!;
}

const near = (a: Vec3, b: Vec3, tolerance: number) => Math.hypot(a[0] - b[0], a[1] - b[1], a[2] - b[2]) <= tolerance;

describe("arm angles", () => {
  it("match the Delta X 3 reference: all arms at 0° and at 10°", () => {
    const x3 = profiles.find((p) => p.id === "delta-x-3")!.geometry!;
    const at = (z: number) => armAngles(x3, platformAt({ x: 0, y: 0, z }, x3.zOffset))!;
    for (const theta of at(-360.46)) expect(theta).toBeCloseTo(0, 1);
    for (const theta of at(-382.37)) expect(theta).toBeCloseTo(10, 1);
  });

  it("match the Delta X 2 home angle at its home position", () => {
    const x2 = profiles.find((p) => p.id === "delta-x-2")!.geometry!;
    for (const theta of armAngles(x2, platformAt({ x: 0, y: 0, z: -237.99 }, x2.zOffset))!) expect(theta).toBeCloseTo(-33.47, 1);
  });

  it("turn arm 1 (towards −Y) down when the platform goes towards +Y", () => {
    const x3 = profiles.find((p) => p.id === "delta-x-3")!.geometry!;
    const [t1, t2, t3] = armAngles(x3, [0, 80, -300])!;
    expect(t1).toBeGreaterThan(t2);
    expect(t2).toBeCloseTo(t3, 6);
  });

  it("are null out of reach", () => {
    const x3 = profiles.find((p) => p.id === "delta-x-3")!.geometry!;
    expect(armAngles(x3, [0, 0, -900])).toBeNull();
    expect(armAngles(x3, [Number.NaN, 0, -300])).toBeNull();
  });
});

describe("the robot models", () => {
  it("exist for every robot profile with an arm geometry", () => {
    const withGeometry = profiles.filter((p) => p.kind === "robot" && p.geometry).map((p) => p.id);
    expect(Object.keys(MODEL_FILES).sort()).toEqual(withGeometry.sort());
  });

  for (const [id, file] of Object.entries(MODEL_FILES)) {
    describe(id, () => {
      const rig = rigOf(file);
      const profile = profiles.find((p) => p.id === id)!.geometry!;

      it("are drawn with the profile's arm lengths", () => {
        expect(rig.geometry.rf).toBeCloseTo(profile.rf, 0);
        expect(Math.abs(rig.geometry.re - profile.re)).toBeLessThan(1);
        expect(Math.abs(rig.geometry.e - profile.e)).toBeLessThan(2);
        expect(rig.arms.map((a) => a.arm).sort()).toEqual([0, 1, 2]);
        expect(rig.rods).toHaveLength(6);
      });

      it("stay as drawn in the drawn pose", () => {
        const posed = pose(rig, rig.platform0)!;
        for (const m of posed.nodes.values()) {
          [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1].forEach((v, i) => expect(Math.abs(m[i] - v)).toBeLessThan(i >= 12 ? 0.5 : 0.005));
        }
        // Within 0.05°: the arm lengths measured on the CAD differ by a few hundredths of a mm.
        posed.theta.forEach((t, k) => expect(t).toBeCloseTo(rig.theta0[k], 1));
      });

      it("keep every rod joined to its arm and to the platform", () => {
        const [, , z0] = rig.platform0;
        const places: Vec3[] = [
          [0, 0, z0 - 60],
          [120, 0, z0 - 40],
          [0, -120, z0 - 40],
          [-90, 70, z0 - 80],
          [60, 90, z0 - 10],
        ];
        for (const place of places) {
          const posed = pose(rig, place);
          expect(posed, `${place}`).not.toBeNull();
          const move: Vec3 = [place[0] - rig.platform0[0], place[1] - rig.platform0[1], place[2] - rig.platform0[2]];
          for (const rod of rig.rods) {
            const m = posed!.nodes.get(rod.node)!;
            const arm = rig.arms.find((a) => a.arm === rod.arm)!;
            // The top ball rides on the arm; the bottom one on the platform.
            expect(near(apply(m, rod.top), apply(posed!.nodes.get(arm.node)!, rod.top), 1e-6)).toBe(true);
            const bottom: Vec3 = [rod.bottom[0] + move[0], rod.bottom[1] + move[1], rod.bottom[2] + move[2]];
            expect(near(apply(m, rod.bottom), bottom, 0.25), `${rod.node} at ${place}`).toBe(true);
          }
        }
      });

      it("keep the wrist shaft joined to the base and to the platform", () => {
        for (const shaft of rig.shafts ?? []) {
          const place: Vec3 = [rig.platform0[0] + 80, rig.platform0[1] - 60, rig.platform0[2] - 50];
          const posed = pose(rig, place)!;
          const move: Vec3 = [place[0] - rig.platform0[0], place[1] - rig.platform0[1], place[2] - rig.platform0[2]];
          const upper = posed.nodes.get(shaft.upper)!;
          const lower = posed.nodes.get(shaft.lower)!;
          const bottom: Vec3 = [shaft.bottom[0] + move[0], shaft.bottom[1] + move[1], shaft.bottom[2] + move[2]];
          // The upper half turns about the joint on the base; the lower one rides on the platform.
          expect(near(apply(upper, shaft.top), shaft.top, 1e-6)).toBe(true);
          expect(near(apply(lower, shaft.bottom), bottom, 1e-6)).toBe(true);
          // Both halves point from one joint to the other.
          const along = (m: number[]): Vec3 => {
            const [x, y, z] = apply(m, shaft.bottom).map((v, i) => v - apply(m, shaft.top)[i]);
            const l = Math.hypot(x, y, z);
            return [x / l, y / l, z / l];
          };
          const d: Vec3 = [bottom[0] - shaft.top[0], bottom[1] - shaft.top[1], bottom[2] - shaft.top[2]];
          const l = Math.hypot(...d);
          expect(near(along(upper), [d[0] / l, d[1] / l, d[2] / l], 1e-9)).toBe(true);
          expect(near(along(lower), [d[0] / l, d[1] / l, d[2] / l], 1e-9)).toBe(true);
        }
      });

      it("carry the parts of a wrist axis with the platform", () => {
        const place: Vec3 = [rig.platform0[0] - 70, rig.platform0[1] + 40, rig.platform0[2] - 30];
        const posed = pose(rig, place)!;
        for (const part of rig.axisParts ?? []) {
          expect(["w", "u", "v"]).toContain(part.axis);
          expect(posed.nodes.get(part.node)).toEqual(posed.nodes.get("platform"));
        }
      });

      it("cannot be posed out of reach", () => {
        expect(pose(rig, [0, 0, -2000])).toBeNull();
      });
    });
  }
});
