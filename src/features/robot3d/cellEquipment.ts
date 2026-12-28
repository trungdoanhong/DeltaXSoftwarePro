// The machines of the cell in 3D, around the robots: the conveyors (frame, belt, end
// rollers, cleats that run with the belt), the parts and cartons the tracking holds riding on
// them, a part in a gripper, the cameras' bodies, the sensor that sees cartons, the PLC
// cabinets and the stands the robots hang from. Builders, and a keeper of what rides the
// belts; they make three.js objects in the robot's millimetres (Z up) and know nothing of
// React. Display only: nothing here sends anything to a device.
// OWNER: ui-robot3d.
import * as THREE from "three";
import type { PracticeWorld, TrackedList, TrackedObject } from "../../api/types";
import type { CellBelt, CellCamera, Xy } from "../cellmap/model";
import { cellLabel } from "./cellScene";
import { usualToolLength } from "./toolLength";

/** Sizes of what the app does not know and draws as a usual cell has it, mm. */
export const SIZES = {
  /** From the top of a belt down to the floor of the hall. */
  ground: 760,
  beltThickness: 6,
  /** The core keeps two rails and 12 mm between belts side by side (`cell_layout`). */
  railWidth: 18,
  railHeight: 14,
  bodyDepth: 90,
  rollerRadius: 26,
  leg: 36,
  legGap: 900,
  cleatGap: 120,
  /** A part a camera saw: how high it is drawn. */
  part: 10,
  /** A carton around a place: walls this high, this much bigger than the place. */
  cartonWall: 45,
  cartonMargin: 14,
  /** A stand's posts and beams. */
  beam: 60,
  /** A stand leaves this much room around the robot. */
  standRoom: 40,
  /** The cross beams a robot hangs from: this far either side of its axis. */
  mount: 90,
} as const;

const STEEL = 0x9ca3ab;
const ALUMINIUM = 0xc3c8ce;
const BELT = 0x2f3337;
const CLEAT = 0x4a5056;
const CARTON = 0xc49a6c;
const CABINET = 0xd5d9de;

/** Where a strip lies: along and across its way, from its corners. */
export function stripOf(direction: Xy, band: readonly Xy[]): { u: Xy; v: Xy; from: number; to: number; low: number; high: number } | null {
  const length = Math.hypot(direction[0], direction[1]);
  if (!(length > 1e-9) || band.length < 3) return null;
  const u: Xy = [direction[0] / length, direction[1] / length];
  const v: Xy = [-u[1], u[0]];
  const along = band.map((p) => p[0] * u[0] + p[1] * u[1]);
  const across = band.map((p) => p[0] * v[0] + p[1] * v[1]);
  return { u, v, from: Math.min(...along), to: Math.max(...along), low: Math.min(...across), high: Math.max(...across) };
}

function metal(colour: number, roughness = 0.45): THREE.MeshStandardMaterial {
  return new THREE.MeshStandardMaterial({ color: colour, metalness: 0.55, roughness });
}

function matte(colour: number | THREE.Color, roughness = 0.75): THREE.MeshStandardMaterial {
  return new THREE.MeshStandardMaterial({ color: colour, metalness: 0.05, roughness });
}

function block(width: number, depth: number, height: number, material: THREE.Material, x: number, y: number, z: number): THREE.Mesh {
  const mesh = new THREE.Mesh(new THREE.BoxGeometry(width, depth, height), material);
  mesh.position.set(x, y, z);
  return mesh;
}

/**
 * A conveyor under a belt's strip: its belt on top (its top at `top`, where parts lie), the
 * rails along both sides, the frame below, a roller at each end and legs down to `ground`.
 * The cleats on the belt run with `runConveyor`.
 */
