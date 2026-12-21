import { useEffect, useRef, useState } from "react";
import * as THREE from "three";
import { CSS2DObject } from "three/addons/renderers/CSS2DRenderer.js";
import { useT } from "../../i18n";
import { createSurface } from "../robot3d/sceneSurface";
import { readRig, pose, platformAt, type DeltaRig } from "../robot3d/rig";
import { loadModel, fitTool, showFitted, disposeTree } from "../robot3d/robotModel";
import { modelUrl } from "../robot3d/models";
import { FEEDER_PROFILE, FEEDER_TABLE_Z as z } from "../templates/plan";
import { batch, slots, type Lab, type Pose, type View } from "./lab";
import "../robot3d/robot3d.css";

export function visibleParts(s: Lab) {
  if (s.queue[0]?.phase !== "shake") return s.parts;
  const t = Math.min(1, s.elapsed / s.queue[0].duration);
  const target = batch(s.mirror);
  return s.parts.map((p, i) => {
    const a = t * t * (3 - 2 * t);
    const pulse = Math.sin(t * Math.PI * 16 + i) * Math.sin(t * Math.PI);
    // Two preselected layouts. Stagger the bars while dispersing, then damp the motion.
    return { x: p.x + (target[i].x - p.x) * a + pulse * 4,
      y: p.y + Math.sin(t * Math.PI) * [-17, 28, -10][i] + pulse * 2,
      z: p.z + Math.abs(pulse), w: p.w + (target[i].w - p.w) * a + 6 * pulse };
  });
}

