// A bench cell in 3D: the camera is drawn where its calibration says it hangs, the belt runs
// through the frame, and the camera's post stands on free ground.
import * as THREE from "three";
import { describe, expect, it } from "vitest";
import type { CellBelt, CellCamera, Xy } from "../cellmap/model";
import { buildBeltHandles, gripOf } from "./beltHandles";
import { BENCH, buildAimedCamera, buildBenchConveyor, throughFrames } from "./benchCell";
import { cameraPose } from "./cameraPose";
import { runConveyor, SIZES } from "./cellEquipment";
import { beltGround, frameGround } from "./robotFrame";

const SIZE: [number, number] = [1280, 720];
/** The picture's border as the core gives it: 6 points a side, clockwise from the top left. */
function outlineOf(toTable: (p: Xy) => Xy, [w, h] = SIZE): Xy[] {
  const corners: Xy[] = [[0, 0], [w, 0], [w, h], [0, h]];
  return corners.flatMap((a, i) => {
    const b = corners[(i + 1) % 4];
    return [0, 1, 2, 3, 4, 5].map((n) => toTable([a[0] + ((b[0] - a[0]) * n) / 6, a[1] + ((b[1] - a[1]) * n) / 6]));
  });
}
/** What a camera at `from`, looking along `look`, sees on the table. */
function pictureOf(from: THREE.Vector3, look: THREE.Vector3, focal: number, mirrored = false): Xy[] {
  const right = look.clone().cross(new THREE.Vector3(0, 0, 1)).normalize();
  const down = look.clone().cross(right);
  return outlineOf(([u, v]) => {
    const ray = look.clone().multiplyScalar(focal).addScaledVector(right, (mirrored ? -1 : 1) * (u - 640)).addScaledVector(down, v - 360);
    const k = -from.z / ray.z;
    return [from.x + k * ray.x, from.y + k * ray.y];
  });
}
const near = (v: THREE.Vector3, w: THREE.Vector3) => expect(v.distanceTo(w)).toBeLessThan(1e-6);

describe("where a camera hangs", () => {
  it("is found from the picture's corners, its lens too", () => {
    const from = new THREE.Vector3(40, -500, 320);
    const look = new THREE.Vector3(0.2, 0.7, -1).normalize();
    for (const mirrored of [false, true]) {
      const pose = cameraPose(pictureOf(from, look, 1000, mirrored), SIZE)!;
      near(new THREE.Vector3(pose.x, pose.y, pose.height), from);
      near(pose.look, look);
      expect(pose.fov).toBeCloseTo(2 * THREE.MathUtils.radToDeg(Math.atan(0.64)), 6);
    }
  });

  it("fits a webcam calibrated with a board and a tool along the belt", () => {
    const m = [
      [-0.3162260966395125, -0.02244451035074875, 230.90557875877232],
      [-0.0008453726007404353, 0.5570501663276022, -440.73442710685873],
      [-2.6576198490707107e-5, -0.0007939448970043048, 1.295139571483897],
    ];
    const map = ([u, v]: Xy): Xy => {
      const [x, y, w] = m.map((r) => r[0] * u + r[1] * v + r[2]);
      return [x / w, y / w];
    };
    const pose = cameraPose(outlineOf(map), SIZE)!;
    // In front of the frame, about 200 mm over the belt, looking 30 degrees towards the robot.
    expect(Math.abs(pose.x - 29)).toBeLessThan(3);
    expect(Math.abs(pose.y + 357)).toBeLessThan(5);
    expect(Math.abs(pose.height - 199)).toBeLessThan(5);
    expect(THREE.MathUtils.radToDeg(Math.acos(-pose.look.z))).toBeCloseTo(30, 0);
    expect(pose.look.y).toBeGreaterThan(0.45);
  });

  it("is not guessed for a camera looking straight down, or without the picture's size", () => {
    expect(cameraPose(outlineOf(([u, v]) => [0.3 * u - 190, -0.3 * v + 108]), SIZE)).toBeNull();
    expect(cameraPose(pictureOf(new THREE.Vector3(0, 0, 500), new THREE.Vector3(0.05, 0, -1).normalize(), 1000), SIZE)).toBeNull();
    expect(cameraPose(pictureOf(new THREE.Vector3(0, 0, 500), new THREE.Vector3(0.6, 0, -1).normalize(), 1000), null)).toBeNull();
    expect(cameraPose([[0, 0], [0, 0], [0, 0], [0, 0]], SIZE)).toBeNull();
  });
});