export function buildConveyor(belt: CellBelt, top: number, name: string | null, ground = top - SIZES.ground): THREE.Group {
  const group = new THREE.Group();
  group.name = `conveyor:${belt.job}`;
  group.userData = { cell: "conveyor", job: belt.job };
  const strip = stripOf(belt.direction, belt.band);
  if (!strip) return group;
  const length = strip.to - strip.from;
  const width = strip.high - strip.low;
  const middle: Xy = [
    ((strip.from + strip.to) / 2) * strip.u[0] + ((strip.low + strip.high) / 2) * strip.v[0],
    ((strip.from + strip.to) / 2) * strip.u[1] + ((strip.low + strip.high) / 2) * strip.v[1],
  ];
  group.position.set(middle[0], middle[1], 0);
  group.rotation.z = Math.atan2(strip.u[1], strip.u[0]);
  // In the group: X along the belt, Y across it.
  const s = SIZES;
  const beltMaterial = matte(BELT, 0.85);
  const body = top - s.beltThickness - s.bodyDepth / 2;
  group.add(block(length, width, s.beltThickness, beltMaterial, 0, 0, top - 0.6 - s.beltThickness / 2));
  const frame = metal(ALUMINIUM);
  for (const side of [-1, 1]) {
    group.add(block(length, s.railWidth, s.bodyDepth + s.railHeight, frame, 0, side * (width / 2 + s.railWidth / 2), top + s.railHeight - (s.bodyDepth + s.railHeight) / 2));
  }
  group.add(block(length, width, s.bodyDepth - s.beltThickness, metal(STEEL, 0.6), 0, 0, body - s.beltThickness / 2));
  const roller = new THREE.CylinderGeometry(s.rollerRadius, s.rollerRadius, width + 2 * s.railWidth, 24);
  for (const end of [-1, 1]) {
    const drum = new THREE.Mesh(roller, frame);
    drum.position.set(end * length / 2, 0, top - s.rollerRadius);
    group.add(drum);
  }
  const legs = Math.max(2, Math.ceil(length / s.legGap) + 1);
  const legHeight = top - s.bodyDepth - ground;
  for (let i = 0; i < legs && legHeight > 1; i++) {
    const x = -length / 2 + s.leg + ((length - 2 * s.leg) * i) / (legs - 1);
    for (const side of [-1, 1]) {
      group.add(block(s.leg, s.leg, legHeight, frame, x, side * (width / 2 + s.railWidth / 2), top - s.bodyDepth - legHeight / 2));
    }
  }
  // The cleats: thin strips across the belt, moved along by `runConveyor`.
  const cleats = new THREE.Group();
  cleats.userData = { cell: "cleats", length };
  const cleat = new THREE.BoxGeometry(5, Math.max(4, width - 8), 1.2);
  const cleatMaterial = matte(CLEAT, 0.7);
  for (let x = -length / 2; x <= length / 2 - s.cleatGap; x += s.cleatGap) {
    const strip = new THREE.Mesh(cleat, cleatMaterial);
    strip.position.set(x, 0, top);
    cleats.add(strip);
  }
  group.add(cleats);
  const label = name ? cellLabel(name, "r3d-machine-label") : null;
  if (label) {
    // At the upstream end, on the side away from the robot: two belts' names do not meet,
    // and the view hides a name that would cover another (a camera's, the sensor's).
    const outward = (strip.low + strip.high) / 2 >= 0 ? 1 : -1;
    label.position.set(-length / 2 + 120, outward * (width / 2 + s.railWidth + 20), top + 10);
    group.add(label);
  }
  return group;
}

/** Move a conveyor's cleats as the belt has run `travel` mm. */
export function runConveyor(conveyor: THREE.Object3D, travel: number): void {
  const cleats = conveyor.children.find((c) => c.userData.cell === "cleats");
  if (!cleats || !Number.isFinite(travel)) return;
  const gap = SIZES.cleatGap;
  cleats.position.x = ((travel % gap) + gap) % gap;
}

/**
 * A camera over its picture: its body and lens at the height a usual lens would see the
 * picture from, held by an arm and a post beside it (clear of what is `taken` on the ground),
 * and thin lines down to the picture's corners.
 */
export function buildCameraBody(camera: CellCamera, floor: number, colour: THREE.Color, above: number | null = null, ground = floor - SIZES.ground, taken: readonly Footprint[] = []): THREE.Group {
  const group = new THREE.Group();
  group.name = `cameraBody:${camera.camera}`;
  group.userData = { cell: "cameraBody" };
  if (camera.outline.length < 3) return group;
  const xs = camera.outline.map((p) => p[0]);
  const ys = camera.outline.map((p) => p[1]);
  const centre: Xy = [(Math.min(...xs) + Math.max(...xs)) / 2, (Math.min(...ys) + Math.max(...ys)) / 2];
  const diagonal = Math.hypot(Math.max(...xs) - Math.min(...xs), Math.max(...ys) - Math.min(...ys));
  // About a 60° lens: the picture's diagonal is seen from a little under its own length.
  const height = Math.min(1200, Math.max(250, diagonal * 0.9));
  // A camera over a robot's working area hangs above its arms (`above`), not among them.
  const lensZ = Math.max(floor + height, above ?? -Infinity);
  const body = matte(0x3a3f45, 0.5);
  group.add(block(70, 56, 60, body, centre[0], centre[1], lensZ + 22 + 30));
  const lens = new THREE.Mesh(new THREE.CylinderGeometry(17, 19, 26, 24), matte(0x16181b, 0.35));
  lens.rotation.x = Math.PI / 2;
  lens.position.set(centre[0], centre[1], lensZ + 11);
  group.add(lens);
  // The arm runs to the side the picture is narrower along, out of the robots' way.
  const wide = Math.max(...xs) - Math.min(...xs) >= Math.max(...ys) - Math.min(...ys);
  const out = (values: number[]) => (Math.max(...values) - Math.min(...values)) / 2 + 160;
  const ways: { side: Xy; reach: number }[] = [
    { side: [1, 0], reach: out(xs) },
    { side: [-1, 0], reach: out(xs) },
  ];
  ways.splice(wide ? 0 : 2, 0, { side: [0, 1], reach: out(ys) }, { side: [0, -1], reach: out(ys) });
  const { side, reach } = postWay(centre, ways, taken);
  const steel = metal(STEEL);
  const armZ = lensZ + 82 + 15;
  const arm = block(side[0] ? reach : 30, side[0] ? 30 : reach, 30, steel, centre[0] + (side[0] * reach) / 2, centre[1] + (side[1] * reach) / 2, armZ);
  group.add(arm);
  const postHeight = armZ + 15 - ground;
  group.add(block(40, 40, postHeight, steel, centre[0] + side[0] * reach, centre[1] + side[1] * reach, ground + postHeight / 2));
  const corners = camera.outline.flatMap((p) => [new THREE.Vector3(centre[0], centre[1], lensZ - 2), new THREE.Vector3(p[0], p[1], floor + 1)]);
  const view = new THREE.LineSegments(
    new THREE.BufferGeometry().setFromPoints(corners),
    new THREE.LineBasicMaterial({ color: colour.clone(), transparent: true, opacity: 0.35 }),
  );
  group.add(view);
  return group;
}

