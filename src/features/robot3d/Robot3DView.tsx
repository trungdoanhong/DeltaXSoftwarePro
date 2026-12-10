// The robot drawn in 3D, posed where it is now, inside its reach, with the taught points and
// the cell around it (the table, keep-out boxes, belts, what the cameras see) and a dry run
// played back with its path. It moves nothing and adds no command: with editing on, a taught
// point or a box dragged here is handed to the panel, which saves it. Drag turns the view,
// right-drag (or Shift-drag) moves it, the wheel zooms, a double click looks from the front
// again. Esc stays STOP: the view listens to no key.
//
// Loaded on demand (three.js is big): the workspace panel imports it with React.lazy.
// OWNER: ui-robot3d.
import { useEffect, useRef, useState, type ReactNode } from "react";
import * as THREE from "three";
import { OrbitControls } from "three/addons/controls/OrbitControls.js";
import { RoomEnvironment } from "three/addons/environments/RoomEnvironment.js";
import { GLTFLoader, type GLTF } from "three/addons/loaders/GLTFLoader.js";
import { CSS2DObject, CSS2DRenderer } from "three/addons/renderers/CSS2DRenderer.js";
import type { Axis, DryRunCollision, DryRunPoint, KeepOut, RobotGeometry, TrackedList, Workspace } from "../../api/types";
import { formatPlain } from "../../components/format";
import { useT } from "../../i18n";
import type { CellBelt, CellCamera } from "../cellmap/model";
import { boxGroup, buildCell, cellLabel, buildCollisions, buildPath, disposeCell, moveBox, setBoxHit, setTableHit, tableExtent, type CellColours } from "./cellScene";
import { buildCabinet, buildCameraBody, buildConveyor, buildEffector, buildStand, dropOf, effectorLength, fitBelts, Riders, roomOf, runConveyor, SIZES, standsApart, type CellTool } from "./cellEquipment";
import { DragController, type DragTarget } from "./drag";
import { modelUrl } from "./models";
import { visibleLabels, type LabelBox } from "./declutter";
import { platformAt, pose, readRig, type DeltaRig, type Vec3 } from "./rig";
import "./robot3d.css";

export interface Robot3DProps {
  profile: string;
  /** The profile's name, for the "no model" note. */
  profileName: string;
  geometry: RobotGeometry | null;
  /** Where the tool is; null when it is not known. */
  pos: { x: number; y: number; z: number } | null;
  /** The robot's reach; null when its profile gives none. */
  ws: Workspace | null;
  points: { name: string; point: { x: number; y: number; z: number } }[];
  /** The axes the robot has fitted: the parts of the others (a wrist shaft, a wrist) are hidden. */
  axes: readonly Axis[];
  /** The cell around the robot; null or missing: not drawn. */
  cell?: Cell3D | null;
  /** A dry run played back: its path, its collisions, and those that have happened by now. */
  playback?: { path: readonly DryRunPoint[]; hits: readonly DryRunCollision[] } | null;
  /** Taught points and boxes may be dragged; each drag that ends is handed to these. */
  editing?: boolean;
  onMovePoint?: (name: string, xy: [number, number]) => void;
  onMoveBox?: (index: number, xy: [number, number], start: [number, number]) => void;
  /** Can the robot reach this point? A point dragged outside is not moved. */
  allowPoint?: (p: { x: number; y: number; z: number }) => boolean;
  /** Bumped by the panel when a move could not be saved: the view draws what is saved again. */
  revision?: number;
  /** Shown right under the picture (the dry run's timeline). */
  below?: ReactNode;
  /** The other robots of the cell that can be placed (see `OtherRobot`). */
  others?: readonly OtherRobot[];
  /** What rides the belts now (the tracking's answer) and when it came; drawn with the cell. */
  tracked?: { lists: readonly TrackedList[]; at: number } | null;
  /** This robot's tool grips (its end effector is on). */
  toolOn?: boolean;
  /** The tool fitted to it (its end effector: vacuum, gripper…): drawn under the platform. */
  effector?: string | null;
}

/**
 * Another robot of the cell, drawn where it stands and posed where its tool is. Where it
 * stands comes from a camera both robots are calibrated with.
 */
export interface OtherRobot {
  id: string;
  name: string;
  profile: string;
  geometry: RobotGeometry | null;
  axes: readonly Axis[];
  /** Where its tool is, in its own coordinates; null when not known. */
  pos: { x: number; y: number; z: number } | null;
  /** Its tool grips (its end effector is on). */
  toolOn?: boolean;
  /** The tool fitted to it. */
  effector?: string | null;
  /**
   * Its origin in this robot's coordinates (mm) and how far its X axis is turned from this
   * one's (degrees).
   */
  place: { x: number; y: number; z: number; turn: number };
}