const belt: CellBelt = { job: "Job 1", list: "Parts", camera: true, widthSet: false, origin: [0, 0], direction: [0, 1], speed: 98, band: [[111, -345], [111, 160], [-54, 160], [-54, -345]] };
const x2 = { profile: "delta-x-2", place: { x: 0, y: 0, turn: 0 } };

describe("a bench conveyor", () => {
  it("runs out of the frame at both ends, its belt's top where parts lie", () => {
    const [through] = throughFrames([belt], frameGround([x2]));
    const ys = through.band.map((p) => p[1]);
    expect([Math.min(...ys), Math.max(...ys)]).toEqual([-265 - BENCH.beyond, 225 + BENCH.beyond]);
    const conveyor = buildBenchConveyor(through, -300, null, -462);
    conveyor.updateMatrixWorld(true);
    const box = new THREE.Box3().setFromObject(conveyor, true);
    expect(box.max.z).toBeCloseTo(-300 + 0.2, 1);
    expect(box.min.z).toBeCloseTo(-462, 6);
    expect(box.max.x).toBeCloseTo(111 + 1 + BENCH.rail, 6);
    expect(box.min.x).toBeCloseTo(-54 - 1 - BENCH.rail, 6);
    expect(box.max.y).toBeCloseTo(325, 0);
    runConveyor(conveyor, 50);
    expect(conveyor.children.find((c) => c.userData.cell === "cleats")!.position.x).toBe(50 % SIZES.cleatGap);
  });

  it("is left alone beside a frame", () => {
    const beside = { ...belt, band: belt.band.map(([x, y]): Xy => [x + 600, y]) };
    const ys = throughFrames([beside], frameGround([x2]))[0].band.map((p) => p[1]);
    expect([Math.min(...ys), Math.max(...ys)]).toEqual([-345, 160]);
  });

  it("ends where someone set it, though that is inside the frame", () => {
    const set = { ...belt, drawn: { shift: 0, to: 160 } };
    const ys = throughFrames([set], frameGround([x2]))[0].band.map((p) => p[1]);
    expect([Math.min(...ys), Math.max(...ys)]).toEqual([-265 - BENCH.beyond, 160]);
  });

  it("is dragged sideways by its body and along by the arrows over its ends", () => {
    const conveyor = new THREE.Group();
    const { group, targets } = buildBeltHandles(belt, -300, new THREE.Color("#2563eb"), conveyor);
    expect(targets.map((t) => gripOf(t.key))).toEqual([
      { job: "Job 1", grip: "shift" },
      { job: "Job 1", grip: "from" },
      { job: "Job 1", grip: "to" },
    ]);
    expect(targets[0].object).toBe(conveyor);
    expect(targets.map((t) => t.line?.value)).toEqual([0, -345, 160]);
    near(group.children[1].position, new THREE.Vector3(28.5, 160, -300));
    expect(gripOf("from:Line: 2")).toEqual({ grip: "from", job: "Line: 2" });
  });
});

describe("a camera at a slant", () => {
  it("is drawn at its lens, its post clear of the frame and the belt", () => {
    const from = new THREE.Vector3(29, -357, 199);
    const look = new THREE.Vector3(0, 0.5, -Math.sqrt(0.75));
    const outline = pictureOf(from, look, 720);
    const camera: CellCamera = { camera: "usb", jobs: ["Job 1"], outline, regions: [] };
    const taken = [...frameGround([x2]), ...beltGround(throughFrames([belt], frameGround([x2])))];
    const group = buildAimedCamera(camera, cameraPose(outline, SIZE)!, -300, new THREE.Color("#555"), -462, taken);
    group.updateMatrixWorld(true);
    const head = group.getObjectByName("cameraHead")!;
    near(head.position, new THREE.Vector3(29, -357, -101));
    near(new THREE.Vector3(0, 0, 1).applyQuaternion(head.quaternion), look);
    const post = new THREE.Box3().setFromObject(group.getObjectByName("cameraPost")!, true);
    expect(post.min.z).toBeCloseTo(-462, 6);
    for (const t of taken) {
      expect(post.min.x >= t.xMax || post.max.x <= t.xMin || post.min.y >= t.yMax || post.max.y <= t.yMin).toBe(true);
    }
  });
});