/** What a frame or a belt covers seen from above, mm. */
export interface Footprint {
  xMin: number;
  xMax: number;
  yMin: number;
  yMax: number;
}

/** Half a camera's post, and the room left around it. */
const POST_CLEAR = 20 + 15;

/** The first way whose post stands clear of what is `taken`, else the one moved out the least. */
export function postWay(centre: Xy, ways: readonly { side: Xy; reach: number }[], taken: readonly Footprint[]): { side: Xy; reach: number } {
  const moved = ways.map(({ side, reach }) => {
    let r = reach;
    for (let i = 0; i <= taken.length; i++) {
      const [x, y] = [centre[0] + side[0] * r, centre[1] + side[1] * r];
      const c = POST_CLEAR - 0.01;
      const hit = taken.find((t) => x > t.xMin - c && x < t.xMax + c && y > t.yMin - c && y < t.yMax + c);
      if (!hit) break;
      const edge = side[0] > 0 ? hit.xMax - centre[0] : side[0] < 0 ? centre[0] - hit.xMin : side[1] > 0 ? hit.yMax - centre[1] : centre[1] - hit.yMin;
      r = edge + POST_CLEAR;
    }
    return { side, reach: r, by: r - reach };
  });
  return moved.find((w) => w.by === 0) ?? moved.reduce((a, b) => (b.reach < a.reach ? b : a));
}

/** A PLC's cabinet standing on `ground` at `at`, with its name. */
export function buildCabinet(name: string, at: Xy, ground: number): THREE.Group {
  const group = new THREE.Group();
  group.name = `cabinet:${name}`;
  group.userData = { cell: "cabinet" };
  const [w, d, h] = [400, 260, 700];
  group.add(block(w, d, h, metal(CABINET, 0.5), at[0], at[1], ground + h / 2));
  const seam = new THREE.LineSegments(
    new THREE.EdgesGeometry(new THREE.BoxGeometry(w - 30, 2, h - 40)),
    new THREE.LineBasicMaterial({ color: 0x8a9099 }),
  );
  seam.position.set(at[0], at[1] - d / 2 - 1, ground + h / 2);
  group.add(seam);
  const lamps = [0x22c55e, 0xf59e0b];
  lamps.forEach((colour, i) => {
    const lamp = new THREE.Mesh(new THREE.CylinderGeometry(9, 9, 6, 16), new THREE.MeshBasicMaterial({ color: colour }));
    lamp.rotation.x = Math.PI / 2;
    lamp.position.set(at[0] - 60 + i * 40, at[1] - d / 2 - 3, ground + h - 70);
    group.add(lamp);
  });
  const label = cellLabel(name, "r3d-machine-label");
  if (label) {
    label.position.set(at[0], at[1], ground + h + 20);
    group.add(label);
  }
  return group;
}

/**
 * A plain stand for a robot whose own frame is not known: four posts from the floor and a ring of beams around its
 * base. In the robot's own frame: `room` is how far out its widest part reaches from its
 * axis, `top` the height of its base, `ground` the floor's.
 */
