// A robot's model in the 3D view: loaded once per file, its fitted axes shown, how far its
// wrist hangs, its tool drawn with the tip where the robot reports. OWNER: ui-robot3d.
import * as THREE from "three";
import { GLTFLoader, type GLTF } from "three/addons/loaders/GLTFLoader.js";
import { CSS2DObject } from "three/addons/renderers/CSS2DRenderer.js";
import type { Axis } from "../../api/types";
import { buildEffector } from "./cellEquipment";
import type { DeltaRig } from "./rig";

const models = new Map<string, Promise<GLTF>>();
export function loadModel(url: string): Promise<GLTF> {
  let model = models.get(url);
  if (!model) {
    model = new GLTFLoader().loadAsync(url);
    model.catch(() => models.delete(url));
    models.set(url, model);
  }
  return model;
}

/** Hide the parts of the axes the robot has not fitted: the shafts turn W, the others say. */
export function showFitted(robot: THREE.Object3D, rig: DeltaRig, axes: readonly Axis[]) {
  const parts = [
    ...(rig.shafts ?? []).flatMap((shaft) => [shaft.upper, shaft.lower].map((node) => ({ node, axis: "w" as Axis }))),
    ...(rig.axisParts ?? []),
  ];
  for (const { node, axis } of parts) {
    const object = robot.getObjectByName(node);
    if (object) object.visible = axes.includes(axis);
  }
}

/** How far each wrist axis's bodies hang below the platform's joints, measured resting. */
export function wristDepths(robot: THREE.Object3D, rig: DeltaRig): Map<Axis, number> {
  const depths = new Map<Axis, number>();
  for (const { node, axis } of rig.axisParts ?? []) {
    const object = robot.getObjectByName(node);
    if (!object) continue;
    const box = new THREE.Box3().setFromObject(object);
    if (box.isEmpty()) continue;
    const depth = rig.platform0[2] - box.min.z;
    if (depth > (depths.get(axis) ?? 0)) depths.set(axis, depth);
  }
  return depths;
}

/** How far the wrist's fitted axes hang below the platform's joints. */
export function hangOf(depths: ReadonlyMap<Axis, number>, axes: readonly Axis[]): number {
  return Math.max(0, ...axes.map((axis) => depths.get(axis) ?? 0));
}

/** A tool drawn at `tool`: its tip at the point, a rod up to the wrist or the platform. */
export function fitTool(tool: THREE.Object3D, effector: string | null | undefined, length: number, drop: number, hang: number) {
  for (const child of [...tool.children]) {
    if (child.userData.cell !== "effector" && child.userData.cell !== "stub") continue;
    tool.remove(child);
    disposeTree(child);
  }
  tool.add(buildEffector(effector, length));
  const rod = drop - hang - length;
  if (rod > 5) {
    const stub = new THREE.Mesh(
      new THREE.CylinderGeometry(6, 6, rod, 24),
      new THREE.MeshStandardMaterial({ color: 0x8b8f96, metalness: 0.6, roughness: 0.35 }),
    );
    stub.userData = { cell: "stub" };
    stub.rotation.x = Math.PI / 2;
    stub.position.z = length + rod / 2;
    tool.add(stub);
  }
}

/**
 * An arm's tool centre point, in the tool's group (origin at the tip, +Z up the tool to the
 * flange, Y turned over): a bracket from the flange's axis out to a tip off it, and the tool's
 * X Y Z axes at the tip (red, green, blue; Z points out of the flange). Taken out by
 * [`fitTool`] with the tool.
 */
export function addTcp(tool: THREE.Object3D, length: number, offset: readonly number[] | null, control = false, z = 0) {
  const size = control ? 145 : 40;
  const [ox, oy] = [offset?.[0] ?? 0, offset?.[1] ?? 0];
  const reach = Math.hypot(ox, oy);
  if (reach > 1) {
    // The flange is at (-ox, oy, length) here; the tool hangs below (0, 0, length).
    const bar = new THREE.Mesh(
      new THREE.BoxGeometry(reach, 12, 8),
      new THREE.MeshStandardMaterial({ color: 0x8b8f96, metalness: 0.6, roughness: 0.35 }),
    );
    bar.userData = { cell: "stub" };
    // Flush under the flange.
    bar.position.set(-ox / 2, oy / 2, length - 4);
    bar.rotation.z = Math.atan2(oy, -ox);
    tool.add(bar);
  }
  const axes = new THREE.AxesHelper(size);
  axes.position.z = z;
  axes.userData = { cell: "stub", tcpAxes: true };
  axes.scale.set(1, -1, -1);
  const material = axes.material as THREE.LineBasicMaterial;
  material.depthTest = false;
  material.transparent = true;
  axes.renderOrder = 11;
  if (control) {
    const marker = new THREE.Mesh(new THREE.ConeGeometry(13, 34, 16),
      new THREE.MeshBasicMaterial({ color: 0xff922b, depthTest: false, transparent: true }));
    marker.userData.axisLength = size;
    marker.visible = false;
    marker.renderOrder = 12;
    axes.add(marker);
  }
  tool.add(axes);
}

/** Take every child out of `group`, freeing what it holds. */
export function disposeTree(group: THREE.Object3D) {
  for (const child of [...group.children]) {
    child.traverse((node) => {
      const mesh = node as THREE.Mesh;
      mesh.geometry?.dispose();
      const material = mesh.material as THREE.Material | THREE.Material[] | undefined;
      if (Array.isArray(material)) material.forEach((m) => m.dispose());
      else material?.dispose();
      if (node instanceof CSS2DObject) node.element.remove();
    });
    group.remove(child);
  }
}
