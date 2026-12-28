// What the 3D view holds between React renders, and what moves it each frame: the other
// robots placed and posed, the belts' cleats, what rides them and the tools that grip, the
// stands built again when a robot is placed anew, and the names that give way to one
// another. Display only. OWNER: ui-robot3d.
import * as THREE from "three";
import type { OrbitControls } from "three/addons/controls/OrbitControls.js";
import { CSS2DObject, type CSS2DRenderer } from "three/addons/renderers/CSS2DRenderer.js";
import type { Axis } from "../../api/types";
import type { CellBelt } from "../cellmap/model";
import { dropOf, Riders, runConveyor, type CellTool } from "./cellEquipment";
import { visibleLabels, type LabelBox } from "./declutter";
import type { DragController, DragTarget } from "./drag";
import type { ArmRig } from "./armRig";
import type { Glide } from "./glide";
import { platformAt, pose, type DeltaRig, type Vec3 } from "./rig";
import { buildRobotFrame, footprintOf, framesApart } from "./robotFrame";
import { disposeTree, fitTool, hangOf } from "./robotModel";
import { toolLengthOf } from "./toolLength";
import type { OtherRobot, Overlap, Robot3DProps } from "./viewTypes";

/** Another robot as drawn. */
export interface Neighbour {
  name: string;
  profile: string;
  group: THREE.Group;
  robot: THREE.Object3D | null;
  rig: DeltaRig | null;
  shown: Vec3 | null;
  /** How far it reaches out from its axis, and the height of its base, in its own frame. */
  room: number;
  top: number;
  stand: THREE.Group | null;
  /** How far each wrist axis's bodies hang below the platform's joints. */
  depths: Map<Axis, number>;
  /** Its tool, its tip where the robot reports it, and how far that lies below the platform. */
  tool: THREE.Group;
  effector: string;
  drop: number;
}

/** Everything the drawing needs between React renders. */
export interface Stage {
  renderer: THREE.WebGLRenderer;
  labels: CSS2DRenderer;
  scene: THREE.Scene;
  camera: THREE.PerspectiveCamera;
  controls: OrbitControls;
  helpers: THREE.Group;
  tool: THREE.Group;
  /** The cell and the dry run, in the robot's millimetres like `helpers`. */
  world: THREE.Group;
  cell: THREE.Group | null;
  run: THREE.Group;
  hits: THREE.Group;
  /** The trail the tool's tip left while the robot moved. */
  trail: THREE.Group;
  drag: DragController;
  pointTargets: DragTarget[];
  boxTargets: DragTarget[];
  beltTargets: DragTarget[];
  /** The belts as drawn now, and how one is drawn again while it is dragged; null: no cell shown. */
  belts: CellBelt[];
  redrawBelt: ((belt: CellBelt) => void) | null;
  robot: THREE.Object3D | null;
  rig: DeltaRig | null;
  /** A six-joint arm's rig (in place of `rig`), and the joint angles shown now. */
  arm: ArmRig | null;
  joints: number[] | null;
  /** A six-joint arm: where its tool frame sits on its last link (the link's transform turns
   * it with the arm), found from a report of the joints with the position; and what it was
   * found from. */
  toolMount: { m: number[]; key: string } | null;
  /** How the arm's joints and the platform are drawn between two reports of the robot. */
  armGlide: Glide;
  platformGlide: Glide;
  /** The other robots of the cell, by id. */
  neighbours: Map<string, Neighbour>;
  /** Platform position shown now, eased towards `target`. */
  shown: Vec3 | null;
  target: Vec3 | null;
  wake: () => void;
  frame: () => void;
  /** The other robots as last given to the view. */
  others?: () => readonly OtherRobot[];
  /** The machines of the cell (conveyors, cameras, cabinets), in `world`. */
  equipment: THREE.Group;
  /** What rides the belts, in `world`. */
  riders: Riders;
  /** This robot's stand, in the scene; and how far it reaches out and its base's height. */
  stand: THREE.Group | null;
  room: number;
  top: number;
  /** The floor of the cell (the table, or the reach's bottom), robot mm; null: no cell shown. */
  floor: number | null;
  /** What the cell stands on, robot mm: see `groundOf`. */
  ground: number;
  /** How far each belt has run while drawn, by job: its cleats move with it. */
  travel: Map<string, number>;
  standKey: string;
  danger: THREE.Color;
  /** Conveyors are drawn: they are the floor, and the grid under the reach is hidden. */
  conveyorFloor: boolean;
  /** How far each wrist axis's bodies hang below the platform's joints, resting. */
  depths: Map<Axis, number>;
  /** How far below the platform's joints the point the robot reports is drawn: its tool's tip. */
  drop: number;
}

