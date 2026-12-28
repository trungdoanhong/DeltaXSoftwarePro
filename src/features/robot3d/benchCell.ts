// The machines of a small cell on a bench, around a robot in its kit frame: a slim conveyor of
// aluminium profile that runs through the frame, and a webcam where its calibration says it
// hangs (`cameraPose`). The machines of a cell on the floor are in `cellEquipment`. Display
// only. OWNER: ui-robot3d.
import * as THREE from "three";
import type { CellBelt, CellCamera, Xy } from "../cellmap/model";
import type { CameraPose } from "./cameraPose";
import { postWay, SIZES, stripOf, type Footprint } from "./cellEquipment";
import { cellLabel } from "./cellScene";
import { BENCH_DEPTH, PROFILE_BLACK, profileShape } from "./robotFrame";

/** Sizes of a bench conveyor, mm: two 20 mm profiles high, its feet under it. */
export const BENCH = {
  rail: 20,
  depth: BENCH_DEPTH,
  /** A belt runs out of a frame it crosses by this much at each end. */
  beyond: 100,
  legGap: 460,
} as const;

const matte = (colour: number, roughness = 0.8) => new THREE.MeshStandardMaterial({ color: colour, metalness: 0.05, roughness });
const profile = (colour = PROFILE_BLACK) => new THREE.MeshStandardMaterial({ color: colour, metalness: 0.35, roughness: 0.5 });

/** Belts that cross a frame made long enough to run out of it at both ends; an end someone set stays. */
export function throughFrames(belts: readonly CellBelt[], frames: readonly Footprint[]): CellBelt[] {
  return belts.map((belt) => {
    const strip = stripOf(belt.direction, belt.band);
    if (!strip) return belt;
    const { u, v, low, high } = strip;
    let { from, to } = strip;
    for (const f of frames) {
      const corners: Xy[] = [[f.xMin, f.yMin], [f.xMax, f.yMin], [f.xMax, f.yMax], [f.xMin, f.yMax]];
      const along = corners.map((p) => p[0] * u[0] + p[1] * u[1]);
      const across = corners.map((p) => p[0] * v[0] + p[1] * v[1]);
      if (Math.min(...across) >= high || Math.max(...across) <= low) continue;
      if (belt.drawn?.from == null) from = Math.min(from, Math.min(...along) - BENCH.beyond);
      if (belt.drawn?.to == null) to = Math.max(to, Math.max(...along) + BENCH.beyond);
    }
    const at = (a: number, c: number): Xy => [a * u[0] + c * v[0], a * u[1] + c * v[1]];
    return { ...belt, band: [at(from, low), at(to, low), at(to, high), at(from, high)] };
  });
}

/**
 * A slim conveyor under a belt's strip, its belt's top at `top`: a dark belt around two end
 * rollers, black profiles along both sides just under the belt's face, feet down to `ground`.
 * Its marks run with `runConveyor`, as those of `buildConveyor`.
 */
export function buildBenchConveyor(belt: CellBelt, top: number, name: string | null, ground: number): THREE.Group {
  const group = new THREE.Group();
  group.name = `conveyor:${belt.job}`;
  group.userData = { cell: "conveyor", job: belt.job };
  const strip = stripOf(belt.direction, belt.band);
  if (!strip) return group;
  const { u, v, from, to, low, high } = strip;
  const [length, width] = [to - from, high - low];
  const [a, c] = [(from + to) / 2, (low + high) / 2];
  group.position.set(a * u[0] + c * v[0], a * u[1] + c * v[1], 0);
  group.rotation.z = Math.atan2(u[1], u[0]);
  // In the group: X along the belt, Y across it.
  const r = (BENCH.depth - 7) / 2;
  const half = length / 2 - r;
  const loop = new THREE.Shape();
  loop.moveTo(-half, -r);
  loop.lineTo(half, -r);
  loop.absarc(half, 0, r, -Math.PI / 2, Math.PI / 2, false);
  loop.lineTo(-half, r);
  loop.absarc(-half, 0, r, Math.PI / 2, (3 * Math.PI) / 2, false);
  const band = new THREE.ExtrudeGeometry(loop, { depth: width, bevelEnabled: false, curveSegments: 16 });
  // Drawn upright, laid on its side: its height becomes Z, its depth Y.
  band.translate(0, 0, -width / 2).rotateX(Math.PI / 2);
  const face = new THREE.Mesh(band, matte(0x34373b, 0.9));
  face.position.z = top - r;
  group.add(face);

  const b = BENCH.rail;
  const black = profile();
  const capLength = 45;
  const rail = new THREE.ExtrudeGeometry(profileShape(b), { depth: Math.max(1, length - 2 * capLength), bevelEnabled: false });
  rail.translate(0, 0, -Math.max(1, length - 2 * capLength) / 2).rotateY(Math.PI / 2);
  const cap = new THREE.Shape();
  cap.moveTo(0, -b);
  cap.lineTo(capLength - b, -b);
  cap.absarc(capLength - b, 0, b, -Math.PI / 2, Math.PI / 2, false);
  cap.lineTo(0, b);
  cap.closePath();
  const plate = new THREE.ExtrudeGeometry(cap, { depth: b, bevelEnabled: false, curveSegments: 12 });
  plate.translate(0, 0, -b / 2).rotateX(Math.PI / 2);
  const dark = matte(0x1b1d20, 0.6);
  for (const side of [-1, 1]) {
    const y = side * (width / 2 + 1 + b / 2);
    for (const z of [top - 1 - b / 2, top - 1 - (3 * b) / 2]) {
      const mesh = new THREE.Mesh(rail, black);
      mesh.position.set(0, y, z);
      group.add(mesh);
    }
    for (const end of [-1, 1]) {
      const mesh = new THREE.Mesh(plate, dark);
      mesh.position.set(end * (length / 2 - capLength), y, top - 1 - b);
      if (end < 0) mesh.rotation.z = Math.PI;
      group.add(mesh);
    }
  }
  const legHeight = top - 1 - 2 * b - ground;
  const legs = Math.max(2, Math.ceil((length - 80) / BENCH.legGap) + 1);
  if (legHeight > 1) {
    const leg = new THREE.ExtrudeGeometry(profileShape(b), { depth: legHeight, bevelEnabled: false });
    for (let i = 0; i < legs; i++) {
      for (const side of [-1, 1]) {
        const mesh = new THREE.Mesh(leg, black);
        mesh.position.set(-length / 2 + 40 + ((length - 80) * i) / (legs - 1), side * (width / 2 + 1 + b / 2), ground);
        group.add(mesh);
      }
    }
  }
  // Thin marks across a plain belt: they show it run.
  const cleats = new THREE.Group();
  cleats.userData = { cell: "cleats", length };
  const mark = new THREE.BoxGeometry(1.5, Math.max(4, width - 4), 0.4);
  const paint = matte(0x50555b, 0.8);
  for (let x = -length / 2 + r; x <= length / 2 - r - SIZES.cleatGap; x += SIZES.cleatGap) {
    const mesh = new THREE.Mesh(mark, paint);
    mesh.position.set(x, 0, top);
    cleats.add(mesh);
  }
  group.add(cleats);
  const label = name ? cellLabel(name, "r3d-machine-label") : null;
  if (label) {
    label.position.set(-length / 2 + 60, (c >= 0 ? 1 : -1) * (width / 2 + b + 20), top + 10);
    group.add(label);
  }
  return group;
}

