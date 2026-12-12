// The cell around the robot in 3D: the table, the keep-out boxes, the belts and what the
// cameras see (stage 7's cell map), and a dry run's path with where the tool ran into
// something. Builders only: they make three.js objects in the robot's millimetres (Z up,
// negative downwards) for the view's `helpers` group, and know nothing of React or the page.
// Display only: nothing here sends anything to a device.
// OWNER: ui-robot3d.
import * as THREE from "three";
import { LineMaterial } from "three/addons/lines/LineMaterial.js";
import { LineSegments2 } from "three/addons/lines/LineSegments2.js";
import { LineSegmentsGeometry } from "three/addons/lines/LineSegmentsGeometry.js";
import { CSS2DObject } from "three/addons/renderers/CSS2DRenderer.js";
import type { DryRunCollision, DryRunPoint, KeepOut } from "../../api/types";
import type { CellBelt, CellCamera, Xy } from "../cellmap/model";

export interface CellColours {
  accent: THREE.Color;
  danger: THREE.Color;
  warning: THREE.Color;
  belt: THREE.Color;
  camera: THREE.Color;
  line: THREE.Color;
  dark: boolean;
}

export interface CellInput {
  /** Where the floor is when the table's height is not known (the reach's bottom). */
  floorZ: number;
  tableZ: number | null;
  boxes: KeepOut[];
  belts: CellBelt[];
  cameras: CellCamera[];
  colours: CellColours;
}

/**
 * The order things are drawn in, among the see-through ones (three.js draws every opaque
 * thing, the robot, first). Translucent surfaces never write depth, so the robot always
 * shows through them, and what lies on the table is drawn after the table.
 */
export const CELL_ORDER = {
  table: 1,
  belt: 2,
  camera: 3,
  box: 4,
  boxEdge: 5,
  path: 6,
  collision: 9,
} as const;

/** Things lying on the table sit this far above it, so they never flicker into it (mm). */
const LIFT = { belt: 0.6, chevron: 1.2, camera: 1.5, label: 2 } as const;

/** Around the reach and everything on it, the table runs on this far (mm). */
const TABLE_MARGIN = 40;

/** A colour and how opaque it is. */
interface Look {
  colour: THREE.Color;
  opacity: number;
}

/** How a box or the table looks normally and when the tool ran into it. */
interface Looks {
  fill: Look;
  edge: Look;
}

function looksOf(colour: THREE.Color, dark: boolean, kind: "box" | "table", hit: boolean): Looks {
  if (kind === "box") {
    return hit
      ? { fill: { colour, opacity: dark ? 0.42 : 0.36 }, edge: { colour, opacity: 1 } }
      : { fill: { colour, opacity: dark ? 0.2 : 0.16 }, edge: { colour, opacity: dark ? 0.85 : 0.9 } };
  }
  return hit
    ? { fill: { colour, opacity: dark ? 0.22 : 0.18 }, edge: { colour, opacity: 0.95 } }
    : { fill: { colour, opacity: dark ? 0.07 : 0.06 }, edge: { colour, opacity: dark ? 0.55 : 0.5 } };
}

function paint(material: THREE.Material & { color: THREE.Color }, look: Look) {
  material.color.copy(look.colour);
  material.opacity = look.opacity;
}

/** A see-through surface: it never hides the robot. */
function surface(look: Look): THREE.MeshBasicMaterial {
  return new THREE.MeshBasicMaterial({
    color: look.colour.clone(),
    opacity: look.opacity,
    transparent: true,
    depthWrite: false,
    side: THREE.DoubleSide,
  });
}

function lines(look: Look): THREE.LineBasicMaterial {
  return new THREE.LineBasicMaterial({ color: look.colour.clone(), opacity: look.opacity, transparent: true });
}

function dashes(look: Look, dash: number, gap: number): THREE.LineDashedMaterial {
  return new THREE.LineDashedMaterial({
    color: look.colour.clone(),
    opacity: look.opacity,
    transparent: true,
    dashSize: dash,
    gapSize: gap,
  });
}

/**
 * A name on the view (a CSS2D label of class `r3d-cell-label`, plus `modifier`); null where
 * there is no page (the tests run without one).
 */
