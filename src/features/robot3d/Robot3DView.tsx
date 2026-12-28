// The robot drawn in 3D, posed where it is now, inside its reach, with the taught points and
// the cell around it (the table, keep-out boxes, belts, what the cameras see) and a dry run
// played back with its path. It moves nothing and adds no command: with editing on, a taught
// point, a box or a belt dragged here is handed to the panel, which saves it. Drag turns the view,
// right-drag (or Shift-drag) moves it, the wheel zooms, a double click looks from the front
// again. Esc stays STOP: the view listens to no key.
//
// Loaded on demand (three.js is big): the workspace panel imports it with React.lazy.
// OWNER: ui-robot3d.
export type { Cell3D, OtherRobot, Overlap, Robot3DProps } from "./viewTypes";
import { useEffect, useRef, useState } from "react";
import * as THREE from "three";
import { CSS2DObject } from "three/addons/renderers/CSS2DRenderer.js";
import { createSurface } from "./sceneSurface";
import { formatPlain } from "../../components/format";
import { taskReporter } from "../../workspace/tasks";
import { TcpTrail } from "./tcpTrail";
import { buildFeeder } from "./feeder";
import { FEEDER_TABLE_Z } from "../templates/feeder";
import { buildWeld } from "./weld";
import { Glide } from "./glide";
import { useT } from "../../i18n";
import { boxGroup, buildCell, cellLabel, buildCollisions, buildPath, buildTrail, disposeCell, moveBox, redrawBelt, setBoxHit, setTableHit, tableExtent } from "./cellScene";
import { buildCabinet, buildCameraBody, buildConveyor, dropOf, Riders, roomOf, SIZES, uprightHeight } from "./cellEquipment";
import { beltGround, frameGround, groundOf, kitFrameOf, onBench } from "./robotFrame";
import { buildAimedCamera, buildBenchConveyor, throughFrames } from "./benchCell";
import { cameraPose, uprightPose } from "./cameraPose";
import { usePracticeModels } from "./practiceModels";
import { beltAt, gripLimited, type BeltGrip } from "../cellmap/beltDrawing";
import type { CellBelt } from "../cellmap/model";
import { buildBeltHandles, gripOf } from "./beltHandles";
import { DragController, lineValue, type DragTarget } from "./drag";
import { poseArm, readArmRig, toolFrame } from "./armRig";
import { modelUrl } from "./models";
import { apply, multiply, platformAt, pose, readRig, rigidInverse, rotation, translation, type Mat4, type Vec3 } from "./rig";
import { partAtTime, partTracks, standing, switches, type DryScene, type PartTrack, type SceneLook } from "../dryview/load";
import type { DryRunPoint } from "../../api/types";
import { addTcp, disposeTree, fitTool, hangOf, loadModel, showFitted, wristDepths } from "./robotModel";
import { declutter, dropNeighbour, poseNeighbours, tickCell, type Neighbour, type Stage } from "./stage";
import { cellColours, darkTheme, themeColour } from "./theme";
import { armTool, armToolSet, toolLengthOf } from "./toolLength";
import type { Overlap, Robot3DProps } from "./viewTypes";
import "./robot3d.css";

/** What is being dragged, for the note under the view. */
interface Dragging {
  name: string;
  x: number;
  y: number;
  refused: boolean;
  /** A belt: what of it moves, and the number it stands at. */
  belt?: { grip: BeltGrip; mm: number };
}

/** What the note says while a belt is dragged: which way it moved (seen the way it runs), or where its end is. */
function beltNoteOf({ grip, mm }: { grip: BeltGrip; mm: number }) {
  if (grip === "shift") return { key: mm < 0 ? ("robot3d.drag.belt.right" as const) : ("robot3d.drag.belt.left" as const), mm: Math.abs(mm) };
  return { key: grip === "from" ? ("robot3d.drag.belt.from" as const) : ("robot3d.drag.belt.to" as const), mm };
}

type Status = "loading" | "ready" | "noModel" | "noWebgl" | "failed";

/** A plugin's try drawn: its boxes, and each part over the run with its mesh. */
interface LoadDrawn {
  group: THREE.Group;
  /** What it was built from: the try, and how the tool hangs. */
  load: { scene: DryScene; path: readonly DryRunPoint[] } | null;
  key: string;
  tracks: PartTrack[];
  meshes: THREE.Object3D[];
}

const LOOK_COLOURS: Record<SceneLook, { face: string; edge: string }> = {
  part: { face: "#c9a273", edge: "#6b4f2e" },
  board: { face: "#a5784a", edge: "#5e4126" },
  machine: { face: "#9aa1ab", edge: "#565c66" },
};

