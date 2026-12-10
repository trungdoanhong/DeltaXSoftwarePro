// The cell in 3D: boxes stand on the table up to their top, the table sits at its height and
// holds what is on it, belts lie on the floor, hits and moves change the objects in place,
// the path splits where the tool switches, and everything made here can be freed.
import * as THREE from "three";
import { describe, expect, it } from "vitest";
import type { DryRunCollision, DryRunPoint, KeepOut } from "../../api/types";
import type { CellBelt, CellCamera } from "../cellmap/model";
import {
  boxGroup,
  buildCell,
  buildCollisions,
  buildPath,
  chevronsOf,
  disposeCell,
  moveBox,
  setBoxHit,
  setTableHit,
  splitPath,
  tableExtent,
  type CellColours,
  type CellInput,
} from "./cellScene";

const colours = (dark = false): CellColours => ({
  accent: new THREE.Color("#2563eb"),
  danger: new THREE.Color("#dc2626"),
  warning: new THREE.Color("#d97706"),
  belt: new THREE.Color("#6b7280"),
  camera: new THREE.Color("#374151"),
  line: new THREE.Color("#9ca3af"),
  dark,
});

const boxes: KeepOut[] = [
  { name: "Feeder", xMin: 100, xMax: 160, yMin: -40, yMax: 20, topZ: -320 },
  { name: "Bin", xMin: -200, xMax: -150, yMin: 50, yMax: 130, topZ: -350 },
];

const belt: CellBelt = {
  job: "Pick",
  direction: [1, 0],
  speed: 50,
  band: [
    [-500, -260],
    [500, -260],
    [500, -160],
    [-500, -160],
  ],
};

const camera: CellCamera = {
  camera: "Top",
  jobs: ["Pick"],
  outline: [
    [-400, -280],
    [-250, -280],
    [-250, -140],
    [-400, -140],
  ],
  regions: [
    [
      [-380, -260],
      [-270, -260],
      [-270, -160],
    ],
  ],
};

const input = (over: Partial<CellInput> = {}): CellInput => ({
  floorZ: -420,
  tableZ: -400,
  boxes,
  belts: [belt],
  cameras: [camera],
  colours: colours(),
  ...over,
});

const boundsOf = (object: THREE.Object3D) => {
  let root = object;
  while (root.parent) root = root.parent;
  root.updateMatrixWorld(true);
  return new THREE.Box3().setFromObject(object);
};

const boxMesh = (cell: THREE.Object3D, index: number) => {
  let found: THREE.Mesh | undefined;
  cell.traverse((o) => {
    if (o instanceof THREE.Mesh && o.userData.cell === "box" && o.userData.index === index) found = o;
  });
  return found!;
};

const tableMesh = (cell: THREE.Object3D) => {
  let found: THREE.Mesh | undefined;
  cell.traverse((o) => {
    if (o instanceof THREE.Mesh && o.userData.cell === "table") found = o;
  });
  return found;
};