export function cellLabel(text: string, modifier?: string): CSS2DObject | null {
  if (typeof document === "undefined") return null;
  const element = document.createElement("span");
  element.className = modifier ? `r3d-cell-label ${modifier}` : "r3d-cell-label";
  element.textContent = text;
  return new CSS2DObject(element);
}

const loopAt = (polygon: readonly Xy[], z: number) => polygon.map((p) => new THREE.Vector3(p[0], p[1], z));

/** The XY rectangle the table must cover: the reach, the boxes, the belts and the cameras. */
export function tableExtent(input: CellInput, reach: number): { xMin: number; xMax: number; yMin: number; yMax: number } {
  const r = Math.max(0, reach) * 1.15;
  let xMin = -r;
  let xMax = r;
  let yMin = -r;
  let yMax = r;
  const take = (x: number, y: number) => {
    if (!Number.isFinite(x) || !Number.isFinite(y)) return;
    xMin = Math.min(xMin, x);
    xMax = Math.max(xMax, x);
    yMin = Math.min(yMin, y);
    yMax = Math.max(yMax, y);
  };
  for (const box of input.boxes) {
    take(box.xMin, box.yMin);
    take(box.xMax, box.yMax);
  }
  for (const belt of input.belts) for (const p of belt.band) take(p[0], p[1]);
  for (const camera of input.cameras) for (const p of camera.outline) take(p[0], p[1]);
  const round = (v: number, up: boolean) => (up ? Math.ceil(v / 10) * 10 : Math.floor(v / 10) * 10);
  return {
    xMin: round(xMin - TABLE_MARGIN, false),
    xMax: round(xMax + TABLE_MARGIN, true),
    yMin: round(yMin - TABLE_MARGIN, false),
    yMax: round(yMax + TABLE_MARGIN, true),
  };
}

function buildTable(input: CellInput, reach: number, z: number): THREE.Group {
  const { colours } = input;
  const extent = tableExtent(input, reach);
  const width = extent.xMax - extent.xMin;
  const depth = extent.yMax - extent.yMin;
  const normal = looksOf(colours.line, colours.dark, "table", false);
  const group = new THREE.Group();
  group.name = "table";
  group.userData = {
    cell: "tableGroup",
    hit: false,
    looks: { normal, hit: looksOf(colours.danger, colours.dark, "table", true) },
  };
  const plane = new THREE.Mesh(new THREE.PlaneGeometry(width, depth), surface(normal.fill));
  plane.position.set(extent.xMin + width / 2, extent.yMin + depth / 2, z);
  plane.renderOrder = CELL_ORDER.table;
  plane.userData = { cell: "table" };
  const corners = [
    [extent.xMin, extent.yMin],
    [extent.xMax, extent.yMin],
    [extent.xMax, extent.yMax],
    [extent.xMin, extent.yMax],
  ] as Xy[];
  const edge = new THREE.LineLoop(new THREE.BufferGeometry().setFromPoints(loopAt(corners, z)), lines(normal.edge));
  edge.renderOrder = CELL_ORDER.table;
  edge.userData = { cell: "tableEdge" };
  group.add(plane, edge);
  return group;
}

function buildBox(box: KeepOut, index: number, floor: number, colours: CellColours): THREE.Group {
  const width = Math.max(1, box.xMax - box.xMin);
  const depth = Math.max(1, box.yMax - box.yMin);
  // A box whose top is under the floor still shows as a thin slab on the floor.
  const height = Math.max(1, box.topZ - floor);
  const normal = looksOf(colours.warning, colours.dark, "box", false);
  const group = new THREE.Group();
  group.name = `keepOut:${box.name}`;
  group.position.set((box.xMin + box.xMax) / 2, (box.yMin + box.yMax) / 2, floor + height / 2);
  group.userData = {
    cell: "keepOut",
    index,
    hit: false,
    looks: { normal, hit: looksOf(colours.danger, colours.dark, "box", true) },
  };
  const geometry = new THREE.BoxGeometry(width, depth, height);
  const solid = new THREE.Mesh(geometry, surface(normal.fill));
  solid.renderOrder = CELL_ORDER.box;
  solid.userData = { cell: "box", index };
  const edges = new THREE.LineSegments(new THREE.EdgesGeometry(geometry), lines(normal.edge));
  edges.renderOrder = CELL_ORDER.boxEdge;
  edges.userData = { cell: "boxEdge", index };
  group.add(solid, edges);
  const label = cellLabel(box.name);
  if (label) {
    label.position.set(0, 0, height / 2 + 6);
    group.add(label);
  }
  return group;
}