/** Another robot as drawn. */
interface Neighbour {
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

export interface Cell3D {
  tableZ: number | null;
  boxes: KeepOut[];
  belts: CellBelt[];
  cameras: CellCamera[];
  /** The colour of each kind of part, by "job:kind". */
  colours?: Record<string, string>;
  /** The name of the conveyor (or encoder) of each belt, by job. */
  conveyors?: Record<string, string>;
  /** The PLCs and I/O modules of the project: a cabinet each. */
  cabinets?: string[];
}

/** Another robot standing too near this one: their stands would be one in the other. */
export interface Overlap {
  name: string;
  gap: number;
  need: number;
}

/** What is being dragged, for the note under the view. */
interface Dragging {
  name: string;
  x: number;
  y: number;
  refused: boolean;
}

type Status = "loading" | "ready" | "noModel" | "noWebgl" | "failed";

const models = new Map<string, Promise<GLTF>>();
function loadModel(url: string): Promise<GLTF> {
  let model = models.get(url);
  if (!model) {
    model = new GLTFLoader().loadAsync(url);
    model.catch(() => models.delete(url));
    models.set(url, model);
  }
  return model;
}

/** A colour of the theme, from a CSS variable of `el` (hex or rgb/rgba). */
function themeColour(el: Element, name: string, fallback: string): { colour: THREE.Color; alpha: number } {
  const text = getComputedStyle(el).getPropertyValue(name).trim() || fallback;
  const rgba = text.match(/^rgba?\(\s*([\d.]+)[\s,]+([\d.]+)[\s,]+([\d.]+)(?:[\s,/]+([\d.]+))?\s*\)$/);
  if (rgba) {
    const [r, g, b] = [rgba[1], rgba[2], rgba[3]].map((v) => Number(v) / 255);
    return { colour: new THREE.Color().setRGB(r, g, b, THREE.SRGBColorSpace), alpha: rgba[4] != null ? Number(rgba[4]) : 1 };
  }
  try {
    return { colour: new THREE.Color(text), alpha: 1 };
  } catch {
    return { colour: new THREE.Color(fallback), alpha: 1 };
  }
}

/** Is the page dark now (the theme chosen in Settings, else the system's)? */
function darkTheme(): boolean {
  const chosen = document.documentElement.dataset.theme;
  if (chosen) return chosen === "dark";
  return globalThis.matchMedia?.("(prefers-color-scheme: dark)").matches ?? false;
}

/** Hide the parts of the axes the robot has not fitted: the shafts turn W, the others say. */
function showFitted(robot: THREE.Object3D, rig: DeltaRig, axes: readonly Axis[]) {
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
function wristDepths(robot: THREE.Object3D, rig: DeltaRig): Map<Axis, number> {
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
function hangOf(depths: ReadonlyMap<Axis, number>, axes: readonly Axis[]): number {
  return Math.max(0, ...axes.map((axis) => depths.get(axis) ?? 0));
}

/** A tool drawn at `tool`: its tip at the point, a rod up to the wrist or the platform. */
function fitTool(tool: THREE.Object3D, effector: string | null | undefined, drop: number, hang: number) {
  for (const child of [...tool.children]) {
    if (child.userData.cell !== "effector" && child.userData.cell !== "stub") continue;
    tool.remove(child);
    disposeTree(child);
  }
  const length = effectorLength(effector);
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

/** Everything the drawing needs between React renders. */
interface Stage {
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
  drag: DragController;
  pointTargets: DragTarget[];
  boxTargets: DragTarget[];
  robot: THREE.Object3D | null;
  rig: DeltaRig | null;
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

/** The theme's colours for the cell. */
function cellColours(el: Element): CellColours {
  return {
    accent: themeColour(el, "--accent", "#2563eb").colour,
    danger: themeColour(el, "--danger", "#dc2626").colour,
    warning: themeColour(el, "--warning", "#d97706").colour,
    belt: themeColour(el, "--text-3", "#8a8f99").colour,
    camera: themeColour(el, "--text-2", "#5b616e").colour,
    line: themeColour(el, "--border-strong", "#9aa0aa").colour,
    dark: darkTheme(),
  };
}

export default function Robot3DView(props: Robot3DProps) {
  const { profile, profileName, geometry, pos, ws, points, axes, cell, playback, editing = false, revision = 0, effector = null } = props;
  const t = useT();
  const host = useRef<HTMLDivElement>(null);
  const stage = useRef<Stage | null>(null);
  const [status, setStatus] = useState<Status>(() => (modelUrl(profile) ? "loading" : "noModel"));
  const [error, setError] = useState("");
  const [outside, setOutside] = useState(false);
  const [theme, setTheme] = useState(0);
  const [dragging, setDragging] = useState<Dragging | null>(null);
  const [overlaps, setOverlaps] = useState<Overlap[]>([]);
  const latest = useRef({ pos, geometry, axes, outside: false, setOutside, setOverlaps, overlapKey: "", props });
  latest.current = { ...latest.current, pos, geometry, axes, setOutside, setOverlaps, props };

  // ── the scene, once per model ──
  useEffect(() => {
    const el = host.current;
    const url = modelUrl(profile);
    if (!el || !url) return;
    let renderer: THREE.WebGLRenderer;
    try {
      renderer = new THREE.WebGLRenderer({ antialias: true, alpha: true, powerPreference: "low-power" });
    } catch {
      setStatus("noWebgl");
      return;
    }
    renderer.setPixelRatio(Math.min(globalThis.devicePixelRatio || 1, 2));
    renderer.toneMapping = THREE.NeutralToneMapping;
    renderer.domElement.className = "r3d-canvas";
    renderer.domElement.setAttribute("role", "img");
    renderer.domElement.setAttribute("aria-label", t("robot3d.label"));
    el.prepend(renderer.domElement);

    const labels = new CSS2DRenderer();
    labels.domElement.className = "r3d-labels";
    el.append(labels.domElement);

    const scene = new THREE.Scene();
    const pmrem = new THREE.PMREMGenerator(renderer);
    const room = new RoomEnvironment();
    const environment = pmrem.fromScene(room, 0.04).texture;
    scene.environment = environment;
    scene.environmentIntensity = 0.9;
    const key = new THREE.DirectionalLight(0xffffff, 1.6);
    key.position.set(300, -500, 900);
    scene.add(key);
    const fill = new THREE.HemisphereLight(0xffffff, 0x8a8f99, 0.5);
    fill.position.set(0, 0, 1);
    scene.add(fill);

    const camera = new THREE.PerspectiveCamera(32, 1, 5, 20000);
    camera.up.set(0, 0, 1);
    const controls = new OrbitControls(camera, renderer.domElement);
    controls.enableDamping = true;
    controls.dampingFactor = 0.12;
    controls.zoomSpeed = 0.8;
    controls.minDistance = 150;
    controls.maxDistance = 6000;

    const helpers = new THREE.Group();
    const tool = new THREE.Group();
    const world = new THREE.Group();
    const run = new THREE.Group();
    const hits = new THREE.Group();
    const equipment = new THREE.Group();
    equipment.name = "equipment";
    const riders = new Riders(0, (list, o) => latest.current.props.cell?.colours?.[`${list.job ?? ""}:${o.kind}`] ?? "#8a8f99");
    world.add(run, hits, equipment, riders.group);
    scene.add(helpers, tool, world);

    // Dragging a taught point or a box: the mark moves here; the panel saves where it ends.
    let dragAt: [number, number] | null = null;
    const dragName = (target: DragTarget) =>
      target.kind === "point" ? String(target.key) : (latest.current.props.cell?.boxes[target.key as number]?.name ?? "");
    const pointZ = (target: DragTarget) => target.planeZ;
    const allowed = (target: DragTarget, xy: [number, number]) =>
      target.kind !== "point" || (latest.current.props.allowPoint?.({ x: xy[0], y: xy[1], z: pointZ(target) }) ?? true);
    const place = (target: DragTarget, xy: [number, number]) => {
      if (target.kind === "point") {
        target.object.position.set(xy[0], xy[1], target.planeZ);
      } else if (s.cell && dragAt) {
        moveBox(s.cell, target.key as number, xy[0] - dragAt[0], xy[1] - dragAt[1]);
      }
      dragAt = xy;
    };
    const drag = new DragController(renderer.domElement, camera, controls, () => helpers.position.z, {
      enabled: () => latest.current.props.editing === true,
      onStart: (target) => {
        dragAt = target.start;
        setDragging({ name: dragName(target), x: target.start[0], y: target.start[1], refused: false });
      },
      onMove: (target, xy) => {
        place(target, xy);
        setDragging({ name: dragName(target), x: xy[0], y: xy[1], refused: !allowed(target, xy) });
      },
      onEnd: (target, xy) => {
        const { onMovePoint, onMoveBox } = latest.current.props;
        if (xy && allowed(target, xy) && (xy[0] !== target.start[0] || xy[1] !== target.start[1])) {
          if (target.kind === "point") onMovePoint?.(String(target.key), xy);
          else onMoveBox?.(target.key as number, xy, target.start);
        } else {
          // Cancelled or refused: back where it was.
          place(target, target.start);
        }
        dragAt = null;
        setDragging(null);
      },
      wake: () => s.wake(),
    });

    let frameId = 0;
    let last = performance.now();
    const s: Stage = {
      renderer,
      labels,
      scene,
      camera,
      controls,
      helpers,
      tool,
      world,
      cell: null,
      run,
      hits,
      drag,
      pointTargets: [],
      boxTargets: [],
      robot: null,
      rig: null,
      neighbours: new Map(),
      shown: null,
      target: null,
      wake: () => {
        if (!frameId) frameId = requestAnimationFrame(tick);
      },
      frame: () => frame(),
      others: () => latest.current.props.others ?? [],
      equipment,
      riders,
      stand: null,
      room: 0,
      top: 0,
      floor: null,
      travel: new Map(),
      standKey: "",
      danger: new THREE.Color("#dc2626"),
      conveyorFloor: false,
      depths: new Map(),
      drop: 0,
    };
    stage.current = s;

    /** Look at the whole robot and its reach from the front, a little from the right and above. */
    const frame = () => {
      const box = new THREE.Box3();
      if (s.robot) box.expandByObject(s.robot);
      for (const n of s.neighbours.values()) if (n.robot) box.expandByObject(n.robot);
      helpers.updateMatrixWorld(true);
      // The robot and its reach; the floor around them may run out of the picture.
      for (const child of helpers.children) if (!child.userData.floor) box.expandByObject(child);
      if (box.isEmpty()) box.set(new THREE.Vector3(-300, -300, -500), new THREE.Vector3(300, 300, 100));
      const centre = box.getCenter(new THREE.Vector3());
      const direction = new THREE.Vector3(0.5, -1, 0.42).normalize();
      const corners = [0, 1, 2, 3, 4, 5, 6, 7].map(
        (i) => new THREE.Vector3(i & 1 ? box.max.x : box.min.x, i & 2 ? box.max.y : box.min.y, i & 4 ? box.max.z : box.min.z),
      );
      // Move in or out until the box fills 85 % of the picture's narrower side.
      let distance = box.getSize(new THREE.Vector3()).length() * 1.6;
      for (let i = 0; i < 4; i++) {
        camera.position.copy(centre).addScaledVector(direction, distance);
        camera.lookAt(centre);
        camera.near = Math.max(1, distance / 100);
        camera.far = distance * 20;
        camera.updateProjectionMatrix();
        camera.updateMatrixWorld();
        const extent = Math.max(...corners.flatMap((c) => {
          const v = c.clone().project(camera);
          return [Math.abs(v.x), Math.abs(v.y)];
        }));
        distance *= extent / 0.85;
      }
      controls.target.copy(centre);
      camera.position.copy(centre).addScaledVector(direction, distance);
      camera.near = Math.max(1, distance / 100);
      camera.far = distance * 20;
      camera.updateProjectionMatrix();
      controls.update();
      s.wake();
    };

    const applyPose = (platform: Vec3) => {
      const rig = s.rig;
      const robot = s.robot;
      if (!rig || !robot) return true;
      const posed = pose(rig, platform);
      if (!posed) return false;
      for (const [name, m] of posed.nodes) {
        const node = robot.getObjectByName(name);
        if (!node) continue;
        node.matrix.fromArray(m);
        node.matrixWorldNeedsUpdate = true;
      }
      return true;
    };

    function tick(now: number) {
      frameId = 0;
      const dt = Math.min(0.1, (now - last) / 1000);
      last = now;
      let busy = controls.update();
      const { pos: p, geometry: g } = latest.current;
      const zOffset = g?.zOffset ?? 0;
      s.target = p ? platformAt(p, zOffset) : (s.rig?.platform0 ?? null);
      if (s.target) {
        if (!s.shown || Math.hypot(...s.target.map((v, i) => v - s.shown![i])) > 400) s.shown = [...s.target];
        const k = 1 - Math.exp(-dt / 0.06);
        const next = s.shown.map((v, i) => v + (s.target![i] - v) * k) as Vec3;
        const rest = Math.hypot(...next.map((v, i) => v - s.target![i]));
        s.shown = rest < 0.01 ? [...s.target] : next;
        if (rest >= 0.01) busy = true;
        const reached = applyPose(s.shown);
        if (reached === latest.current.outside) {
          latest.current.outside = !reached;
          latest.current.setOutside(!reached);
        }
        // The point the robot reports, the tool's tip, lies the drop below the platform's joints.
        tool.position.set(s.shown[0], s.shown[1], s.shown[2] - s.drop);
        tool.visible = p != null;
      }
      if (poseNeighbours(s, zOffset, dt)) busy = true;
      if (tickCell(s, now, dt, latest.current)) busy = true;
      renderer.render(scene, camera);
      labels.render(scene, camera);
      declutter(scene, camera, renderer.domElement.clientWidth, renderer.domElement.clientHeight);
      if (busy) s.wake();
    }

    controls.addEventListener("change", s.wake);
    const reset = () => frame();
    renderer.domElement.addEventListener("dblclick", reset);

    const resize = () => {
      const width = Math.max(160, el.clientWidth);
      const height = Math.round(Math.min(560, Math.max(260, width * 0.95)));
      renderer.setSize(width, height);
      labels.setSize(width, height);
      camera.aspect = width / height;
      camera.updateProjectionMatrix();
      s.wake();
    };
    const observer = new ResizeObserver(resize);
    observer.observe(el);
    resize();
    frame();

    let gone = false;
    loadModel(url)
      .then((gltf) => {
        if (gone) return;
        const robot = gltf.scene.clone(true);
        const rig = readRig(gltf.scene.userData);
        if (!rig) throw new Error("the model has no arm rig");
        // Its size resting, before the pose takes its bodies over.
        robot.updateMatrixWorld(true);
        const rest = new THREE.Box3().setFromObject(robot);
        const room = roomOf(robot);
        // Every body the rig poses gets its matrix from the pose, not from position/rotation.
        const posed = new Set(pose(rig, rig.platform0)?.nodes.keys() ?? []);
        robot.traverse((node) => {
          if (node.name && posed.has(node.name)) node.matrixAutoUpdate = false;
        });
        s.depths = wristDepths(robot, rig);
        showFitted(robot, rig, latest.current.axes);
        s.room = room;
        s.top = rest.isEmpty() ? 0 : rest.max.z;
        s.robot = robot;
        s.rig = rig;
        s.shown = null;
        scene.add(robot);
        setStatus("ready");
        frame();
      })
      .catch((e: unknown) => {
        if (gone) return;
        setError(e instanceof Error ? e.message : String(e));
        setStatus("failed");
      });

    return () => {
      gone = true;
      cancelAnimationFrame(frameId);
      observer.disconnect();
      controls.removeEventListener("change", s.wake);
      renderer.domElement.removeEventListener("dblclick", reset);
      drag.dispose();
      controls.dispose();
      disposeTree(helpers);
      disposeTree(tool);
      for (const n of s.neighbours.values()) dropNeighbour(scene, n);
      s.neighbours.clear();
      riders.clear();
      disposeTree(equipment);
      if (s.stand) {
        scene.remove(s.stand);
        disposeTree(s.stand);
      }
      if (s.cell) disposeCell(s.cell);
      disposeCell(run);
      disposeCell(hits);
      environment.dispose();
      pmrem.dispose();
      room.dispose?.();
      renderer.dispose();
      renderer.domElement.remove();
      labels.domElement.remove();
      stage.current = null;
    };
    // The labels' text follows the language through the effect below; the scene is per model.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [profile]);

  // ── the fitted axes: show the parts of those only ──
  const axesKey = axes.join("");
  useEffect(() => {
    const s = stage.current;
    if (!s?.robot || !s.rig) return;
    showFitted(s.robot, s.rig, latest.current.axes);
    s.wake();
  }, [axesKey, status]);

  // ── the theme: redraw the helpers in its colours ──
  useEffect(() => {
    const bump = () => setTheme((n) => n + 1);
    const observer = new MutationObserver(bump);
    observer.observe(document.documentElement, { attributes: true, attributeFilter: ["data-theme"] });
    const media = globalThis.matchMedia?.("(prefers-color-scheme: dark)");
    media?.addEventListener("change", bump);
    return () => {
      observer.disconnect();
      media?.removeEventListener("change", bump);
    };
  }, []);

  // ── the reach, the floor, the taught points and the tool ──
  useEffect(() => {
    const s = stage.current;
    const el = host.current;
    if (!s || !el) return;
    disposeTree(s.helpers);
    disposeTree(s.tool);
    const accent = themeColour(el, "--accent", "#2563eb");
    const purple = themeColour(el, "--purple", "#7c3aed");
    const line = themeColour(el, "--border-strong", "rgba(0,0,0,0.2)");
    const dark = darkTheme();

    if (ws) {
      const reach = new THREE.LineBasicMaterial({ color: accent.colour, transparent: true, opacity: 0.55 });
      const circle = (z: number) => {
        const pts: THREE.Vector3[] = [];
        for (let i = 0; i <= 96; i++) {
          const a = (i / 96) * Math.PI * 2;
          pts.push(new THREE.Vector3(Math.cos(a) * ws.radius, Math.sin(a) * ws.radius, z));
        }
        return new THREE.Line(new THREE.BufferGeometry().setFromPoints(pts), reach);
      };
      s.helpers.add(circle(ws.zMin), circle(ws.zMax));
      const sides: THREE.Vector3[] = [];
      for (const a of [0, 90, 180, 270]) {
        const r = THREE.MathUtils.degToRad(a);
        sides.push(new THREE.Vector3(Math.cos(r) * ws.radius, Math.sin(r) * ws.radius, ws.zMin));
        sides.push(new THREE.Vector3(Math.cos(r) * ws.radius, Math.sin(r) * ws.radius, ws.zMax));
      }
      s.helpers.add(new THREE.LineSegments(new THREE.BufferGeometry().setFromPoints(sides), reach));
      // A floor under the reach, 50 mm squares.
      const size = Math.ceil((ws.radius * 2.6) / 100) * 100;
      const grid = new THREE.GridHelper(size, size / 50, line.colour, line.colour);
      grid.rotation.x = Math.PI / 2;
      grid.position.z = ws.zMin;
      grid.userData.floor = true;
      // With the cell's conveyors drawn, the belts are the floor: a grid would hang in the air.
      grid.visible = !s.conveyorFloor;
      const gridMaterial = grid.material as THREE.LineBasicMaterial;
      gridMaterial.transparent = true;
      gridMaterial.opacity = Math.min(1, line.alpha * (dark ? 2.4 : 2));
      s.helpers.add(grid);
      const disc = new THREE.Mesh(
        new THREE.CircleGeometry(ws.radius, 96),
        new THREE.MeshBasicMaterial({ color: accent.colour, transparent: true, opacity: dark ? 0.08 : 0.06, depthWrite: false }),
      );
      disc.position.z = ws.zMin - 0.5;
      disc.userData.floor = true;
      s.helpers.add(disc);
    }

    const diamond = new THREE.OctahedronGeometry(5);
    const pointMaterial = new THREE.MeshBasicMaterial({ color: purple.colour });
    s.pointTargets = [];
    for (const p of points) {
      const mark = new THREE.Mesh(diamond, pointMaterial);
      mark.position.set(p.point.x, p.point.y, p.point.z);
      s.pointTargets.push({ object: mark, kind: "point", key: p.name, planeZ: p.point.z, start: [p.point.x, p.point.y] });
      const label = document.createElement("span");
      label.className = "r3d-point";
      label.textContent = p.name;
      const tag = new CSS2DObject(label);
      tag.position.set(0, 0, 9);
      mark.add(tag);
      s.helpers.add(mark);
    }

    const dot = new THREE.Mesh(
      new THREE.SphereGeometry(4.5, 20, 14),
      new THREE.MeshBasicMaterial({ color: accent.colour, depthTest: false, transparent: true }),
    );
    dot.renderOrder = 10;
    s.tool.add(dot);
    // The scene is in the model's frame (origin in the shoulder plane). The robot's own
    // coordinates start higher by what the Z offset is not spent on a tool: the reach and the
    // taught points move up with them.
    const zOffset = geometry?.zOffset ?? 0;
    const hang = hangOf(s.depths, latest.current.axes);
    const drop = dropOf(s.rig?.toolDrop ?? zOffset, hang, effector);
    s.drop = drop;
    s.helpers.position.z = zOffset - drop;
    s.world.position.z = zOffset - drop;
    s.drag.setTargets([...s.pointTargets, ...s.boxTargets]);
    fitTool(s.tool, effector, drop, hang);
    s.standKey = "";
    s.wake();
  }, [ws, points, geometry, theme, status, revision, effector, axesKey]);

  // ── the cell: table, boxes, belts, cameras ──
  useEffect(() => {
    const s = stage.current;
    const el = host.current;
    if (!s || !el) return;
    if (s.cell) {
      s.world.remove(s.cell);
      disposeCell(s.cell);
      s.cell = null;
    }
    s.boxTargets = [];
    disposeTree(s.equipment);
    s.standKey = "";
    if (cell) {
      const floorZ = ws?.zMin ?? (geometry ? -(geometry.zOffset ?? 0) : -400);
      const colours = cellColours(el);
      const input = { floorZ, tableZ: cell.tableZ, boxes: cell.boxes, belts: cell.belts, cameras: cell.cameras, colours };
      const built = buildCell(input, ws?.radius ?? 200);
      s.world.add(built);
      s.cell = built;
      // The machines: a conveyor under every belt, a body over every camera, a cabinet for
      // every PLC beside the cell.
      const floor = cell.tableZ ?? floorZ;
      s.floor = floor;
      s.danger = colours.danger;
      s.riders.setFloor(floor);
      const belts = fitBelts(cell.belts);
      s.conveyorFloor = belts.length > 0;
      for (const belt of belts) s.equipment.add(buildConveyor(belt, floor, cell.conveyors?.[belt.job] ?? null));
      s.riders.setBelts(belts);
      // A camera over a robot's working area hangs above the robots' arms, at the stands' top.
      const radius = ws?.radius ?? 200;
      const robots = [{ x: 0, y: 0 }, ...(latest.current.props.others ?? []).map((o) => o.place)];
      const overArms = Math.max(s.top, 0) - s.world.position.z + SIZES.beam + 60;
      for (const camera of cell.cameras) {
        const xs = camera.outline.map((p) => p[0]);
        const ys = camera.outline.map((p) => p[1]);
        const centre = [(Math.min(...xs) + Math.max(...xs)) / 2, (Math.min(...ys) + Math.max(...ys)) / 2];
        const over = robots.some((r) => Math.hypot(centre[0] - r.x, centre[1] - r.y) < radius + 150);
        s.equipment.add(buildCameraBody(camera, floor, colours.camera, over ? overArms : null));
      }
      // The cabinets stand in a row behind the upstream end of the cell, out of the robots' way.
      const extent = tableExtent(input, ws?.radius ?? 200);
      const upstream = cell.belts[0]?.direction ?? [1, 0];
      const behind = upstream[0] >= 0 ? extent.xMin - 320 : extent.xMax + 320;
      (cell.cabinets ?? []).forEach((name, i) => {
        s.equipment.add(buildCabinet(name, [behind, extent.yMax - 180 - i * 480], floor));
      });
      cell.boxes.forEach((box, index) => {
        const group = boxGroup(built, index);
        if (group) s.boxTargets.push({ object: group, kind: "box", key: index, planeZ: box.topZ, start: [(box.xMin + box.xMax) / 2, (box.yMin + box.yMax) / 2] });
      });
    }
    else {
      s.floor = null;
      s.conveyorFloor = false;
      s.riders.clear();
    }
    for (const c of s.helpers.children) if (c.userData.floor) c.visible = !s.conveyorFloor;
    s.drag.setTargets([...s.pointTargets, ...s.boxTargets]);
    s.wake();
  }, [cell, ws, geometry, theme, status, revision]);

  // ── what rides the belts: each answer of the tracking ──
  const tracked = props.tracked ?? null;
  useEffect(() => {
    const s = stage.current;
    if (!s || !tracked) return;
    s.riders.feed(tracked.lists, tracked.at);
    s.wake();
  }, [tracked, status]);

  // ── a dry run: its path, and where the tool ran into something so far ──
  const path = playback?.path ?? null;
  useEffect(() => {
    const s = stage.current;
    const el = host.current;
    if (!s || !el) return;
    disposeCell(s.run);
    if (path && path.length > 1) s.run.add(buildPath(path, cellColours(el)));
    s.wake();
  }, [path, theme, status]);
  const hits = playback?.hits ?? null;
  useEffect(() => {
    const s = stage.current;
    const el = host.current;
    if (!s || !el) return;
    disposeCell(s.hits);
    const now = hits ?? [];
    if (now.length > 0) s.hits.add(buildCollisions(now, cellColours(el)));
    if (s.cell) {
      setTableHit(s.cell, now.some((h) => h.with === "table"));
      cell?.boxes.forEach((box, index) => {
        setBoxHit(s.cell!, index, now.some((h) => h.with === "keepOut" && h.name === box.name));
      });
    }
    s.wake();
  }, [hits, cell, theme, status]);

  // ── the other robots of the cell: their models, loaded once each ──
  const others = props.others;
  const othersKey = (others ?? []).map((o) => `${o.id}:${o.profile}:${o.name}`).join("|");
  useEffect(() => {
    const s = stage.current;
    if (!s || status !== "ready") return;
    const wanted = new Map((latest.current.props.others ?? []).map((o) => [o.id, o]));
    for (const [id, n] of s.neighbours) {
      const o = wanted.get(id);
      if (!o || o.profile !== n.profile) {
        dropNeighbour(s.scene, n);
        s.neighbours.delete(id);
      }
    }
    let gone = false;
    for (const o of wanted.values()) {
      if (s.neighbours.has(o.id)) continue;
      const url = modelUrl(o.profile);
      if (!url) continue;
      const group = new THREE.Group();
      const name = cellLabel(o.name, "r3d-robot-label");
      if (name) {
        name.position.set(0, 0, 40);
        group.add(name);
      }
      const tool = new THREE.Group();
      group.add(tool);
      const n: Neighbour = {
        name: o.name,
        profile: o.profile,
        group,
        robot: null,
        rig: null,
        shown: null,
        room: 0,
        top: 0,
        stand: null,
        depths: new Map(),
        tool,
        effector: "",
        drop: 0,
      };
      s.neighbours.set(o.id, n);
      s.scene.add(group);
      loadModel(url)
        .then((gltf) => {
          if (gone || s.neighbours.get(o.id) !== n) return;
          const robot = gltf.scene.clone(true);
          const rig = readRig(gltf.scene.userData);
          if (!rig) return;
          robot.updateMatrixWorld(true);
          const rest = new THREE.Box3().setFromObject(robot);
          const room = roomOf(robot);
          const posed = new Set(pose(rig, rig.platform0)?.nodes.keys() ?? []);
          robot.traverse((node) => {
            if (node.name && posed.has(node.name)) node.matrixAutoUpdate = false;
          });
          n.depths = wristDepths(robot, rig);
          showFitted(robot, rig, o.axes);
          n.room = room;
          n.top = rest.isEmpty() ? 0 : rest.max.z;
          n.robot = robot;
          n.rig = rig;
          s.standKey = "";
          group.add(robot);
          s.frame();
        })
        .catch(() => {
          // Without its model the other robot is not drawn; this one still is.
        });
    }
    s.wake();
    return () => {
      gone = true;
    };
  }, [othersKey, status]);

  // A new position (this robot's or another's): ease towards it.
  useEffect(() => {
    stage.current?.wake();
  }, [pos, others]);

  const note =
    status === "noModel"
      ? t("robot3d.noModel", { model: profileName })
      : status === "noWebgl"
        ? t("robot3d.noWebgl")
        : status === "failed"
          ? t("robot3d.failed", { error })
          : null;

  return (
    <figure className="r3d">
      <div className="r3d-stage" ref={host} data-status={status}>
        {status === "loading" ? <p className="r3d-wait">{t("robot3d.loading")}</p> : null}
        {status === "ready" ? (
          <button type="button" className="btn sm r3d-reset" onClick={() => stage.current?.frame()} title={t("robot3d.help")}>
            {t("robot3d.reset")}
          </button>
        ) : null}
      </div>
      {props.below}
      {note ? <p className="wsv-note">{note}</p> : null}
      {status === "ready" ? (
        <figcaption className="r3d-notes">
          {dragging ? (
            <span data-tone={dragging.refused ? "danger" : undefined} className="selectable">
              {t("robot3d.drag.at", { name: dragging.name, x: formatPlain(dragging.x, 1), y: formatPlain(dragging.y, 1) })}
              {dragging.refused ? ` · ${t("robot3d.drag.outside")}` : ""}
            </span>
          ) : editing ? (
            <span>{t("robot3d.edit.help")}</span>
          ) : null}
          {!pos ? <span data-tone="warning">{t("robot3d.unknown")}</span> : null}
          {pos && outside ? <span data-tone="danger">{t("robot3d.outside")}</span> : null}
          {overlaps.map((o) => (
            <span key={o.name} data-tone="danger">
              {t("robot3d.overlap", { name: o.name, gap: formatPlain(o.gap, 0), need: formatPlain(o.need, 0) })}
            </span>
          ))}
          <span>{t("robot3d.legend")}</span>
          <span>{t("robot3d.help")}</span>
        </figcaption>
      ) : null}
    </figure>
  );
}

/**
 * Place and pose the other robots: each stands where `place` says, its own coordinates
 * turned and shifted into this robot's, at the height of this robot's coordinates (the scene
 * is in this robot's model frame, `zOffset` its geometry's). True while one is still moving.
 */
function poseNeighbours(s: Stage, zOffset: number, dt: number): boolean {
  const others = s.neighbours;
  if (others.size === 0) return false;
  const here = zOffset - s.drop;
  let busy = false;
  for (const o of latestOthers(s)) {
    const n = others.get(o.id);
    if (!n?.robot || !n.rig) continue;
    const z = o.geometry?.zOffset ?? 0;
    const hang = hangOf(n.depths, o.axes);
    const drop = dropOf(n.rig.toolDrop ?? z, hang, o.effector);
    const effector = o.effector ?? "none";
    if (drop !== n.drop || effector !== n.effector || n.tool.children.length === 0) {
      n.drop = drop;
      n.effector = effector;
      fitTool(n.tool, o.effector, drop, hang);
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
interface Latest {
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
function tickCell(s: Stage, now: number, dt: number, latest: Latest): boolean {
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
  if (latest.pos) tools.set("", { ...latest.pos, on: latest.props.toolOn === true });
  for (const o of latestOthers(s)) {
    if (!o.pos) continue;
    const a = THREE.MathUtils.degToRad(o.place.turn);
    const [c, sn] = [Math.cos(a), Math.sin(a)];
    tools.set(o.id, { x: o.place.x + c * o.pos.x - sn * o.pos.y, y: o.place.y + sn * o.pos.x + c * o.pos.y, z: o.pos.z + o.place.z, on: o.toolOn === true });
  }
  if (s.riders.tick(now, tools)) busy = true;
  // The stands: this robot's in the scene, each other's in its group, from the floor up.
  const ground = s.floor + s.world.position.z - SIZES.ground;
  const placed = [...s.neighbours.entries()].map(
    ([id, n]) => `${id}:${n.robot ? 1 : 0}:${Math.round(n.group.position.x)},${Math.round(n.group.position.y)},${Math.round(n.group.position.z)}`,
  );
  const key = `${s.robot ? 1 : 0}:${Math.round(ground)}:${placed.join("|")}`;
  if (key !== s.standKey) {
    s.standKey = key;
    const overlaps: Overlap[] = [];
    for (const n of s.neighbours.values()) {
      if (!n.robot || !s.robot) continue;
      const apart = standsApart({ x: 0, y: 0, room: s.room }, { x: n.group.position.x, y: n.group.position.y, room: n.room });
      if (apart.gap < apart.need) overlaps.push({ name: n.name, gap: apart.gap, need: apart.need });
    }
    const clash = overlaps.length > 0;
    if (s.stand) {
      s.scene.remove(s.stand);
      disposeTree(s.stand);
      s.stand = null;
    }
    if (s.robot) {
      s.stand = buildStand(s.room, s.top, ground, clash ? s.danger : undefined);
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
      n.stand = buildStand(n.room, n.top, ground - n.group.position.z, hit ? s.danger : undefined);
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
function latestOthers(s: Stage): readonly OtherRobot[] {
  return s.others?.() ?? [];
}

function dropNeighbour(scene: THREE.Scene, n: Neighbour) {
  scene.remove(n.group);
  n.group.traverse((node) => {
    if (node instanceof CSS2DObject) node.element.remove();
  });
}

const projected = new THREE.Vector3();

/** Hide the names of taught points that would print over another name, as the view is now. */
/** Names that give way to one another: robots' first, then taught points, then the cell's. */
const CROWD = ["r3d-robot-label", "r3d-point", "r3d-cell-label"];

function declutter(scene: THREE.Object3D, camera: THREE.Camera, width: number, height: number) {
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

function disposeTree(group: THREE.Object3D) {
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