export function buildStand(room: number, top: number, ground: number, colour: THREE.Color | number = STEEL): THREE.Group {
  const group = new THREE.Group();
  group.name = "stand";
  group.userData = { cell: "stand" };
  const b = SIZES.beam;
  const half = room + SIZES.standRoom + b / 2;
  const material = metal(typeof colour === "number" ? colour : colour.getHex(), 0.5);
  const height = top + b - ground;
  for (const [x, y] of [
    [-half, -half],
    [half, -half],
    [half, half],
    [-half, half],
  ]) {
    group.add(block(b, b, height, material, x, y, ground + height / 2));
  }
  for (const side of [-1, 1]) {
    group.add(block(2 * half + b, b, b, material, 0, side * half, top + b / 2));
    group.add(block(b, 2 * half + b, b, material, side * half, 0, top + b / 2));
    // The two cross beams the robot's plate is bolted under.
    group.add(block(2 * half, b, b, material, 0, side * SIZES.mount, top + b / 2));
  }
  return group;
}

/**
 * How far below the platform's joints the point the robot reports is drawn. A program's Z is
 * taught with the tool touching the part, so that point is the tool's tip: under the wrist
 * (axes 5 and 6 of a Delta X S) and the tool, or where the model says (`base`) when lower.
 */
export function dropOf(base: number, hang: number, toolLength: number): number {
  return Math.max(base, hang + toolLength);
}

/**
 * A robot's tool, its tip at the origin and its flange `length` above: a suction cup on a
 * bellows, a two-finger gripper, a pen, a laser head, or a plain flange for another tool.
 */
export function buildEffector(kind: string | null | undefined, length = usualToolLength(kind)): THREE.Group {
  const group = new THREE.Group();
  group.name = "effector";
  group.userData = { cell: "effector", kind: kind ?? "none" };
  if (!(length > 0)) return group;
  const steel = metal(STEEL, 0.35);
  const dark = matte(0x2b2e33, 0.6);
  const upright = (r1: number, r2: number, h: number, z: number, material: THREE.Material) => {
    const mesh = new THREE.Mesh(new THREE.CylinderGeometry(r1, r2, h, 28), material);
    mesh.rotation.x = Math.PI / 2;
    mesh.position.z = z + h / 2;
    group.add(mesh);
    return mesh;
  };
  // Every tool hangs from a flange bolted under the platform or the wrist.
  upright(22, 22, 6, length - 6, steel);
  if (kind === "vacuum") {
    const stem = length - 6 - 22;
    upright(5, 5, stem, 22, steel);
    for (let i = 0; i < 3; i++) upright(9 + (i % 2) * 2, 9 + (i % 2) * 2, 5, 6 + i * 5, dark);
    upright(13, 8, 6, 0, dark);
  } else if (kind === "gripper") {
    group.add(block(56, 30, 30, steel, 0, 0, length - 6 - 15));
    for (const side of [-1, 1]) group.add(block(8, 18, length - 36, dark, side * 14, 0, (length - 36) / 2));
  } else if (kind === "pen") {
    upright(9, 9, length - 20, 14, steel);
    upright(2, 9, 14, 0, dark);
  } else if (kind === "laser") {
    group.add(block(36, 36, length - 16, dark, 0, 0, (length - 16) / 2 + 10));
    upright(3, 7, 10, 0, steel);
  } else {
    upright(10, 10, length - 6, 0, steel);
  }
  return group;
}

/** How far a robot reaches out from its axis in XY: its widest part, resting. */
export function roomOf(robot: THREE.Object3D): number {
  const box = new THREE.Box3().setFromObject(robot);
  if (box.isEmpty()) return 0;
  return Math.max(Math.abs(box.min.x), Math.abs(box.max.x), Math.abs(box.min.y), Math.abs(box.max.y));
}

/** A tool of the cell, in the viewed robot's coordinates: where it is and whether it grips. */
export interface CellTool {
  x: number;
  y: number;
  z: number;
  on: boolean;
  /** The robot's id and name: the owner a program claims its parts for. */
  names?: readonly string[];
}

interface Look {
  colour: string;
  shape: "disc" | "bar";
  width: number;
  length: number;
  /** A practice part from a 3D file: drawn as its model (see [`modelTemplate`]). */
  model?: THREE.Object3D;
}

/**
 * A practice part's model as the 3D view draws it: read from its GLB (metres, Y up), turned
 * to the cell's millimetres with Z up, its outline centred on the origin and its bottom at 0.
 * Its height is in `userData.height`.
 */
export function modelTemplate(gltfScene: THREE.Object3D): THREE.Group {
  const turn = new THREE.Group();
  turn.rotation.x = Math.PI / 2;
  turn.scale.setScalar(1000);
  turn.add(gltfScene);
  const holder = new THREE.Group();
  holder.add(turn);
  holder.updateMatrixWorld(true);
  const box = new THREE.Box3().setFromObject(holder, true);
  const centre = box.getCenter(new THREE.Vector3());
  turn.position.set(-centre.x, -centre.y, -box.min.z);
  holder.userData.height = box.max.z - box.min.z;
  holder.traverse((node) => {
    node.userData.shared = true;
  });
  return holder;
}