/** The chevrons along a belt: two short lines each, pointing the way the parts ride. */
export function chevronsOf(belt: CellBelt, z: number): THREE.Vector3[] {
  const length = Math.hypot(belt.direction[0], belt.direction[1]);
  if (!(length > 1e-9) || belt.band.length < 3) return [];
  const u: Xy = [belt.direction[0] / length, belt.direction[1] / length];
  const v: Xy = [-u[1], u[0]];
  const along = belt.band.map((p) => p[0] * u[0] + p[1] * u[1]);
  const across = belt.band.map((p) => p[0] * v[0] + p[1] * v[1]);
  const from = Math.min(...along);
  const to = Math.max(...along);
  const middle = (Math.min(...across) + Math.max(...across)) / 2;
  const wide = Math.max(...across) - Math.min(...across);
  const half = Math.max(4, Math.min(wide * 0.3, 18));
  const long = half * 0.8;
  const gap = Math.max(60, long * 4);
  const count = Math.min(80, Math.floor((to - from) / gap));
  const out: THREE.Vector3[] = [];
  const at = (a: number, c: number) => new THREE.Vector3(a * u[0] + c * v[0], a * u[1] + c * v[1], z);
  const first = from + (to - from - (count - 1) * gap) / 2;
  for (let n = 0; n < count; n++) {
    const a = first + n * gap;
    const tip = at(a + long / 2, middle);
    out.push(at(a - long / 2, middle + half), tip, tip.clone(), at(a - long / 2, middle - half));
  }
  return out;
}

function buildBelt(belt: CellBelt, index: number, floor: number, colours: CellColours): THREE.Group {
  const group = new THREE.Group();
  group.name = `belt:${belt.job}`;
  group.userData = { cell: "belt", index };
  // The belt itself is its conveyor (cellEquipment): only the way it runs is drawn here.
  const chevrons = chevronsOf(belt, floor + LIFT.chevron);
  if (chevrons.length > 0) {
    const arrows = new THREE.LineSegments(
      new THREE.BufferGeometry().setFromPoints(chevrons),
      lines({ colour: colours.belt, opacity: colours.dark ? 0.9 : 0.85 }),
    );
    arrows.renderOrder = CELL_ORDER.belt;
    arrows.userData = { cell: "beltChevrons", index };
    group.add(arrows);
  }
  return group;
}

function buildCamera(camera: CellCamera, index: number, floor: number, colours: CellColours): THREE.Group {
  const group = new THREE.Group();
  group.name = `camera:${camera.camera}`;
  group.userData = { cell: "camera", index };
  const z = floor + LIFT.camera;
  const loop = (polygon: readonly Xy[], material: THREE.Material) => {
    const line = new THREE.LineLoop(new THREE.BufferGeometry().setFromPoints(loopAt(polygon, z)), material);
    line.computeLineDistances();
    line.renderOrder = CELL_ORDER.camera;
    return line;
  };
  if (camera.outline.length >= 3) group.add(loop(camera.outline, dashes({ colour: colours.camera, opacity: colours.dark ? 0.9 : 0.85 }, 8, 5)));
  for (const region of camera.regions) {
    if (region.length >= 3) group.add(loop(region, dashes({ colour: colours.camera, opacity: colours.dark ? 0.65 : 0.6 }, 3, 4)));
  }
  // The name at the picture's first corner, as the 2D view puts it at the frame's corner.
  const label = camera.outline.length > 0 ? cellLabel(camera.camera, "is-camera") : null;
  if (label) {
    label.position.set(camera.outline[0][0], camera.outline[0][1], floor + LIFT.label);
    group.add(label);
  }
  return group;
}