/** A box drawn from the middle of its bottom up, placed by its matrix. */
function sceneBox(size: readonly number[], look: SceneLook): THREE.Object3D {
  const [l, w, h] = size;
  const geometry = new THREE.BoxGeometry(l, w, h);
  geometry.translate(0, 0, h / 2);
  const colours = LOOK_COLOURS[look];
  const mesh = new THREE.Mesh(geometry, new THREE.MeshStandardMaterial({ color: colours.face, roughness: 0.85, metalness: 0 }));
  mesh.add(new THREE.LineSegments(new THREE.EdgesGeometry(geometry), new THREE.LineBasicMaterial({ color: colours.edge })));
  mesh.matrixAutoUpdate = false;
  mesh.userData = { cell: "load" };
  return mesh;
}

export default function Robot3DView(props: Robot3DProps) {
  const { profile, profileName, geometry, pos, joints = null, ws, points, axes, cell, playback, editing = false, revision = 0, effector = null, toolLength = null } = props;
  const toolOffsetKey = (props.toolOffset ?? []).join(",");
  const t = useT();
  const host = useRef<HTMLDivElement>(null);
  const stage = useRef<Stage | null>(null);
  const [status, setStatus] = useState<Status>(() => (modelUrl(profile) ? "loading" : "noModel"));
  const [error, setError] = useState("");
  const [outside, setOutside] = useState(false);
  const [theme, setTheme] = useState(0);
  const [dragging, setDragging] = useState<Dragging | null>(null);
  const [overlaps, setOverlaps] = useState<Overlap[]>([]);
  const weldRef = useRef<ReturnType<typeof buildWeld> | null>(null);
  const weld = props.load?.scene.weld;
  const guidedView = props.guidedView;
  const focusFeeder = (view?: typeof guidedView) => {
    const s = stage.current;
    if (!s || !tray) return;
    const { camera, controls } = s;
    const tool = view === "tool";
    const close = view === "tray";
    const delta = tool ? new THREE.Vector3(-205, -255, 83) : close ? new THREE.Vector3(-350, -110, 205) : new THREE.Vector3(-462, -165, 225);
    controls.target.set(tool ? 0 : tray.offset / 2, tool ? -10 : close ? -75 : -50,
      FEEDER_TABLE_Z + s.world.position.z + (tool ? 63 : 5));
    camera.position.copy(controls.target).addScaledVector(delta, 1 / Math.min(1, camera.aspect));
    camera.near = 1;
    camera.far = 20000;
    camera.updateProjectionMatrix();
    controls.update();
    s.wake();
  };
  const focusWeld = () => {
    const s = stage.current;
    const model = weldRef.current;
    if (!model || !s) return;
    const { camera, controls } = s;
    const distance = model.span / (2 * Math.tan(camera.fov * Math.PI / 360) * Math.min(1, camera.aspect));
    controls.target.copy(model.centre);
    controls.target.z += s.world.position.z;
    camera.position.copy(controls.target).addScaledVector(model.direction, distance);
    camera.near = 1;
    camera.far = Math.max(20000, distance * 3);
    camera.updateProjectionMatrix();
    controls.update();
    s.wake();
  };
  // A belt let go is drawn where it was put until the core has laid it out anew.
  const heldBelt = useRef<{ was: CellBelt; belt: CellBelt; revision: number } | null>(null);
  const loadRef = useRef<LoadDrawn | null>(null);
  const latest = useRef({ pos, joints, geometry, axes, outside: false, setOutside, setOverlaps, overlapKey: "", props });
  latest.current = { ...latest.current, pos, joints, geometry, axes, setOutside, setOverlaps, props };

  // ── the scene, once per model ──
  useEffect(() => {
    const el = host.current;
    const url = modelUrl(profile);
    if (!el || !url) return;
    const surface = createSurface(el, t("robot3d.label"), tick, () => frame(), props.still || props.controlView);
    if (!surface) {
      setStatus("noWebgl");
      return;
    }
    const { renderer, labels, scene, camera, controls } = surface;

    const helpers = new THREE.Group();
    const tool = new THREE.Group();
    const world = new THREE.Group();
    const run = new THREE.Group();
    const hits = new THREE.Group();
    const trail = new THREE.Group();
    const equipment = new THREE.Group();
    equipment.name = "equipment";
    const riders = new Riders(0, (list, o) => latest.current.props.cell?.colours?.[`${list.job ?? ""}:${o.kind}`] ?? "#8a8f99");
    const loadGroup = new THREE.Group();
    loadGroup.name = "load";
    loadRef.current = { group: loadGroup, load: null, key: "", tracks: [], meshes: [] };
    world.add(run, hits, trail, equipment, riders.group, loadGroup);
    scene.add(helpers, tool, world);

    // Dragging a taught point, a box or a belt: it moves here; the panel saves where it ends.
    let dragAt: [number, number] | null = null;
    let dragBelt: { grip: BeltGrip; was: CellBelt; mm: number } | null = null;
    const beltNote = () => (dragBelt ? { grip: dragBelt.grip, mm: dragBelt.mm } : undefined);
    const dragName = (target: DragTarget) =>
      target.kind === "belt" ? gripOf(target.key).job : target.kind === "point" ? String(target.key) : (latest.current.props.cell?.boxes[target.key as number]?.name ?? "");
    const pointZ = (target: DragTarget) => target.planeZ;
    const allowed = (target: DragTarget, xy: [number, number]) =>
      target.kind !== "point" || (latest.current.props.allowPoint?.({ x: xy[0], y: xy[1], z: pointZ(target) }) ?? true);
    const place = (target: DragTarget, xy: [number, number]) => {
      if (target.kind === "point") {
        target.object.position.set(xy[0], xy[1], target.planeZ);
      } else if (target.kind === "belt") {
        if (dragBelt) {
          const { grip, was } = dragBelt;
          dragBelt.mm = gripLimited(was, grip, Math.round(lineValue(target, xy)));
          s.redrawBelt?.(beltAt(was, grip, dragBelt.mm));
        }
      } else if (s.cell && dragAt) {
        moveBox(s.cell, target.key as number, xy[0] - dragAt[0], xy[1] - dragAt[1]);
      }
      dragAt = xy;
    };
    const drag = new DragController(renderer.domElement, camera, controls, () => helpers.position.z, {
      enabled: () => latest.current.props.editing === true,
      onStart: (target) => {
        dragAt = target.start;
        if (target.kind === "belt") {
          const { job, grip } = gripOf(target.key);
          const was = s.belts.find((b) => b.job === job);
          dragBelt = was ? { grip, was, mm: Math.round(target.line?.value ?? 0) } : null;
        }
        setDragging({ name: dragName(target), x: target.start[0], y: target.start[1], refused: false, belt: beltNote() });
      },
      onMove: (target, xy) => {
        place(target, xy);
        setDragging({ name: dragName(target), x: xy[0], y: xy[1], refused: !allowed(target, xy), belt: beltNote() });
      },
      onEnd: (target, xy) => {
        const { onMovePoint, onMoveBox, onMoveBelt } = latest.current.props;
        if (target.kind === "belt") {
          if (dragBelt) {
            const { grip, was } = dragBelt;
            if (xy) place(target, xy);
            const raw = latest.current.props.cell?.belts.find((b) => b.job === was.job);
            if (xy && raw && dragBelt.mm !== target.line?.value) {
              heldBelt.current = { was: raw, belt: beltAt(was, grip, dragBelt.mm), revision: latest.current.props.revision ?? 0 };
              onMoveBelt?.(was.job, { [grip]: dragBelt.mm });
            } else s.redrawBelt?.(was);
          }
          dragBelt = null;
        } else if (xy && allowed(target, xy) && (xy[0] !== target.start[0] || xy[1] !== target.start[1])) {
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
      trail,
      drag,
      pointTargets: [],
      boxTargets: [],
      beltTargets: [],
      belts: [],
      redrawBelt: null,
      robot: null,
      rig: null,
      arm: null,
      joints: null,
      toolMount: null,
      armGlide: new Glide(90),
      platformGlide: new Glide(400),
      neighbours: new Map(),
      shown: null,
      target: null,
      wake: surface.wake,
      frame: () => frame(),
      others: () => latest.current.props.others ?? [],
      equipment,
      riders,
      stand: null,
      room: 0,
      top: 0,
      floor: null,
      ground: 0,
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
      for (const child of helpers.children) if (!child.userData.floor && !props.controlView) box.expandByObject(child);
      // The kit's own frame is part of the robot: all of it is in the picture.
      const kit = s.floor === null ? null : kitFrameOf(latest.current.props.profile);
      if (kit && s.robot) {
        box.expandByPoint(new THREE.Vector3(kit.xMin, kit.yMin, s.top + kit.bar));
        box.expandByPoint(new THREE.Vector3(kit.xMax, kit.yMax, Math.min(s.top + kit.bar - kit.height, s.ground + s.world.position.z)));
      }
      if (box.isEmpty()) box.set(new THREE.Vector3(-300, -300, -500), new THREE.Vector3(300, 300, 100));
      const centre = box.getCenter(new THREE.Vector3());
      const direction = (props.still || props.controlView ? new THREE.Vector3(1, -0.48, 0.32) : new THREE.Vector3(0.5, -1, 0.42)).normalize();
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

    /** A six-joint arm: its joints glided towards the robot's, the tool turned with the flange. */
    const poseArmNow = (clock: number): boolean => {
      const arm = s.arm;
      const robot = s.robot;
      if (!arm || !robot) return false;
      const { pos: p, joints: wanted } = latest.current;
      // Without the robot's angles the arm stays as it was last drawn, at first at home (all 0°).
      const target =
        wanted && wanted.length === 6 && wanted.every(Number.isFinite) ? [...wanted] : (s.joints ?? arm.joints.map(() => 0));
      // The timeline already interpolates the joints. A second glide would leave
      // the flange behind the torch when playing or dragging the time slider.
      const weld = weldRef.current;
      const immediate = weld || latest.current.props.still || !!latest.current.props.playback;
      const moving = !immediate && s.armGlide.step(target, clock, latest.current.props.moving === false);
      s.joints = immediate ? target : s.armGlide.shown!;
      const posed = poseArm(arm, s.joints);
      for (const [name, m] of posed.nodes) {
        const node = robot.getObjectByName(name);
        if (!node) continue;
        node.matrix.fromArray(m);
        node.matrixWorldNeedsUpdate = true;
      }
      if (weld && p) {
        tool.visible = false;
        weld.update(latest.current.props.loadAt ?? 0, p, wanted ? posed.tool : null);
        return false;
      }
      // The tool hangs from the flange; its tip lies its length further along the tool's axis
      // (and its offset across). With a tool set the app reports the tip, else the flange.
      // Between two reports the tool rides on the flange drawn.
      const reported = p != null && p.w != null && p.u != null && p.v != null;
      const turn: Vec3 = reported ? [p.w!, p.u!, p.v!] : [-90, 0, 0];
      const { effector, toolLength: set, toolOffset } = latest.current.props;
      const { length } = armTool(effector, set, toolOffset);
      const [ox, oy] = [toolOffset?.[0] ?? 0, toolOffset?.[1] ?? 0];
      // The tool frame is the flange's turned half a turn about X: its Y and Z run the other way.
      const flangeAt = reported ? apply(toolFrame([p.x, p.y, p.z], turn), [-ox, oy, set ?? 0]) : null;
      // The tool is fixed to the last link: it is drawn with the arm as the arm is drawn, a
      // little behind the reports, not turned at each report while the arm glides (it shook,
      // and a tip that should stay put wandered). Where it sits on the link comes from a report
      // of the angles with the position: the robot answers the position first, then the
      // angles, so a new set of angles goes with the position known then.
      const link = posed.nodes.get(arm.joints[5].node);
      const known = wanted && wanted.length === 6 && wanted.every(Number.isFinite);
      const key = known && flangeAt ? `${wanted.join(",")}|${ox},${oy},${set ?? 0}` : "";
      if (link && known && flangeAt && s.toolMount?.key !== key) {
        const linkThen = poseArm(arm, wanted).nodes.get(arm.joints[5].node);
        if (linkThen) s.toolMount = { m: multiply(rigidInverse(linkThen), toolFrame(flangeAt as Vec3, turn)), key };
      }
      const frameAt =
        link && s.toolMount
          ? multiply(link, s.toolMount.m)
          : toolFrame(!moving && flangeAt ? (flangeAt as Vec3) : posed.tool, turn);
      const tip = apply(frameAt, [ox, -oy, -length]);
      tool.matrix.fromArray(multiply(translation([tip[0] - frameAt[12], tip[1] - frameAt[13], tip[2] - frameAt[14]]), frameAt));
      tool.matrixWorldNeedsUpdate = true;
      // The axes at the tip are those the jog buttons go along: the tool's own, or the
      // robot's (turned back by the tool's turn).
      const axesAtTip = tool.children.find((c) => c.userData.tcpAxes);
      if (axesAtTip) {
        if (latest.current.props.tcpAxes === "tool") {
          axesAtTip.quaternion.identity();
          axesAtTip.scale.set(1, -1, -1);
        } else {
          axesAtTip.quaternion.setFromRotationMatrix(tool.matrix).invert();
          const basis = latest.current.props.jogBasis;
          if (basis) {
            const m = new THREE.Matrix4().set(...basis[0], 0, ...basis[1], 0, ...basis[2], 0, 0, 0, 0, 1);
            axesAtTip.quaternion.multiply(new THREE.Quaternion().setFromRotationMatrix(m));
          }
          axesAtTip.scale.set(1, 1, 1);
        }
        // The arrow is local to the same basis as the coloured triad.
        const arrow = axesAtTip.children.find(c => c.userData.axisLength);
        if (arrow) {
          const jog = latest.current.props.jogDirection;
          arrow.visible = !!jog;
          if (jog) {
            const i = "xyzwuv".indexOf(jog.axis) % 3;
            const direction = new THREE.Vector3().setComponent(i, 1);
            axesAtTip.scale.setComponent(i, axesAtTip.scale.getComponent(i) * jog.direction);
            arrow.position.copy(direction).multiplyScalar(arrow.userData.axisLength);
            arrow.quaternion.setFromUnitVectors(new THREE.Vector3(0, 1, 0), direction);
          }
        }
        axesAtTip.updateMatrix();
      }
      tool.visible = p != null;
      // The core refuses what the arm cannot reach: the note "outside the reach" is a delta's.
      if (latest.current.outside) {
        latest.current.outside = false;
        latest.current.setOutside(false);
      }
      return moving;
    };

    // ── a plugin's try: its boxes, and the parts the tool carries (see `dryview/load`) ──

    /** An arm's tool at these joints, drawn as `poseArmNow` draws it (the scene's frame). */
    const armToolAt = (q: readonly number[]): Mat4 => {
      const arm = s.arm!;
      const posed = poseArm(arm, q);
      const { effector, toolLength: set, toolOffset } = latest.current.props;
      const { length } = armTool(effector, set, toolOffset);
      const [ox, oy] = [toolOffset?.[0] ?? 0, toolOffset?.[1] ?? 0];
      const link = posed.nodes.get(arm.joints[5].node);
      const frameAt = link && s.toolMount ? multiply(link, s.toolMount.m) : toolFrame(posed.tool, [-90, 0, 0]);
      const tip = apply(frameAt, [ox, -oy, -length]);
      return multiply(translation([tip[0] - frameAt[12], tip[1] - frameAt[13], tip[2] - frameAt[14]]), frameAt);
    };
    const turnedBy = (w: number | null | undefined): Mat4 => rotation([0, 0, 1], ((w ?? 0) * Math.PI) / 180);
    /** The tool's pose at a path point, in the robot's mm. */
    const toolAtPoint = (p: DryRunPoint): Mat4 =>
      s.arm && p.joints?.length === 6
        ? multiply(translation([0, 0, -s.world.position.z]), armToolAt(p.joints))
        : multiply(translation([p.x, p.y, p.z]), turnedBy(p.w));
    /** The tool as drawn now, in the robot's mm: what a held part rides on. */
    const toolNow = (): Mat4 => {
      if (s.arm) return multiply(translation([0, 0, -s.world.position.z]), [...tool.matrix.elements]);
      const p = latest.current.pos;
      const at: Vec3 = s.shown ? [s.shown[0], s.shown[1], s.shown[2] - (latest.current.geometry?.zOffset ?? 0)] : p ? [p.x, p.y, p.z] : [0, 0, 0];
      return multiply(translation(at), turnedBy(p?.w));
    };
    const drawLoad = () => {
      const drawn = loadRef.current;
      if (!drawn) return;
      const { load, loadAt, effector, toolLength: set, toolOffset } = latest.current.props;
      const key = load ? `${s.arm ? "arm" : "delta"}|${s.toolMount?.key ?? ""}|${effector ?? ""}|${set ?? ""}|${(toolOffset ?? []).join(",")}` : "";
      if (drawn.load !== (load ?? null) || drawn.key !== key) {
        disposeCell(drawn.group);
        drawn.load = load ?? null;
        drawn.key = key;
        drawn.tracks = [];
        drawn.meshes = [];
        if (load) {
          for (const b of load.scene.boxes) {
            const mesh = sceneBox(b.size, b.look);
            mesh.matrix.fromArray(standing(b));
            drawn.group.add(mesh);
          }
          const events = switches(load.path);
          drawn.tracks = partTracks(load.scene, events, events.map((e) => toolAtPoint(e.at)));
          drawn.meshes = drawn.tracks.map((track) => sceneBox(track.size, track.look));
          if (drawn.meshes.length) drawn.group.add(...drawn.meshes);
        }
      }
      if (!load) return;
      const t = loadAt ?? 0;
      let held: Mat4 | null = null;
      drawn.tracks.forEach((track, i) => {
        const mesh = drawn.meshes[i];
        const seg = partAtTime(track, t);
        mesh.visible = seg != null;
        if (!seg) return;
        if ("stand" in seg) mesh.matrix.fromArray(seg.stand);
        else mesh.matrix.fromArray(multiply((held ??= toolNow()), seg.grip));
        mesh.matrixWorldNeedsUpdate = true;
      });
    };

    function tick(now: number) {
      const dt = Math.min(0.1, (now - last) / 1000);
      last = now;
      let busy = controls.update();
      const { pos: p, geometry: g } = latest.current;
      const zOffset = g?.zOffset ?? 0;
      s.target = s.arm ? null : p ? platformAt(p, zOffset) : (s.rig?.platform0 ?? null);
      const clock = now / 1000;
      if (s.arm && poseArmNow(clock)) busy = true;
      if (s.target) {
        if (s.platformGlide.step(s.target, clock)) busy = true;
        s.shown = s.platformGlide.shown as Vec3;
        const reached = applyPose(s.shown);
        if (reached === latest.current.outside) {
          latest.current.outside = !reached;
          latest.current.setOutside(!reached);
        }
        // The point the robot reports, the tool's tip, lies the drop below the platform's joints.
        tool.position.set(s.shown[0], s.shown[1], s.shown[2] - s.drop);
        // The feeder lesson shows the fitted cup on the resting model before Home.
        tool.visible = p != null || !!latest.current.props.guidedView;
      }
      drawLoad();
      if (poseNeighbours(s, zOffset, dt)) busy = true;
      if (tickCell(s, now, dt, latest.current)) busy = true;
      renderer.render(scene, camera);
      labels.render(scene, camera);
      declutter(scene, camera, renderer.domElement.clientWidth, renderer.domElement.clientHeight);
      if (busy) s.wake();
    }

    frame();

    let gone = false;
    loadModel(url)
      .then((gltf) => {
        if (gone) return;
        const robot = gltf.scene.clone(true);
        const rig = readRig(gltf.scene.userData);
        const arm = rig ? null : readArmRig(gltf.scene.userData);
        // Its size resting, before the pose takes its bodies over.
        robot.updateMatrixWorld(true);
        const rest = new THREE.Box3().setFromObject(robot);
        const room = roomOf(robot);
        if (arm) {
          // A six-joint arm: every link is posed from the joint angles.
          const links = new Set(arm.joints.map((j) => j.node));
          robot.traverse((node) => {
            if (node.name && links.has(node.name)) node.matrixAutoUpdate = false;
          });
          tool.matrixAutoUpdate = false;
          s.depths = new Map();
          s.room = room;
          s.top = rest.isEmpty() ? 0 : rest.max.z;
          s.robot = robot;
          s.arm = arm;
          s.joints = null;
          s.toolMount = null;
          s.armGlide.reset();
          scene.add(robot);
          if (props.still) poseArmNow(0);
          setStatus("ready");
          frame();
          return;
        }
        if (!rig) throw new Error("the model has no arm rig");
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
        s.platformGlide.reset();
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
      drag.dispose();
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
      disposeCell(trail);
      disposeCell(loadGroup);
      loadRef.current = null;
      surface.dispose();
      stage.current = null;
    };
    // The labels' text follows the language through the effect below; the scene is per model.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [profile, props.still, props.controlView]);

  // ── the axes at the tool's tip follow the jog's frame ──
  useEffect(() => {
    stage.current?.wake();
  }, [props.tcpAxes, props.jogBasis, props.jogDirection]);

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
    // An arm with a tool set draws it as set, even when no kind of tool is chosen.
    const drawn = s.arm ? armTool(effector, toolLength, props.toolOffset) : { kind: effector, length: toolLengthOf(effector, toolLength) };
    const length = drawn.length;
    // An arm reports its flange and draws its tool beyond it (see the frame loop): the scene
    // is in its own coordinates.
    const drop = s.arm ? 0 : dropOf(s.rig?.toolDrop ?? zOffset, hang, length);
    s.drop = drop;
    s.helpers.position.z = zOffset - drop;
    s.world.position.z = zOffset - drop;
    s.drag.setTargets([...s.pointTargets, ...s.boxTargets, ...s.beltTargets]);
    fitTool(s.tool, drawn.kind, length, s.arm ? length : drop, hang);
    // On an arm the dot marks the point the app reports: the tool's tip once one is set (the
    // TCP, with its axes), else the flange.
    const tipSet = s.arm && armToolSet(toolLength, props.toolOffset);
    if (s.arm) dot.position.z = tipSet ? 0 : length;
    if (tipSet || (s.arm && props.controlView)) {
      addTcp(s.tool, length, props.toolOffset ?? null, props.controlView, tipSet ? 0 : length);
    }
    s.standKey = "";
    s.wake();
  }, [ws, points, geometry, theme, status, revision, effector, toolLength, toolOffsetKey, axesKey]);

  // ── the cell: table, boxes, belts, cameras ──
  // Every robot's model, this one first: their frames say what the cell stands on.
  const robotProfiles = [profile, ...(props.others ?? []).map((o) => o.profile)].join("|");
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
    s.beltTargets = [];
    s.belts = [];
    s.redrawBelt = null;
    disposeTree(s.equipment);
    s.standKey = "";
    if (cell) {
      const floorZ = ws?.zMin ?? (geometry ? -(geometry.zOffset ?? 0) : -400);
      const colours = cellColours(el);
      // On a bench the belts run through the frames; on the floor they are as the core says.
      const cellRobots = [{ profile, place: { x: 0, y: 0, turn: 0 } }, ...(latest.current.props.others ?? [])];
      const bench = onBench(robotProfiles.split("|"));
      const frames = frameGround(cellRobots);
      const held = heldBelt.current;
      if (held && (held.revision !== revision || !cell.belts.includes(held.was))) heldBelt.current = null;
      const placed = heldBelt.current ? cell.belts.map((b) => (b === held?.was ? held.belt : b)) : cell.belts;
      const belts = bench ? throughFrames(placed, frames) : placed;
      // On a bench the belt itself shows how high the parts lie: a table's sheet at the same
      // height would hang in the air around it.
      const sheet = !(bench && belts.length > 0);
      const input = { floorZ: sheet ? floorZ : (cell.tableZ ?? floorZ), tableZ: sheet ? cell.tableZ : null, boxes: cell.boxes, belts, cameras: cell.cameras, colours };
      const built = buildCell(input, ws?.radius ?? 200);
      s.world.add(built);
      s.cell = built;
      // The machines: a conveyor under every belt, a body over every camera, a cabinet for
      // every PLC beside the cell.
      const floor = cell.tableZ ?? floorZ;
      s.floor = floor;
      s.danger = colours.danger;
      s.riders.setFloor(floor);
      s.conveyorFloor = belts.length > 0;
      const ground = groundOf(robotProfiles.split("|"), s.top - s.world.position.z, floor, belts.length > 0);
      s.ground = ground;
      const addBelt = (belt: CellBelt) => {
        const conveyor = (bench ? buildBenchConveyor : buildConveyor)(belt, floor, cell.conveyors?.[belt.job] ?? null, ground);
        s.equipment.add(conveyor);
        if (!editing) return;
        const handles = buildBeltHandles(belt, floor, colours.accent, conveyor);
        s.equipment.add(handles.group);
        s.beltTargets.push(...handles.targets);
      };
      for (const belt of belts) addBelt(belt);
      s.belts = [...belts];
      s.redrawBelt = (belt) => {
        for (const old of s.equipment.children.filter((c) => (c.userData.cell === "conveyor" || c.userData.cell === "beltHandles") && c.userData.job === belt.job)) {
          disposeTree(old as THREE.Group);
          s.equipment.remove(old);
        }
        redrawBelt(built, belt, floor, colours);
        s.beltTargets = s.beltTargets.filter((target) => gripOf(target.key).job !== belt.job);
        addBelt(belt);
        s.belts = s.belts.map((b) => (b.job === belt.job ? belt : b));
        s.riders.setBelts(s.belts);
        s.drag.setTargets([...s.pointTargets, ...s.boxTargets, ...s.beltTargets]);
        s.wake();
      };
      s.riders.setBelts(belts);
      // A camera over a robot's working area hangs above the robots' arms, at the stands' top.
      const radius = ws?.radius ?? 200;
      const robots = [{ x: 0, y: 0 }, ...(latest.current.props.others ?? []).map((o) => o.place)];
      const taken = [...frames, ...beltGround(belts)];
      const overArms = Math.max(s.top, 0) - s.world.position.z + SIZES.beam + 60;
      for (const camera of cell.cameras) {
        // A camera at a slant: its calibration says where it hangs and which way it looks.
        const pose = cameraPose(camera.outline, cell.pictures?.[camera.camera]);
        if (pose) {
          s.equipment.add(buildAimedCamera(camera, pose, floor, colours.camera, ground, taken));
          continue;
        }
        const xs = camera.outline.map((p) => p[0]);
        const ys = camera.outline.map((p) => p[1]);
        const centre = [(Math.min(...xs) + Math.max(...xs)) / 2, (Math.min(...ys) + Math.max(...ys)) / 2];
        const over = robots.some((r) => Math.hypot(centre[0] - r.x, centre[1] - r.y) < radius + 150);
        if (bench) {
          const height = Math.max(uprightHeight(camera), over ? overArms - floor : 0);
          s.equipment.add(buildAimedCamera(camera, uprightPose([centre[0], centre[1]], height), floor, colours.camera, ground, taken));
        } else s.equipment.add(buildCameraBody(camera, floor, colours.camera, over ? overArms : null, ground));
      }
      // The cabinets stand in a row behind the upstream end of the cell, out of the robots' way.
      const extent = tableExtent(input, ws?.radius ?? 200);
      const upstream = cell.belts[0]?.direction ?? [1, 0];
      const behind = upstream[0] >= 0 ? extent.xMin - 320 : extent.xMax + 320;
      (cell.cabinets ?? []).forEach((name, i) => {
        s.equipment.add(buildCabinet(name, [behind, extent.yMax - 180 - i * 480], ground));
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
    s.drag.setTargets([...s.pointTargets, ...s.boxTargets, ...s.beltTargets]);
    s.wake();
  }, [cell, ws, geometry, theme, status, revision, effector, toolLength, axesKey, robotProfiles, editing]);

  // ── what rides the belts: each answer of the tracking ──
  const tracked = props.tracked ?? null;
  const feederModel = useRef<ReturnType<typeof buildFeeder> | null>(null);
  const tray = props.feeder;
  const cameraLabel = t("ac.camera");
  const cupLabel = t("guide.cup");
  const trayLabel = t("ac.tray");
  const tableLabel = t("ac.table");
  // Change the camera on entering a task, then leave orbit and zoom to the user.
  useEffect(() => {
    const s = stage.current;
    if (!guidedView || !s || !tray || status !== "ready") return;
    if (guidedView === "cell") s.frame();
    else focusFeeder(guidedView);
  }, [status, guidedView, tray?.rows, tray?.columns, tray?.offset]);
  useEffect(() => {
    const s = stage.current;
    if (!guidedView || !s || !tray || status !== "ready") return;
    const tags: THREE.Object3D[] = [];
    const label = (parent: THREE.Object3D, text: string, x: number, y: number, z: number) => {
      const tag = cellLabel(text, "r3d-guide");
      if (!tag) return;
      tag.position.set(x, y, z);
      parent.add(tag);
      tags.push(tag);
    };
    label(s.tool, cupLabel, 0, 0, 25);
    if (guidedView !== "tool") {
      label(s.world, tableLabel, 0, 86, FEEDER_TABLE_Z + 6);
      label(s.world, trayLabel, tray.offset, -147 - 36 * (tray.rows - 1), FEEDER_TABLE_Z + 6);
    }
    for (const body of s.equipment.children) {
      if (!body.name.startsWith("cameraBody:") || !body.children.length) continue;
      const { x, y, z } = body.children[0].position;
      label(body, cameraLabel, x, y, z + 40);
    }
    s.wake();
    return () => {
      tags.forEach(tag => tag.removeFromParent());
      s.wake();
    };
  }, [guidedView, tray, status, cell, ws, points, revision, geometry, theme, effector, toolLength,
    toolOffsetKey, axesKey, cameraLabel, cupLabel, trayLabel, tableLabel]);
  useEffect(() => {
    const s = stage.current;
    if (!tray || !s || status !== "ready") return;
    const model = buildFeeder();
    feederModel.current = model;
    s.world.add(model.group);
    return () => {
      s.world.remove(model.group);
      disposeTree(model.group);
      feederModel.current = null;
      s.wake();
    };
  }, [status, tray]);
  useEffect(() => {
    if (!tray || !feederModel.current) return;
    const bars = tracked?.world?.feeder ?? [];
    feederModel.current.update(tray, bars.map(([x, y, w]) => ({ x, y, w, z: FEEDER_TABLE_Z + 3 })));
    stage.current?.wake();
  }, [tray, tracked, status]);
  const models = usePracticeModels(tracked !== null);
  useEffect(() => {
    const s = stage.current;
    if (!s) return;
    s.riders.setModels(models);
    s.wake();
  }, [models, status]);
  useEffect(() => {
    const s = stage.current;
    if (!s || !tracked) return;
    s.riders.setViewed(props.names ?? []);
    s.riders.feed(tracked.lists, tracked.at, tracked.world ?? null);
    s.wake();
  }, [tracked, status, props.names]);

  // Keep the scene for the whole pass. Only the torch, bead and light change per sample.
  useEffect(() => {
    const s = stage.current;
    if (!s?.arm || !weld || !props.load || status !== "ready") return;
    const model = buildWeld(weld, props.load.path);
    weldRef.current = model;
    s.world.add(model.group);
    focusWeld();
    return () => {
      weldRef.current = null;
      s.world.remove(model.group);
      disposeCell(model.group);
      s.armGlide.reset();
      if (stage.current === s) s.frame();
    };
  }, [weld, props.load, status, profile]);

  // ── a plugin's try: its parts move with the time shown (drawn in the frame loop) ──
  useEffect(() => {
    stage.current?.wake();
  }, [props.load, props.loadAt, status]);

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
  // ── the trail the tool's tip left while the robot moved ──
  const trailVersion = props.trail?.version ?? -1;
  // A short-lived lesson trail never changes the workspace trail switch or its history.
  const localTrail = useRef<TcpTrail | null>(null);
  const trace = guidedView === "transfer" && !props.trail;
  useEffect(() => {
    const s = stage.current;
    if (!s) return;
    if (!trace) localTrail.current = null;
    else {
      const trail = localTrail.current ??= new TcpTrail();
      if (pos) trail.add(pos, null);
      else trail.break();
    }
    disposeCell(s.trail);
    const points = latest.current.props.trail?.points ?? localTrail.current?.points;
    if (points && points.length > 1) s.trail.add(buildTrail(points));
    s.wake();
  }, [trailVersion, status, trace, trace && pos?.x, trace && pos?.y, trace && pos?.z]);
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
  }, [pos, joints, others, props.moving]);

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
        {status === "ready" && tray && !weld ? (
          <button type="button" className="btn sm r3d-weld" data-task="table" onClick={() => { focusFeeder(); taskReporter()("table"); }}>{t("ac.table")}</button>
        ) : null}
        {status === "ready" && weld ? (
          <button type="button" className="btn sm r3d-weld" onClick={focusWeld}>{t("robot3d.weld.focus")}</button>
        ) : null}
        {status === "ready" ? (
          <button type="button" className="btn sm r3d-reset" onClick={() => stage.current?.frame()} title={t("robot3d.help")}>
            {t("robot3d.reset")}
          </button>
        ) : null}
      </div>
      {props.below}
      {note ? <p className="wsv-note">{note}</p> : null}
      {status === "ready" && !props.still ? (
        <figcaption className="r3d-notes">
          {dragging ? (
            <span data-tone={dragging.refused ? "danger" : undefined} className="selectable">
              {dragging.belt
                ? t(beltNoteOf(dragging.belt).key, { name: dragging.name, mm: formatPlain(beltNoteOf(dragging.belt).mm, 0) })
                : t("robot3d.drag.at", { name: dragging.name, x: formatPlain(dragging.x, 1), y: formatPlain(dragging.y, 1) })}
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
          <span>{t(weld ? "robot3d.weld.legend" : "robot3d.legend")}</span>
          <span>{t("robot3d.help")}</span>
        </figcaption>
      ) : null}
    </figure>
  );
}