/** A part claimed for the robot is the one its tool takes when it is this close (mm, XY). */
const CLAIMED_MM = 150;
/** With no claim (a program that does not claim its parts), a part this close is taken. */
const GRIP_MM = 40;
/** A part let go this close (mm, XY) to a place goes into it. */
const DROP_MM = 70;

/** The look of a part from its row: the practice part's model when its name is one. */
function lookOf(o: TrackedObject, colour: string, models?: ReadonlyMap<string, THREE.Object3D>): Look {
  const [w, l] = [o.width > 0 ? o.width : 24, o.length > 0 ? o.length : 24];
  const model = models?.get(o.label.trim().toLowerCase());
  return { colour, shape: Math.abs(w - l) < 0.15 * Math.max(w, l) ? "disc" : "bar", width: Math.min(w, l), length: Math.max(w, l), model };
}

/** How high a part of this look stands, mm. */
const heightOf = (look: Look): number => (look.model?.userData.height as number | undefined) ?? SIZES.part;

/** A part, its middle at the height of a plain part's middle (`SIZES.part / 2` above its bottom). */
function partMesh(look: Look): THREE.Object3D {
  if (look.model) {
    const group = new THREE.Group();
    const model = look.model.clone(true);
    model.position.z = -SIZES.part / 2;
    group.add(model);
    return group;
  }
  const material = matte(new THREE.Color(look.colour), 0.55);
  const geometry =
    look.shape === "disc"
      ? new THREE.CylinderGeometry(look.length / 2, look.length / 2, SIZES.part, 28).rotateX(Math.PI / 2)
      : new THREE.BoxGeometry(look.length, look.width, SIZES.part);
  return new THREE.Mesh(geometry, material);
}

/** An open carton around a place, its inside empty or with a part in it. */
function cartonMesh(o: TrackedObject): THREE.Group {
  const group = new THREE.Group();
  const side = Math.max(o.width, o.length, 30) + 2 * SIZES.cartonMargin;
  const wall = 3;
  const h = SIZES.cartonWall;
  const material = matte(CARTON, 0.9);
  group.add(block(side, side, wall, material, 0, 0, wall / 2));
  for (const s of [-1, 1]) {
    group.add(block(side, wall, h, material, 0, (s * (side - wall)) / 2, h / 2));
    group.add(block(wall, side, h, material, (s * (side - wall)) / 2, 0, h / 2));
  }
  return group;
}

/**
 * What rides the belts, kept between the tracking's answers: every part and carton of the
 * tracked lists, carried on with the belt's speed between answers, a part in each tool that
 * grips, and the parts put into cartons. A sensor stands where a list without a camera gets
 * its new places. A simulated robot the practice world plays holds what the world says it
 * took, nothing after a miss, and its miss leaves a red ring where its tool came down.
 */
export class Riders {
  readonly group = new THREE.Group();
  private lists: TrackedList[] = [];
  private at = 0;
  private fed = false;
  private things = new Map<string, THREE.Object3D>();
  private held = new Map<string, { key: string; look: Look; mesh: THREE.Object3D }>();
  /** The project's practice parts from 3D files, by lower-case name. */
  private models: ReadonlyMap<string, THREE.Object3D> = new Map();
  private filled = new Map<string, Look>();
  private grips = new Map<string, boolean>();
  private firstSeen = new Map<string, Xy>();
  private sensors = new Map<string, { group: THREE.Group; beam: THREE.Mesh; until: number }>();
  private known = new Set<string>();
  /** The practice world's latest answer, and how many tool switches it had counted. */
  private truth: PracticeWorld | null = null;
  private counted: number | null = null;
  /** Where each tool the world plays last switched on, by tool. */
  private downAt = new Map<string, { x: number; y: number; z: number }>();
  private misses: { mesh: THREE.Mesh; until: number }[] = [];
  private floor: number;
  private belts = new Map<string, NonNullable<ReturnType<typeof stripOf>>>();
  private colourOf: (list: TrackedList, o: TrackedObject) => string;

  constructor(floor: number, colourOf: (list: TrackedList, o: TrackedObject) => string) {
    this.floor = floor;
    this.colourOf = colourOf;
    this.group.name = "riders";
  }

  setFloor(floor: number) {
    if (floor === this.floor) return;
    this.floor = floor;
    this.clear();
  }

  /** The belts drawn, by job: what rides past a belt's ends has left it and is not drawn. */
  setBelts(belts: readonly CellBelt[]) {
    this.belts.clear();
    for (const belt of belts) {
      const strip = stripOf(belt.direction, belt.band);
      if (strip) this.belts.set(belt.job, strip);
    }
  }