describe("buildCell", () => {
  it("marks the group and each box for picking", () => {
    const cell = buildCell(input(), 300);
    expect(cell.userData.cell).toBe("cell");
    expect(boxMesh(cell, 0).userData).toEqual({ cell: "box", index: 0 });
    expect(boxMesh(cell, 1).userData).toEqual({ cell: "box", index: 1 });
  });

  it("stands a box from the table up to its top, over its x and y", () => {
    const b = boundsOf(boxMesh(buildCell(input(), 300), 0));
    expect(b.min.x).toBeCloseTo(100);
    expect(b.max.x).toBeCloseTo(160);
    expect(b.min.y).toBeCloseTo(-40);
    expect(b.max.y).toBeCloseTo(20);
    expect(b.min.z).toBeCloseTo(-400);
    expect(b.max.z).toBeCloseTo(-320);
  });

  it("stands a box on the given floor when the table's height is not known", () => {
    const b = boundsOf(boxMesh(buildCell(input({ tableZ: null }), 300), 1));
    expect(b.min.z).toBeCloseTo(-420);
    expect(b.max.z).toBeCloseTo(-350);
  });

  it("puts the table at its height, around the reach and what lies on it", () => {
    const cell = buildCell(input(), 300);
    const table = tableMesh(cell)!;
    const b = boundsOf(table);
    expect(b.min.z).toBeCloseTo(-400);
    expect(b.max.z).toBeCloseTo(-400);
    // The reach (300 × 1.15) and the belt (±500 in X, down to −260 in Y) fit on it.
    expect(b.min.x).toBeLessThanOrEqual(-500);
    expect(b.max.x).toBeGreaterThanOrEqual(500);
    expect(b.min.y).toBeLessThanOrEqual(-345);
    expect(b.max.y).toBeGreaterThanOrEqual(345);
    const material = table.material as THREE.MeshBasicMaterial;
    expect(material.depthWrite).toBe(false);
    expect(material.transparent).toBe(true);
  });

  it("draws no table without its height", () => {
    expect(tableMesh(buildCell(input({ tableZ: null }), 300))).toBeUndefined();
  });

  it("lays the belt's band just above the floor", () => {
    const cell = buildCell(input(), 300);
    let band: THREE.Mesh | undefined;
    cell.traverse((o) => {
      if (o instanceof THREE.Mesh && o.userData.cell === "beltBand") band = o;
    });
    const b = boundsOf(band!);
    expect(b.min.z).toBeGreaterThan(-400);
    expect(b.max.z).toBeLessThan(-398);
    expect(b.min.x).toBeCloseTo(-500);
    expect(b.max.y).toBeCloseTo(-160);
  });

  it("points the chevrons the way the belt runs", () => {
    const v = chevronsOf(belt, -399);
    expect(v.length).toBeGreaterThan(0);
    expect(v.length % 4).toBe(0);
    for (let i = 0; i < v.length; i += 4) {
      // Both wings end at the tip, ahead of them along +X, on the band's middle line.
      expect(v[i + 1].x).toBeGreaterThan(v[i].x);
      expect(v[i + 2].x).toBeGreaterThan(v[i + 3].x);
      expect(v[i + 1].y).toBeCloseTo(-210);
      expect(v[i].z).toBe(-399);
    }
    expect(chevronsOf({ ...belt, direction: [0, 0] }, 0)).toEqual([]);
  });

  it("keeps the table under the belts and the cameras", () => {
    const extent = tableExtent(input({ cameras: [{ ...camera, outline: [[-900, 0], [-800, 0], [-800, 100]] }] }), 100);
    expect(extent.xMin).toBeLessThanOrEqual(-900);
    expect(extent.xMax).toBeGreaterThanOrEqual(500);
  });
});

describe("hits and moves", () => {
  it("paints a box as hit and back", () => {
    const cell = buildCell(input(), 300);
    const material = boxMesh(cell, 0).material as THREE.MeshBasicMaterial;
    const before = material.opacity;
    expect(setBoxHit(cell, 0, true)).toBe(true);
    expect(material.color.getHex()).toBe(colours().danger.getHex());
    expect(material.opacity).toBeGreaterThan(before);
    // The other box is untouched.
    expect((boxMesh(cell, 1).material as THREE.MeshBasicMaterial).color.getHex()).toBe(colours().warning.getHex());
    expect(setBoxHit(cell, 0, true)).toBe(false);
    expect(setBoxHit(cell, 0, false)).toBe(true);
    expect(material.color.getHex()).toBe(colours().warning.getHex());
    expect(material.opacity).toBeCloseTo(before);
    expect(setBoxHit(cell, 7, true)).toBe(false);
  });

  it("paints the table as hit and back", () => {
    const cell = buildCell(input(), 300);
    const material = tableMesh(cell)!.material as THREE.MeshBasicMaterial;
    const before = material.opacity;
    expect(setTableHit(cell, true)).toBe(true);
    expect(material.color.getHex()).toBe(colours().danger.getHex());
    expect(material.opacity).toBeGreaterThan(before);
    expect(setTableHit(cell, true)).toBe(false);
    expect(setTableHit(cell, false)).toBe(true);
    expect(material.opacity).toBeCloseTo(before);
    expect(setTableHit(buildCell(input({ tableZ: null }), 300), true)).toBe(false);
  });

  it("moves a box in place", () => {
    const cell = buildCell(input(), 300);
    const group = boxGroup(cell, 0)!;
    const mesh = boxMesh(cell, 0);
    moveBox(cell, 0, 25, -10);
    expect(boxGroup(cell, 0)).toBe(group);
    expect(boxMesh(cell, 0)).toBe(mesh);
    const b = boundsOf(mesh);
    expect(b.min.x).toBeCloseTo(125);
    expect(b.max.x).toBeCloseTo(185);
    expect(b.min.y).toBeCloseTo(-50);
    expect(b.max.y).toBeCloseTo(10);
    expect(b.min.z).toBeCloseTo(-400);
    expect(b.max.z).toBeCloseTo(-320);
  });
});