function mount(el: HTMLElement, initial: Lab, offset: number, names: string[], fallback: () => void) {
  let state = initial;
  let closed = false;
  let robot: THREE.Object3D | undefined;
  let rig: DeltaRig | null = null;
  let view: View | undefined;
  const surface = createSurface(el, names[0], draw, reset, true);
  if (!surface) return null;
  const { scene, camera, controls, renderer, labels, wake } = surface;
  const base = new THREE.Group();
  const tool = new THREE.Group();
  scene.add(base, tool);
  const steel = 0x8398af;
  function box(parent: THREE.Group, size: number[], position: number[], color: number) {
    const b = new THREE.Mesh(new THREE.BoxGeometry(...size),
      new THREE.MeshStandardMaterial({ color, roughness: .64, metalness: .18 }));
    b.position.fromArray(position);
    parent.add(b);
    return b;
  }
  function label(name: string, x: number, y: number, h: number) {
    const span = document.createElement("span");
    span.textContent = name;
    span.className = "ac-tag";
    const tag = new CSS2DObject(span);
    tag.position.set(x, y, h);
    base.add(tag);
    return tag;
  }
  const tags = [label(names[0], -192, -90, -45), label(names[1], 176, 123, z + 200),
    label(names[2], -130, 0, z + 4), label(names[3], 100, -145, z + 6)];
  box(base, [550, 485, 18], [0, -30, z - 49], 0xabbaca);
  for (const x of [-246, 246]) {
    box(base, [22, 22, 797], [x, 183, z + 358], steel);
    box(base, [22, 390, 22], [x, 0, 52], steel);
  }
  box(base, [516, 35, 22], [0, 0, 52], steel);
  for (const y of [-66, 66]) box(base, [174, 20, 18], [0, y, 32], steel);
  // Feeder on four elastomer mounts. The virtual sensor stays fixed to its own post.
  for (const x of [-78, 78]) for (const y of [-53, 53]) box(base, [20, 20, 27], [x, y, z - 27], 0x334458);
  const bed = new THREE.Group();
  base.add(bed);
  box(bed, [196, 144, 14], [0, 0, z - 7], 0x334457);
  for (const x of [-99, 99]) box(bed, [4, 150, 20], [x, 0, z - 4], steel);
  for (const y of [-73, 73]) box(bed, [196, 4, 20], [0, y, z - 4], steel);
  box(base, [12, 12, 244], [145, 115, z + 82], steel);
  box(base, [72, 12, 10], [112, 115, z + 201], steel);
  const sensor = new THREE.Group();
  base.add(sensor);
  sensor.position.set(84, 110, z + 184);
  sensor.quaternion.setFromUnitVectors(new THREE.Vector3(0, 0, 1), new THREE.Vector3(84, 110, 184).normalize());
  box(sensor, [43, 35, 36], [0, 0, 0], 0x1862ad);
  box(sensor, [23, 23, 16], [0, 0, -26], 0x192732);
  const lens = new THREE.Vector3(0, 0, -34).applyQuaternion(sensor.quaternion).add(sensor.position);
  const rays = [-1, 1].flatMap(x => [-1, 1].flatMap(y => [lens, new THREE.Vector3(x * 85, y * 50, z + 1)]));
  base.add(new THREE.LineSegments(new THREE.BufferGeometry().setFromPoints(rays),
    new THREE.LineBasicMaterial({ color: 0x06b6d4, transparent: true, opacity: .55 })));
  const tray = box(base, [1, 1, 38], [0, 0, z - 21], 0x52637a);
  const holes = Array.from({ length: 8 }, () => box(base, [38, 19, 2], [0, 0, z - 1], 0x1e3349));
  const pieces = Array.from({ length: 12 }, () => box(base, [32, 12, 3], [0, 0, 0], 0x1376ff));
  fitTool(tool, "vacuum", 48, offset, 0);
  box(tool, [27, 4, 4], [0, 0, 10], 0xee9919);
  loadModel(modelUrl(FEEDER_PROFILE)!).then(gltf => {
    if (closed) return;
    rig = readRig(gltf.scene.userData);
    if (!rig) return fallback();
    robot = gltf.scene.clone(true);
    showFitted(robot, rig, ["x", "y", "z", "w"]);
    scene.add(robot);
    wake();
  }).catch(() => { if (!closed) fallback(); });

  function reset() {
    const wide = state.view === "cell";
    const close = state.view === "tray";
    controls.target.set(0, wide ? 0 : close ? -130 : -45, wide ? -305 : z + (close ? 5 : 37));
    const direction = wide ? [820, -1640, 630] : close ? [20, -256, 462] : [145, -375, 442];
    camera.position.fromArray(direction).multiplyScalar(1 / Math.min(1, camera.aspect)).add(controls.target);
    controls.update();
    wake();
  }

  function draw() {
    if (view !== state.view) {
      view = state.view;
      reset();
    }
    const { tip, rows, columns, pitch } = state;
    tags.forEach(tag => { tag.visible = view === "cell"; });
    tray.scale.set((columns - 1) * pitch + 55, (rows - 1) * 36 + 35, 1);
    tray.position.set(state.offset, -116 - (rows - 1) * 18, z - 21);
    const points = slots(state);
    holes.forEach((h, i) => {
      h.visible = !!points[i];
      if (points[i]) h.position.set(points[i].x, points[i].y, z - 1);
    });
    bed.position.x = state.queue[0]?.phase === "shake" ? Math.sin(state.elapsed / 18) * 1.8 : 0;
    const parts: Pose[] = [...visibleParts(state), ...state.placed, ...(state.held ? [tip] : [])];
    pieces.forEach((p, i) => {
      const part = parts[i];
      p.visible = !!part;
      if (!part) return;
      p.position.set(part.x, part.y, part.z - 1.5);
      p.rotation.z = THREE.MathUtils.degToRad(part.w);
    });
    tool.position.set(tip.x, tip.y, tip.z);
    tool.rotation.z = THREE.MathUtils.degToRad(tip.w);
    if (rig && robot) {
      const frame = pose(rig, platformAt(tip, offset));
      if (frame) for (const [name, matrix] of frame.nodes) {
        const node = robot.getObjectByName(name);
        if (!node) continue;
        node.matrixAutoUpdate = false;
        node.matrix.fromArray(matrix);
        node.matrixWorldNeedsUpdate = true;
      }
    }
    controls.update();
    renderer.render(scene, camera);
    labels.render(scene, camera);
  }
  return {
    sync(next: Lab) { state = next; wake(); },
    dispose() {
      closed = true;
      if (robot) scene.remove(robot); // Geometry belongs to the model cache.
      disposeTree(base);
      disposeTree(tool);
      surface.dispose();
    },
  };
}

export function Station({ lab, offset }: { lab: Lab; offset: number }) {
  const el = useRef<HTMLDivElement>(null);
  const scene = useRef<ReturnType<typeof mount>>(null);
  const [failed, setFailed] = useState(false);
  const t = useT();
  const names = ["robot", "camera", "table", "tray"].map(k => t("ac." + k));
  const key = names.join("/");
  useEffect(() => {
    scene.current = mount(el.current!, lab, offset, names, () => setFailed(true));
    if (!scene.current) setFailed(true);
    return () => scene.current?.dispose();
  }, [offset, key]);
  useEffect(() => scene.current?.sync(lab), [lab]);
  return <div className="ac-stage" ref={el}>{failed && <p className="ac-fallback">{t("ac.fallback")}</p>}</div>;
}