export function buildCell(input: CellInput, reach: number): THREE.Group {
  const cell = new THREE.Group();
  cell.name = "cell";
  cell.userData = { cell: "cell" };
  const floor = input.tableZ ?? input.floorZ;
  if (input.tableZ !== null && Number.isFinite(input.tableZ)) cell.add(buildTable(input, reach, input.tableZ));
  input.belts.forEach((belt, i) => cell.add(buildBelt(belt, i, floor, input.colours)));
  input.cameras.forEach((camera, i) => cell.add(buildCamera(camera, i, floor, input.colours)));
  input.boxes.forEach((box, i) => cell.add(buildBox(box, i, floor, input.colours)));
  return cell;
}

/** The group of box `index` in a cell made by `buildCell`. */
export function boxGroup(cell: THREE.Object3D, index: number): THREE.Group | undefined {
  return cell.children.find((c): c is THREE.Group => c.userData.cell === "keepOut" && c.userData.index === index);
}

/** Paint a box's or the table's group as hit or not. */
function markHit(group: THREE.Object3D | undefined, hit: boolean): boolean {
  if (!group || group.userData.hit === hit) return false;
  const looks = (group.userData.looks as { normal: Looks; hit: Looks })[hit ? "hit" : "normal"];
  for (const child of group.children) {
    if (child instanceof THREE.Mesh) paint(child.material as THREE.MeshBasicMaterial, looks.fill);
    else if (child instanceof THREE.Line) paint(child.material as THREE.LineBasicMaterial, looks.edge);
    else if (child instanceof CSS2DObject) child.element.classList.toggle("is-hit", hit);
  }
  group.userData.hit = hit;
  return true;
}

export function setBoxHit(cell: THREE.Group, index: number, hit: boolean): boolean {
  return markHit(boxGroup(cell, index), hit);
}

export function setTableHit(cell: THREE.Group, hit: boolean): boolean {
  return markHit(
    cell.children.find((c) => c.userData.cell === "tableGroup"),
    hit,
  );
}

export function moveBox(cell: THREE.Group, index: number, dx: number, dy: number): void {
  const group = boxGroup(cell, index);
  if (!group || !Number.isFinite(dx) || !Number.isFinite(dy)) return;
  group.position.x += dx;
  group.position.y += dy;
  group.updateMatrixWorld(true);
}

/**
 * A path split by the tool: the line from a point to the next one is "on" when the tool was
 * on at its start (the dry run keeps a point wherever the tool switches). Zero-length steps
 * are dropped.
 */
export function splitPath(points: readonly DryRunPoint[]): { on: THREE.Vector3[]; off: THREE.Vector3[] } {
  const on: THREE.Vector3[] = [];
  const off: THREE.Vector3[] = [];
  for (let i = 1; i < points.length; i++) {
    const a = points[i - 1];
    const b = points[i];
    if (![a.x, a.y, a.z, b.x, b.y, b.z].every(Number.isFinite)) continue;
    if (a.x === b.x && a.y === b.y && a.z === b.z) continue;
    (a.tool ? on : off).push(new THREE.Vector3(a.x, a.y, a.z), new THREE.Vector3(b.x, b.y, b.z));
  }
  return { on, off };
}

export function buildPath(points: readonly DryRunPoint[], colours: CellColours): THREE.Group {
  const group = new THREE.Group();
  group.name = "path";
  group.userData = { cell: "path" };
  const { on, off } = splitPath(points);
  if (off.length > 0) {
    // Travel with the tool off: dashed and quieter.
    const travel = new THREE.LineSegments(
      new THREE.BufferGeometry().setFromPoints(off),
      dashes({ colour: colours.line, opacity: colours.dark ? 0.85 : 0.75 }, 5, 4),
    );
    travel.computeLineDistances();
    travel.renderOrder = CELL_ORDER.path;
    travel.userData = { cell: "pathOff" };
    group.add(travel);
  }
  if (on.length > 0) {
    // With the tool on: solid, in the accent. Two lines a hair apart read thicker than one
    // (WebGL draws every line 1 px wide) without the fat-line shaders.
    const geometry = new THREE.BufferGeometry().setFromPoints(on);
    const material = lines({ colour: colours.accent, opacity: 1 });
    const work = new THREE.LineSegments(geometry, material);
    work.renderOrder = CELL_ORDER.path;
    work.userData = { cell: "pathOn" };
    const twin = new THREE.LineSegments(geometry, material);
    twin.position.z = 0.6;
    twin.renderOrder = CELL_ORDER.path;
    twin.userData = { cell: "pathOnTwin" };
    group.add(work, twin);
  }
  return group;
}

