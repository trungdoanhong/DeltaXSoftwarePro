// The grips of a belt while the cell is being edited: an arrow over each end, dragged to make
// the belt longer or shorter. The belt itself is dragged sideways. Display only.
// OWNER: ui-robot3d.
import * as THREE from "three";
import { beltGrips, type BeltGrip } from "../cellmap/beltDrawing";
import type { CellBelt } from "../cellmap/model";
import type { DragTarget } from "./drag";

const HANDLE = { radius: 13, tip: 26, gap: 8, over: 24, reach: 70, tall: 60 } as const;

/** The key of a belt's grip among the drag targets, and back. */
export const gripKey = (job: string, grip: BeltGrip) => `${grip}:${job}`;
export function gripOf(key: string | number): { job: string; grip: BeltGrip } {
  const text = String(key);
  const at = text.indexOf(":");
  return { grip: text.slice(0, at) as BeltGrip, job: text.slice(at + 1) };
}

/**
 * The arrows over both ends of a belt whose top is at `top`, and every target of the belt:
 * `conveyor` (its drawing) moves across the way it runs, each arrow along it.
 */
export function buildBeltHandles(belt: CellBelt, top: number, colour: THREE.Color, conveyor: THREE.Object3D): { group: THREE.Group; targets: DragTarget[] } {
  const group = new THREE.Group();
  group.name = `beltHandles:${belt.job}`;
  group.userData = { cell: "beltHandles", job: belt.job };
  const targets: DragTarget[] = [];
  const across = belt.band.map((p) => -p[0] * belt.direction[1] + p[1] * belt.direction[0]);
  const width = Math.max(...across) - Math.min(...across);
  for (const { grip, at, way, value } of beltGrips(belt)) {
    const target = { kind: "belt" as const, key: gripKey(belt.job, grip), planeZ: top, start: at, line: { way, value } };
    if (grip === "shift") {
      targets.push({ ...target, object: conveyor });
      continue;
    }
    const handle = new THREE.Group();
    handle.position.set(at[0], at[1], top);
    handle.rotation.z = Math.atan2(way[1], way[0]);
    const look = new THREE.MeshBasicMaterial({ color: colour });
    for (const side of [-1, 1]) {
      const tip = new THREE.Mesh(new THREE.ConeGeometry(HANDLE.radius, HANDLE.tip, 24), look);
      tip.rotation.z = (-side * Math.PI) / 2;
      tip.position.set(side * (HANDLE.gap / 2 + HANDLE.tip / 2), 0, HANDLE.over);
      handle.add(tip);
    }
    // The whole end of the belt takes the press, not the arrow alone: a finger is wide.
    const hit = new THREE.Mesh(
      new THREE.BoxGeometry(HANDLE.reach, width + 40, HANDLE.tall),
      new THREE.MeshBasicMaterial({ transparent: true, opacity: 0, depthWrite: false }),
    );
    hit.position.z = HANDLE.over - 10;
    handle.add(hit);
    group.add(handle);
    targets.push({ ...target, object: handle });
  }
  return { group, targets };
}