  setColours(colourOf: (list: TrackedList, o: TrackedObject) => string) {
    this.colourOf = colourOf;
  }

  /** The project's practice parts from 3D files ([`modelTemplate`]s), by name: parts so named are drawn as their model. */
  setModels(models: ReadonlyMap<string, THREE.Object3D>) {
    if (models === this.models) return;
    this.models = models;
    // Drawn again with their models.
    for (const thing of this.things.values()) this.drop(thing);
    this.things.clear();
  }

  /** A new answer of the tracking, got at `at` (ms, performance clock), with the practice world's. */
  feed(lists: readonly TrackedList[], at: number, world: PracticeWorld | null = null) {
    this.see(world, at);
    // The first answer only says what is there already: no place comes in then.
    const watching = this.fed;
    this.fed = true;
    this.lists = [...lists];
    this.at = at;
    const wanted = new Set<string>();
    for (const list of lists) {
      for (const o of list.objects) {
        const key = `${list.list}:${o.uid}`;
        wanted.add(key);
        const fresh = !this.known.has(key);
        this.known.add(key);
        if (list.camera || !fresh || !watching) continue;
        this.firstSeen.set(key, [o.x, o.y]);
        this.placeSensor(list, o, at);
      }
    }
    for (const [key, thing] of this.things) {
      if (wanted.has(key)) continue;
      this.drop(thing);
      this.things.delete(key);
    }
    for (const key of [...this.firstSeen.keys()]) if (!wanted.has(key)) this.firstSeen.delete(key);
  }

  /** Bring everything to `now` (ms, performance clock); `tools` by robot. True while busy. */
  tick(now: number, tools: ReadonlyMap<string, CellTool>): boolean {
    const dt = Math.max(0, Math.min(2000, now - this.at)) / 1000;
    let busy = false;
    for (const [robot, tool] of tools) {
      const was = this.grips.get(robot) ?? false;
      const played = this.played(tool);
      if (tool.on && !was) {
        if (played) this.downAt.set(robot, { x: tool.x, y: tool.y, z: tool.z });
        else this.grip(robot, tool, dt);
      }
      if (!tool.on && was) this.letGo(robot, tool, dt);
      this.grips.set(robot, tool.on);
      if (played && tool.on && !this.held.has(robot)) this.gripTruly(robot, played, dt);
      const held = this.held.get(robot);
      if (held) held.mesh.position.set(tool.x, tool.y, tool.z - heightOf(held.look) + SIZES.part / 2);
    }
    for (const robot of [...this.held.keys()]) if (!tools.has(robot)) this.dropHeld(robot);
    const heldKeys = new Set([...this.held.values()].map((h) => h.key));
    for (const list of this.lists) {
      const moving = list.velocity[0] !== 0 || list.velocity[1] !== 0;
      if (moving) busy = true;
      const belt = list.job ? this.belts.get(list.job) : undefined;
      for (const o of list.objects) {
        const key = `${list.list}:${o.uid}`;
        const picked = o.state === "PICKED";
        const gone = list.camera && (picked || heldKeys.has(key));
        let thing = this.things.get(key);
        if (gone) {
          if (thing) thing.visible = false;
          continue;
        }
        if (!thing) {
          thing = list.camera ? partMesh(lookOf(o, this.colourOf(list, o), this.models)) : cartonMesh(o);
          thing.userData = { cell: list.camera ? "part" : "carton", key };
          this.things.set(key, thing);
          this.group.add(thing);
        }
        const x = o.x + list.velocity[0] * dt;
        const y = o.y + list.velocity[1] * dt;
        const along = belt ? x * belt.u[0] + y * belt.u[1] : 0;
        thing.visible = !belt || (along >= belt.from - 5 && along <= belt.to + 5);
        thing.position.set(x, y, this.floor + (list.camera ? SIZES.part / 2 : 0));
        thing.rotation.z = THREE.MathUtils.degToRad(o.angle);
        if (!list.camera) this.fill(thing, key, picked);
      }
    }
    this.misses = this.misses.filter((miss) => {
      if (now < miss.until) return true;
      this.drop(miss.mesh);
      return false;
    });
    if (this.misses.length > 0) busy = true;
    for (const sensor of this.sensors.values()) {
      const lit = now < sensor.until;
      (sensor.beam.material as THREE.MeshBasicMaterial).opacity = lit ? 0.9 : 0.25;
      if (lit) busy = true;
    }
    return busy;
  }