export function buildCollisions(collisions: readonly DryRunCollision[], colours: CellColours): THREE.Group {
  const group = new THREE.Group();
  group.name = "collisions";
  group.userData = { cell: "collisions" };
  if (collisions.length === 0) return group;
  // Shared by every marker; drawn over everything so a hit inside a box or under the arms
  // still shows.
  const ball = new THREE.SphereGeometry(3.5, 12, 8);
  const cross = new THREE.BufferGeometry().setFromPoints(
    [
      [-9, 0, 0, 9, 0, 0],
      [0, -9, 0, 0, 9, 0],
      [0, 0, -9, 0, 0, 9],
    ].flatMap(([a, b, c, d, e, f]) => [new THREE.Vector3(a, b, c), new THREE.Vector3(d, e, f)]),
  );
  const ballMaterial = new THREE.MeshBasicMaterial({ color: colours.danger.clone(), transparent: true, depthTest: false, depthWrite: false });
  const crossMaterial = new THREE.LineBasicMaterial({ color: colours.danger.clone(), transparent: true, depthTest: false, depthWrite: false });
  collisions.forEach((collision, index) => {
    const { x, y, z } = collision.at;
    if (![x, y, z].every(Number.isFinite)) return;
    const marker = new THREE.Group();
    marker.position.set(x, y, z);
    marker.userData = { collision: index };
    const dot = new THREE.Mesh(ball, ballMaterial);
    dot.renderOrder = CELL_ORDER.collision;
    dot.userData = { collision: index };
    const lines3 = new THREE.LineSegments(cross, crossMaterial);
    lines3.renderOrder = CELL_ORDER.collision;
    lines3.userData = { collision: index };
    marker.add(dot, lines3);
    group.add(marker);
  });
  return group;
}

/**
 * The trail the tool's tip left while the robot moved (null splits it): a warm line, drawn
 * over the scene so the arm does not hide it.
 */
export function buildTrail(points: readonly ([number, number, number] | null)[]): THREE.Group {
  const group = new THREE.Group();
  group.name = "trail";
  group.userData = { cell: "trail" };
  const pairs: THREE.Vector3[] = [];
  for (let i = 1; i < points.length; i++) {
    const a = points[i - 1];
    const b = points[i];
    if (a && b) pairs.push(new THREE.Vector3(...a), new THREE.Vector3(...b));
  }
  if (pairs.length === 0) return group;
  // A few pixels wide whatever the zoom: a plain line is one pixel, too thin to see in a small view.
  const geometry = new LineSegmentsGeometry().setPositions(pairs.flatMap((v) => [v.x, v.y, v.z]));
  const material = new LineMaterial({ color: 0xf59e0b, linewidth: 3, transparent: true, opacity: 0.95, depthTest: false });
  const line = new LineSegments2(geometry, material);
  line.renderOrder = 12;
  line.userData = { cell: "trailLine" };
  group.add(line);
  return group;
}

export function disposeCell(group: THREE.Object3D): void {
  const geometries = new Set<THREE.BufferGeometry>();
  const materials = new Set<THREE.Material>();
  for (const child of [...group.children]) {
    child.traverse((node) => {
      const mesh = node as THREE.Mesh;
      if (mesh.geometry) geometries.add(mesh.geometry);
      const material = mesh.material as THREE.Material | THREE.Material[] | undefined;
      if (Array.isArray(material)) material.forEach((m) => materials.add(m));
      else if (material) materials.add(material);
      if (node instanceof CSS2DObject) node.element.remove();
    });
    group.remove(child);
  }
  geometries.forEach((g) => g.dispose());
  materials.forEach((m) => m.dispose());
}
