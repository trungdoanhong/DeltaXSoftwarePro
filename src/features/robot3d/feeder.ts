// The offline classroom and the live workspace use the same equipment and tray coordinates.
import * as THREE from "three";
import { FEEDER_TABLE_Z as z, feederSlots, type FeederTray } from "../templates/feeder";

export function buildFeeder() {
  const base = new THREE.Group();
  const steel = 0x8398af;
  function box(parent: THREE.Group, size: number[], position: number[], color: number) {
    const b = new THREE.Mesh(new THREE.BoxGeometry(...size),
      new THREE.MeshStandardMaterial({ color, roughness: .64, metalness: .18 }));
    b.position.fromArray(position);
    parent.add(b);
    return b;
  }
  // Feeder on four elastomer mounts. The virtual sensor stays fixed to its own post.
  for (const x of [-78, 78]) for (const y of [-53, 53]) box(base, [20, 20, 27], [x, y, z - 27], 0x334458);
  const bed = new THREE.Group();
  base.add(bed);
  box(bed, [196, 144, 14], [0, 0, z - 7], 0x334457);
  for (const x of [-99, 99]) box(bed, [4, 150, 20], [x, 0, z - 4], steel);
  for (const y of [-73, 73]) box(bed, [196, 4, 20], [0, y, z - 4], steel);
  const tray = box(base, [1, 1, 38], [0, 0, z - 21], 0x52637a);
  const holes = Array.from({ length: 8 }, () => box(base, [38, 19, 2], [0, 0, z - 1], 0x1e3349));
  const pieces = Array.from({ length: 12 }, () => box(base, [32, 12, 3], [0, 0, 0], 0x1376ff));
  function update(spec: FeederTray, parts: readonly { x: number; y: number; z: number; w: number }[], shake = 0) {
    const { rows, columns, pitch } = spec;
    tray.scale.set((columns - 1) * pitch + 55, (rows - 1) * 36 + 35, 1);
    tray.position.set(spec.offset, -116 - (rows - 1) * 18, z - 21);
    const points = feederSlots(spec);
    holes.forEach((h, i) => {
      h.visible = !!points[i];
      if (points[i]) h.position.set(points[i].x, points[i].y, z - 1);
    });
    bed.position.x = shake;
    pieces.forEach((p, i) => {
      const part = parts[i];
      p.visible = !!part;
      if (!part) return;
      p.position.set(part.x, part.y, part.z - 1.5);
      p.rotation.z = THREE.MathUtils.degToRad(part.w);
    });
  }
  return { group: base, update };
}