  /**
   * The tool came on: it holds the part the tracking says this robot claimed (its owner is
   * the robot's id or name). A program that claims nothing: the part nearest the tool.
   */
  private grip(robot: string, tool: CellTool, dt: number) {
    const names = (tool.names ?? []).filter(Boolean).map((n) => n.toLowerCase());
    const mine = (o: TrackedObject) => o.state === "CLAIMED" && o.owner != null && names.includes(o.owner.toLowerCase());
    const anyClaim = this.lists.some((l) => l.camera && l.objects.some(mine));
    let best: { key: string; look: Look; d: number } | null = null;
    for (const list of this.lists) {
      if (!list.camera) continue;
      for (const o of list.objects) {
        if (o.state === "PICKED" || (anyClaim && !mine(o))) continue;
        const d = Math.hypot(o.x + list.velocity[0] * dt - tool.x, o.y + list.velocity[1] * dt - tool.y);
        if (d < (anyClaim ? CLAIMED_MM : GRIP_MM) && (!best || d < best.d)) best = { key: `${list.list}:${o.uid}`, look: lookOf(o, this.colourOf(list, o), this.models), d };
      }
    }
    if (!best) return;
    const mesh = partMesh(best.look);
    mesh.userData = { cell: "held", robot };
    this.group.add(mesh);
    this.held.set(robot, { key: best.key, look: best.look, mesh });
  }

  /** The robot id of a tool the practice world plays, or null. */
  private played(tool: CellTool): string | null {
    return (tool.names ?? []).find((n) => n && this.truth?.robots.includes(n)) ?? null;
  }

  /**
   * The world's latest answer: a tool switch it counted since the last one that missed
   * leaves a ring where that robot's tool came down.
   */
  private see(world: PracticeWorld | null, at: number) {
    this.truth = world;
    if (!world) return;
    const total = world.taken + world.missed + world.putDown;
    const fresh = this.counted == null ? 0 : Math.max(0, total - this.counted);
    this.counted = total;
    for (const event of fresh > 0 ? world.events.slice(-fresh) : []) {
      if (event.kind !== "missed") continue;
      // Tools are keyed by robot id, the viewed robot's by "".
      const down = this.downAt.get(event.robot) ?? (this.viewed.includes(event.robot) ? this.downAt.get("") : undefined);
      if (down) this.ringAt(down, at);
    }
  }

  /** The viewed robot's id and name: its tool is keyed "". */
  private viewed: readonly string[] = [];
  setViewed(names: readonly string[]) {
    this.viewed = names;
  }

  private ringAt(down: { x: number; y: number; z: number }, at: number) {
    const ring = new THREE.Mesh(new THREE.TorusGeometry(14, 2.2, 8, 32), new THREE.MeshBasicMaterial({ color: "#e5484d" }));
    ring.position.set(down.x, down.y, Math.max(this.floor + 1, down.z));
    ring.userData = { cell: "miss" };
    this.group.add(ring);
    this.misses.push({ mesh: ring, until: at + 4000 });
    while (this.misses.length > 20) this.drop(this.misses.shift()!.mesh);
  }

  /** A tool the world plays holds what the world says: the look of the part nearest where it came down. */
  private gripTruly(robot: string, id: string, dt: number) {
    const part = this.truth?.holding.find((h) => h.robot === id);
    if (!part) return;
    const down = this.downAt.get(robot);
    const colour = `rgb(${part.color[0]}, ${part.color[1]}, ${part.color[2]})`;
    let best: { key: string; look: Look; d: number } | null = null;
    if (down) {
      for (const list of this.lists) {
        if (!list.camera) continue;
        for (const o of list.objects) {
          if (o.state === "PICKED") continue;
          const d = Math.hypot(o.x + list.velocity[0] * dt - down.x, o.y + list.velocity[1] * dt - down.y);
          if (d < GRIP_MM && (!best || d < best.d)) best = { key: `${list.list}:${o.uid}`, look: { ...lookOf(o, colour), colour }, d };
        }
      }
    }
    // The world says which part it is: its model when it is a practice part from a 3D file.
    const model = this.models.get(part.part.trim().toLowerCase());
    const look = { ...(best?.look ?? { colour, shape: "disc" as const, width: 24, length: 24 }), model };
    const mesh = partMesh(look);
    mesh.userData = { cell: "held", robot };
    this.group.add(mesh);
    this.held.set(robot, { key: best?.key ?? `world:${robot}`, look, mesh });
  }

  /** The tool let go: its part goes into the place nearest it, if one is that near. */
  private letGo(robot: string, tool: CellTool, dt: number) {
    const held = this.held.get(robot);
    if (!held) return;
    let best: { key: string; d: number } | null = null;
    for (const list of this.lists) {
      if (list.camera) continue;
      for (const o of list.objects) {
        const d = Math.hypot(o.x + list.velocity[0] * dt - tool.x, o.y + list.velocity[1] * dt - tool.y);
        if (d < DROP_MM && (!best || d < best.d)) best = { key: `${list.list}:${o.uid}`, d };
      }
    }
    if (best) this.filled.set(best.key, held.look);
    this.dropHeld(robot);
  }