describe("the dry run path", () => {
  const points: DryRunPoint[] = [
    { x: 0, y: 0, z: -300 },
    { x: 100, y: 0, z: -300, tool: false },
    { x: 100, y: 0, z: -380, tool: false },
    { x: 100, y: 0, z: -380, tool: true },
    { x: 100, y: 0, z: -300, tool: true },
    { x: -100, y: 0, z: -300, tool: true },
    { x: -100, y: 0, z: -300, tool: false },
    { x: 0, y: 0, z: -300, tool: false },
  ];

  it("splits where the tool switches, dropping steps that go nowhere", () => {
    const { on, off } = splitPath(points);
    expect(off.length).toBe(6);
    expect(on.length).toBe(4);
    expect(on[0].toArray()).toEqual([100, 0, -380]);
    expect(on[3].toArray()).toEqual([-100, 0, -300]);
  });

  it("draws the tool's travel quieter than its work", () => {
    const path = buildPath(points, colours(true));
    const off = path.children.find((c) => c.userData.cell === "pathOff") as THREE.LineSegments;
    const on = path.children.find((c) => c.userData.cell === "pathOn") as THREE.LineSegments;
    expect(off.geometry.getAttribute("position").count).toBe(6);
    expect(on.geometry.getAttribute("position").count).toBe(4);
    expect((on.material as THREE.LineBasicMaterial).color.getHex()).toBe(colours().accent.getHex());
    expect((off.material as THREE.Material).opacity).toBeLessThan((on.material as THREE.Material).opacity);
    expect(buildPath([], colours()).children).toHaveLength(0);
  });

  it("marks each collision where it happened", () => {
    const collisions: DryRunCollision[] = [
      { device: "r1", with: "keepOut", name: "Feeder", at: { x: 120, y: 0, z: -330 }, depthMm: 10, times: 1 },
      { device: "r1", with: "table", at: { x: 0, y: 0, z: -402 }, depthMm: 2, times: 1 },
    ];
    const group = buildCollisions(collisions, colours());
    expect(group.children).toHaveLength(2);
    expect(group.children[1].userData).toEqual({ collision: 1 });
    expect(group.children[1].position.toArray()).toEqual([0, 0, -402]);
    const dot = group.children[0].children.find((c) => c instanceof THREE.Mesh) as THREE.Mesh;
    expect(dot.userData).toEqual({ collision: 0 });
    expect((dot.material as THREE.Material).depthTest).toBe(false);
  });
});

describe("disposeCell", () => {
  it("frees everything and leaves the groups empty", () => {
    const cell = buildCell(input(), 300);
    const disposed: string[] = [];
    cell.traverse((o) => {
      const mesh = o as THREE.Mesh;
      mesh.geometry?.addEventListener("dispose", () => disposed.push("geometry"));
    });
    disposeCell(cell);
    expect(cell.children).toHaveLength(0);
    expect(disposed.length).toBeGreaterThan(0);
    for (const group of [buildPath([{ x: 0, y: 0, z: 0 }, { x: 1, y: 0, z: 0, tool: true }], colours()), buildCollisions([], colours())]) {
      disposeCell(group);
      expect(group.children).toHaveLength(0);
    }
  });
});