/**
 * Place and pose the other robots: each stands where `place` says, its own coordinates
 * turned and shifted into this robot's, at the height of this robot's coordinates (the scene
 * is in this robot's model frame, `zOffset` its geometry's). True while one is still moving.
 */
export function poseNeighbours(s: Stage, zOffset: number, dt: number): boolean {
  const others = s.neighbours;
  if (others.size === 0) return false;
  const here = zOffset - s.drop;
  let busy = false;
  for (const o of latestOthers(s)) {
    const n = others.get(o.id);
    if (!n?.robot || !n.rig) continue;
    const z = o.geometry?.zOffset ?? 0;
    const hang = hangOf(n.depths, o.axes);
    const length = toolLengthOf(o.effector, o.toolLength);
    const drop = dropOf(n.rig.toolDrop ?? z, hang, length);
    const effector = `${o.effector ?? "none"}:${length}`;
    if (drop !== n.drop || effector !== n.effector || n.tool.children.length === 0) {
      n.drop = drop;
      n.effector = effector;
      fitTool(n.tool, o.effector, length, drop, hang);
      s.standKey = "";
    }
    const there = z - drop;
    n.group.position.set(o.place.x, o.place.y, here + o.place.z - there);
    n.group.rotation.set(0, 0, THREE.MathUtils.degToRad(o.place.turn));
    const target = o.pos ? platformAt(o.pos, z) : n.rig.platform0;
    if (!n.shown || Math.hypot(...target.map((v, i) => v - n.shown![i])) > 400) n.shown = [...target];
    const k = 1 - Math.exp(-dt / 0.06);
    const next = n.shown.map((v, i) => v + (target[i] - v) * k) as Vec3;
    const rest = Math.hypot(...next.map((v, i) => v - target[i]));
    n.shown = rest < 0.01 ? [...target] : next;
    if (rest >= 0.01) busy = true;
    n.tool.position.set(n.shown[0], n.shown[1], n.shown[2] - drop);
    const posed = pose(n.rig, n.shown);
    if (!posed) continue;
    for (const [name, m] of posed.nodes) {
      const node = n.robot.getObjectByName(name);
      if (!node) continue;
      node.matrix.fromArray(m);
      node.matrixWorldNeedsUpdate = true;
    }
  }
  return busy;
}

/** What `tickCell` needs of the latest render. */
export interface Latest {
  pos: { x: number; y: number; z: number } | null;
  setOverlaps: (o: Overlap[]) => void;
  overlapKey: string;
  props: Robot3DProps;
}

/**
 * Bring the cell's machines to now: the belts' cleats run on, what rides them moves and a
 * gripping tool holds a part; the stands are built again when a robot was placed anew, and
 * robots standing too near one another are said. True while something still moves.
 */
