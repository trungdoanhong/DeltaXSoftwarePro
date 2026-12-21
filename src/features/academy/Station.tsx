import { useEffect, useRef, useState } from "react";
import * as THREE from "three";
import { CSS2DObject } from "three/addons/renderers/CSS2DRenderer.js";
import { useT } from "../../i18n";
import { createSurface } from "../robot3d/sceneSurface";
import { readRig, pose, platformAt, type DeltaRig } from "../robot3d/rig";
import { loadModel, fitTool, showFitted, disposeTree } from "../robot3d/robotModel";
import { modelUrl } from "../robot3d/models";
import { FEEDER_PROFILE, FEEDER_TABLE_Z as z } from "../templates/plan";
import { buildPackingLine, type PackingScene } from "../robot3d/packingLine";
import { buildFeeder } from "../robot3d/feeder";
import { batch, type Lab, type View } from "./lab";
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

type StationState = Lab & { packing?: PackingScene };

function mount(el: HTMLElement, initial: StationState, offset: number, names: string[], fallback: () => void) {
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
  let line = initial.packing && buildPackingLine(initial.packing);
  const feeder = line ? null : buildFeeder();
  base.add(line?.group ?? feeder!.group);
  fitTool(tool, "vacuum", 48, offset, 0);
  const wrist = box(tool, [31, 4, 4], [12, 0, 10], 0xee9919);
  const grasp = new THREE.Mesh(new THREE.RingGeometry(17, 19, 48),
    new THREE.MeshBasicMaterial({ color: 0x10d4a8, side: THREE.DoubleSide }));
  base.add(grasp);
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
    const detail = state.view === "tool";
    controls.target.set(0, wide ? 0 : close ? -130 : -45, wide ? -305 : z + (close ? 5 : 37));
    if (detail) controls.target.set(0, -10, z + 72);
    const direction = detail ? [165, -258, 68] : wide ? [820, -1640, 630] : close ? [20, -256, 462] : [145, -375, 442];
    if (line && !wide) {
      controls.target.set(0, -68, z + 56);
      direction.splice(0, 3, 54, -385, 452);
    }
    camera.position.fromArray(direction).multiplyScalar(1 / Math.min(1, camera.aspect)).add(controls.target);
    controls.update();
    wake();
  }

  function draw() {
    if (view !== state.view) {
      view = state.view;
      reset();
    }
    const { tip } = state;
    tags.forEach(tag => { tag.visible = view === "cell"; });
    const shake = state.queue[0]?.phase === "shake" ? Math.sin(state.elapsed / 18) * 1.8 : 0;
    if (state.packing) line?.update(state.packing);
    feeder?.update(state, [...visibleParts(state), ...state.placed, ...(state.held ? [tip] : [])], shake);
    const target = state.parts[0];
    grasp.visible = state.capture && !!target && !state.held && state.fresh;
    if (target) grasp.position.set(target.x, target.y, z + 5);
    wrist.material.color.set(state.held || state.marks.includes("vacuum") ? 0x10d4a8 : 0xee9919);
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
    sync(next: StationState) {
      // Rebuild only the equipment. Changing lesson, speed or carton size
      // must not create another renderer or reset the user's orbit.
      if (line && next.packing && next.packing.run !== state.packing?.run) {
        base.remove(line.group);
        disposeTree(line.group);
        line = buildPackingLine(next.packing);
        base.add(line.group);
      }
      state = next;
      wake();
    },
    dispose() {
      closed = true;
      if (robot) scene.remove(robot); // Geometry belongs to the model cache.
      disposeTree(base);
      disposeTree(tool);
      surface.dispose();
      renderer.forceContextLoss();
    },
  };
}

export function Station({ lab, offset }: { lab: StationState; offset: number }) {
  const el = useRef<HTMLDivElement>(null);
  const scene = useRef<ReturnType<typeof mount>>(null);
  const [failed, setFailed] = useState(false);
  const t = useT();
  const names = ["robot", "camera", "table", "tray"].map(k => t("ac." + k));
  if (lab.packing) {
    names[2] = t("pack.infeed");
    names[3] = t("pack.outfeed");
  }
  const key = names.join("/");
  useEffect(() => {
    scene.current = mount(el.current!, lab, offset, names, () => setFailed(true));
    if (!scene.current) setFailed(true);
    return () => scene.current?.dispose();
  }, [offset, key]);
  useEffect(() => scene.current?.sync(lab), [lab]);
  return <div className="ac-stage" ref={el}>{failed && <p className="ac-fallback">{t("ac.fallback")}</p>}</div>;
}