  private dropHeld(robot: string) {
    const held = this.held.get(robot);
    if (!held) return;
    this.drop(held.mesh);
    this.held.delete(robot);
  }

  /** A carton shows the part put into it; a place filled out of sight shows a grey one. */
  private fill(carton: THREE.Object3D, key: string, picked: boolean) {
    const look = this.filled.get(key) ?? (picked ? { colour: "#8a8f99", shape: "disc" as const, width: 24, length: 24 } : null);
    const inside = carton.children.find((c) => c.userData.cell === "content");
    if (!look) return;
    const model = look.model?.uuid ?? null;
    if (inside && inside.userData.colour === look.colour && inside.userData.model === model) return;
    if (inside) {
      carton.remove(inside);
      this.drop(inside);
    }
    const part = partMesh(look);
    part.userData = { cell: "content", colour: look.colour, model };
    part.position.z = 3 + SIZES.part / 2;
    carton.add(part);
  }

  /**
   * The sensor of a list without a camera stands beside the belt where its places come in
   * (the most upstream one seen coming in), its beam across the belt; it lights up when a
   * place comes in.
   */
  private placeSensor(list: TrackedList, o: TrackedObject, at: number) {
    const way = list.direction;
    if (way[0] === 0 && way[1] === 0) return;
    const v: Xy = [-way[1], way[0]];
    const firsts = [...this.firstSeen.entries()].filter(([k]) => k.startsWith(`${list.list}:`)).map(([, p]) => p);
    const along = Math.min(...firsts.map((p) => p[0] * way[0] + p[1] * way[1]));
    const acrossAll = firsts.map((p) => p[0] * v[0] + p[1] * v[1]);
    const half = Math.max(o.width, o.length, 30) / 2 + SIZES.cartonMargin;
    const near = Math.min(...acrossAll) - half - 60;
    const far = Math.max(...acrossAll) + half + 60;
    let sensor = this.sensors.get(list.list);
    if (!sensor) {
      const group = new THREE.Group();
      group.userData = { cell: "sensor", list: list.list };
      group.add(block(30, 30, 110, metal(STEEL), 0, 0, 55 - 40));
      group.add(block(30, 40, 34, matte(0x1f6feb, 0.4), 0, 0, 50));
      const beam = new THREE.Mesh(
        new THREE.CylinderGeometry(1.5, 1.5, 1, 8),
        new THREE.MeshBasicMaterial({ color: 0xef4444, transparent: true, opacity: 0.25, depthWrite: false }),
      );
      beam.userData = { cell: "beam" };
      group.add(beam);
      const label = cellLabel(list.job ?? list.list, "r3d-machine-label");
      if (label) {
        label.position.set(0, 0, 110);
        group.add(label);
      }
      sensor = { group, beam, until: 0 };
      this.sensors.set(list.list, sensor);
      this.group.add(group);
    }
    // In the sensor's group: Y runs across the belt, towards the far side.
    sensor.group.position.set(along * way[0] + near * v[0], along * way[1] + near * v[1], this.floor);
    sensor.group.rotation.z = Math.atan2(v[1], v[0]) - Math.PI / 2;
    const length = far - near;
    sensor.beam.scale.set(1, length, 1);
    sensor.beam.position.set(0, length / 2, 50);
    sensor.until = at + 400;
  }

  /** Forget everything drawn (another floor, or the view closes). */
  clear() {
    for (const thing of this.things.values()) this.drop(thing);
    this.things.clear();
    for (const robot of [...this.held.keys()]) this.dropHeld(robot);
    for (const sensor of this.sensors.values()) this.drop(sensor.group);
    this.sensors.clear();
    this.filled.clear();
    this.known.clear();
    this.firstSeen.clear();
    for (const miss of this.misses) this.drop(miss.mesh);
    this.misses = [];
    this.downAt.clear();
    this.truth = null;
    this.counted = null;
    this.lists = [];
    this.fed = false;
  }

  private drop(thing: THREE.Object3D) {
    thing.parent?.remove(thing);
    thing.traverse((node) => {
      // A practice part's model shares its geometry and textures with its template.
      if (node.userData.shared) return;
      const mesh = node as THREE.Mesh;
      mesh.geometry?.dispose();
      const material = mesh.material as THREE.Material | THREE.Material[] | undefined;
      if (Array.isArray(material)) material.forEach((m) => m.dispose());
      else material?.dispose();
      if ("element" in node && node.element instanceof HTMLElement) node.element.remove();
    });
  }
}