/**
 * A camera where it really hangs, its lens at `pose` over the table at `floor` and turned the
 * way it looks, with thin lines to the corners of its picture. What holds it is not known: a
 * post beside its line of sight, clear of what is `taken` on the ground, with an arm to it.
 */
export function buildAimedCamera(camera: CellCamera, pose: CameraPose, floor: number, colour: THREE.Color, ground: number, taken: readonly Footprint[]): THREE.Group {
  const group = new THREE.Group();
  group.name = `cameraBody:${camera.camera}`;
  group.userData = { cell: "cameraBody", aimed: true };
  const lens = new THREE.Vector3(pose.x, pose.y, floor + pose.height);
  const head = new THREE.Group();
  head.name = "cameraHead";
  head.position.copy(lens);
  // In the head: Z into the picture, the lens' front at 0. A mirrored picture turns no body.
  head.quaternion.setFromRotationMatrix(new THREE.Matrix4().makeBasis(pose.down.clone().cross(pose.look), pose.down, pose.look));
  const body = new THREE.Mesh(new THREE.BoxGeometry(44, 44, 34), matte(0x3a3f45, 0.5));
  body.position.z = -18 - 17;
  const barrel = new THREE.Mesh(new THREE.CylinderGeometry(13, 11, 18, 24).rotateX(Math.PI / 2), matte(0x16181b, 0.35));
  barrel.position.z = -9;
  head.add(body, barrel);
  group.add(head);

  const back = lens.clone().addScaledVector(pose.look, -35);
  const sideways: Xy[] = Math.abs(pose.look.x) > Math.abs(pose.look.y) ? [[0, 1], [0, -1]] : [[1, 0], [-1, 0]];
  const { side, reach } = postWay([back.x, back.y], sideways.map((way) => ({ side: way, reach: 140 })), taken);
  const b = BENCH.rail;
  const black = profile();
  const arm = new THREE.ExtrudeGeometry(profileShape(b), { depth: reach - b / 2, bevelEnabled: false });
  const armMesh = new THREE.Mesh(arm, black);
  armMesh.quaternion.setFromUnitVectors(new THREE.Vector3(0, 0, 1), new THREE.Vector3(side[0], side[1], 0));
  armMesh.position.copy(back);
  const post = new THREE.Mesh(new THREE.ExtrudeGeometry(profileShape(b), { depth: Math.max(1, back.z + b / 2 - ground), bevelEnabled: false }), black);
  post.name = "cameraPost";
  post.position.set(back.x + side[0] * reach, back.y + side[1] * reach, ground);
  group.add(armMesh, post);

  const n = camera.outline.length;
  const corners = n % 4 === 0 ? [0, 1, 2, 3].map((i) => camera.outline[(i * n) / 4]) : camera.outline;
  group.add(
    new THREE.LineSegments(
      new THREE.BufferGeometry().setFromPoints(corners.flatMap((p) => [lens, new THREE.Vector3(p[0], p[1], floor + 1)])),
      new THREE.LineBasicMaterial({ color: colour.clone(), transparent: true, opacity: 0.35 }),
    ),
  );
  return group;
}