export function tickCell(s: Stage, now: number, dt: number, latest: Latest): boolean {
  if (s.floor === null) {
    if (s.stand) {
      s.scene.remove(s.stand);
      disposeTree(s.stand);
      s.stand = null;
    }
    for (const n of s.neighbours.values()) {
      if (n.stand) {
        n.group.remove(n.stand);
        disposeTree(n.stand);
        n.stand = null;
      }
    }
    if (latest.overlapKey !== "") {
      latest.overlapKey = "";
      latest.setOverlaps([]);
    }
    s.standKey = "";
    return false;
  }
  let busy = false;
  // The cleats run as fast as the tracking says the belt does.
  for (const list of latest.props.tracked?.lists ?? []) {
    if (!list.job) continue;
    const speed = Math.hypot(list.velocity[0], list.velocity[1]);
    if (!(speed > 0)) continue;
    s.travel.set(list.job, (s.travel.get(list.job) ?? 0) + speed * dt);
    busy = true;
  }
  for (const conveyor of s.equipment.children) {
    if (conveyor.userData.cell === "conveyor") runConveyor(conveyor, s.travel.get(conveyor.userData.job as string) ?? 0);
  }
  // Every tool, in this robot's coordinates.
  const tools = new Map<string, CellTool>();
  if (latest.pos) tools.set("", { ...latest.pos, on: latest.props.toolOn === true, names: latest.props.names ?? [] });
  for (const o of latestOthers(s)) {
    if (!o.pos) continue;
    const a = THREE.MathUtils.degToRad(o.place.turn);
    const [c, sn] = [Math.cos(a), Math.sin(a)];
    tools.set(o.id, { x: o.place.x + c * o.pos.x - sn * o.pos.y, y: o.place.y + sn * o.pos.x + c * o.pos.y, z: o.pos.z + o.place.z, on: o.toolOn === true, names: [o.id, o.name] });
  }
  if (s.riders.tick(now, tools)) busy = true;
  // The stands: this robot's in the scene, each other's in its group, from the floor up.
  const ground = s.ground + s.world.position.z;
  const placed = [...s.neighbours.entries()].map(
    ([id, n]) => `${id}:${n.robot ? 1 : 0}:${Math.round(n.group.position.x)},${Math.round(n.group.position.y)},${Math.round(n.group.position.z)},${n.group.rotation.z.toFixed(3)}`,
  );
  const profile = latest.props.profile;
  const key = `${profile}:${s.robot ? 1 : 0}:${Math.round(ground)}:${placed.join("|")}`;
  if (key !== s.standKey) {
    s.standKey = key;
    const overlaps: Overlap[] = [];
    for (const n of s.neighbours.values()) {
      if (!n.robot || !s.robot) continue;
      const apart = framesApart(
        { x: 0, y: 0, turn: 0, foot: footprintOf(profile, s.room) },
        { x: n.group.position.x, y: n.group.position.y, turn: n.group.rotation.z, foot: footprintOf(n.profile, n.room) },
      );
      if (apart.gap < apart.need) overlaps.push({ name: n.name, gap: apart.gap, need: apart.need });
    }
    const clash = overlaps.length > 0;
    if (s.stand) {
      s.scene.remove(s.stand);
      disposeTree(s.stand);
      s.stand = null;
    }
    // An arm stands on the floor on its own base: only a delta robot hangs in a stand.
    if (s.robot && !s.arm) {
      s.stand = buildRobotFrame(profile, s.room, s.top, ground, clash ? s.danger : undefined);
      s.scene.add(s.stand);
    }
    for (const n of s.neighbours.values()) {
      if (n.stand) {
        n.group.remove(n.stand);
        disposeTree(n.stand);
        n.stand = null;
      }
      if (!n.robot) continue;
      const hit = overlaps.some((o) => o.name === n.name);
      n.stand = buildRobotFrame(n.profile, n.room, n.top, ground - n.group.position.z, hit ? s.danger : undefined);
      n.group.add(n.stand);
    }
    const overlapKey = overlaps.map((o) => `${o.name}:${Math.round(o.gap)}:${Math.round(o.need)}`).join("|");
    if (overlapKey !== latest.overlapKey) {
      latest.overlapKey = overlapKey;
      latest.setOverlaps(overlaps);
    }
  }
  return busy;
}

/** The other robots the view was last given. */
export function latestOthers(s: Stage): readonly OtherRobot[] {
  return s.others?.() ?? [];
}

export function dropNeighbour(scene: THREE.Scene, n: Neighbour) {
  scene.remove(n.group);
  n.group.traverse((node) => {
    if (node instanceof CSS2DObject) node.element.remove();
  });
}

const projected = new THREE.Vector3();

/** Prefer guided labels, then robots, taught points and the rest of the cell. */
const CROWD = ["r3d-guide", "r3d-robot-label", "r3d-point", "r3d-cell-label"];

/** Hide the names that would print over another name, as the view is now. */
export function declutter(scene: THREE.Object3D, camera: THREE.Camera, width: number, height: number) {
  const tags: CSS2DObject[] = [];
  scene.traverse((o) => {
    if (o instanceof CSS2DObject && o.visible && CROWD.some((c) => o.element.classList.contains(c))) tags.push(o);
  });
  const rank = (tag: CSS2DObject) => CROWD.findIndex((c) => tag.element.classList.contains(c));
  tags.sort((a, b) => rank(a) - rank(b));
  if (tags.length < 2) return;
  const boxes = tags.map((tag): LabelBox | null => {
    tag.getWorldPosition(projected).project(camera);
    if (projected.z > 1 || tag.element.style.display === "none") return null;
    const w = tag.element.offsetWidth;
    const h = tag.element.offsetHeight;
    // A CSS2D label is centred on its point.
    return { x: ((projected.x + 1) / 2) * width - w / 2, y: ((1 - projected.y) / 2) * height - h / 2, width: w, height: h };
  });
  visibleLabels(boxes).forEach((show, i) => {
    tags[i].element.style.visibility = show ? "" : "hidden";
  });
}
