// The machines of the cell in 3D: a conveyor lies under its belt with its top where parts
// lie and its cleats running with the belt, a camera hangs over its picture, stands say when
// two robots stand too near, and what rides the belts moves on with them, is held by a
// gripping tool and is put into a carton.
import * as THREE from "three";
import { describe, expect, it } from "vitest";
import type { TrackedList, TrackedObject } from "../../api/types";
import type { CellBelt, CellCamera } from "../cellmap/model";
import { buildCameraBody, buildConveyor, buildEffector, buildStand, dropOf, EFFECTOR_LENGTH, effectorLength, fitBelts, Riders, runConveyor, SIZES, standsApart, stripOf, type CellTool } from "./cellEquipment";

const belt: CellBelt = {
  job: "Parts",
  direction: [1, 0],
  speed: 30,
  band: [
    [-400, -60],
    [400, -60],
    [400, 60],
    [-400, 60],
  ],
};

function worldBox(object: THREE.Object3D): THREE.Box3 {
  object.updateMatrixWorld(true);
  return new THREE.Box3().setFromObject(object);
}

describe("a conveyor", () => {
  it("lies along its belt's strip, its top where the parts lie, its legs down to the floor", () => {
    expect(stripOf([0, 2], belt.band)).toMatchObject({ u: [0, 1], from: -60, to: 60 });
    const conveyor = buildConveyor(belt, -780, "Belt 1");
    const box = worldBox(conveyor);
    expect(box.min.x).toBeCloseTo(-400 - SIZES.rollerRadius, 0);
    expect(box.max.x).toBeCloseTo(400 + SIZES.rollerRadius, 0);
    // The rails stand a little above the belt; nothing else does.
    expect(box.max.z).toBeCloseTo(-780 + SIZES.railHeight, 3);
    expect(box.min.z).toBeCloseTo(-780 - SIZES.ground, 3);
    expect(Math.abs(box.min.y)).toBeGreaterThan(60);
  });

  it("turns with a belt that runs another way", () => {
    const across = buildConveyor({ ...belt, direction: [0, -1], band: belt.band.map(([x, y]) => [y, x]) }, -780, null);
    expect(across.rotation.z).toBeCloseTo(-Math.PI / 2, 6);
    const box = worldBox(across);
    expect(box.max.y - box.min.y).toBeGreaterThan(800);
  });

  it("runs its cleats on with the belt, a cleat's gap at most", () => {
    const conveyor = buildConveyor(belt, -780, null);
    const cleats = conveyor.children.find((c) => c.userData.cell === "cleats")!;
    expect(cleats.children.length).toBeGreaterThan(4);
    runConveyor(conveyor, 50);
    expect(cleats.position.x).toBe(50);
    runConveyor(conveyor, SIZES.cleatGap * 3 + 7);
    expect(cleats.position.x).toBeCloseTo(7, 6);
    runConveyor(conveyor, -10);
    expect(cleats.position.x).toBeCloseTo(SIZES.cleatGap - 10, 6);
  });
});

describe("a camera", () => {
  it("hangs over the middle of its picture, its post beside it standing on the floor", () => {
    const camera: CellCamera = {
      camera: "sim:belt",
      jobs: ["Parts"],
      outline: [
        [-100, -75],
        [100, -75],
        [100, 75],
        [-100, 75],
      ],
      regions: [],
    };
    const body = buildCameraBody(camera, -780, new THREE.Color("#555"));
    const box = worldBox(body);
    expect(box.min.z).toBeCloseTo(-780 - SIZES.ground, 3);
    expect(box.max.z).toBeGreaterThan(-780 + 250);
    const lens = body.children.find((c) => c instanceof THREE.Mesh && c.geometry instanceof THREE.CylinderGeometry)!;
    expect(lens.position.x).toBeCloseTo(0, 6);
    expect(lens.position.y).toBeCloseTo(0, 6);
  });
});

describe("stands", () => {
  it("say two robots stand too near when their stands would be one in the other", () => {
    const room = SIZES.standRoom + SIZES.beam;
    expect(standsApart({ x: 0, y: 0, room: 300 }, { x: 250, y: 0, room: 300 })).toEqual({ gap: 250, need: 600 + 2 * room });
    const apart = standsApart({ x: 0, y: 0, room: 300 }, { x: 900, y: 0, room: 300 });
    expect(apart.gap).toBeGreaterThan(apart.need);
  });

  it("go from the floor to just above the robot's base, around its widest part", () => {
    const box = worldBox(buildStand(300, 120, -1500));
    expect(box.min.z).toBeCloseTo(-1500, 6);
    expect(box.max.z).toBeCloseTo(120 + SIZES.beam, 6);
    expect(box.max.x).toBeCloseTo(300 + SIZES.standRoom + SIZES.beam, 6);
  });
});

const row = (over: Partial<TrackedObject>): TrackedObject => ({
  uid: 1,
  kind: 1,
  label: "Red disc",
  x: 0,
  y: 0,
  z: 0,
  width: 24,
  length: 24,
  angle: 0,
  state: "CONFIRMED",
  owner: null,
  ...over,
});

const parts = (objects: TrackedObject[]): TrackedList => ({ job: "Parts", list: "BeltParts", camera: true, direction: [1, 0], velocity: [30, 0], objects });
const cartons = (objects: TrackedObject[]): TrackedList => ({ job: "Cartons", list: "Cartons", camera: false, direction: [1, 0], velocity: [40, 0], objects });

const thingsOf = (riders: Riders, cell: string) => riders.group.children.filter((c) => c.userData.cell === cell && c.visible);

describe("what rides the belts", () => {
  it("is drawn on the floor where the tracking says, and carried on with the belt between answers", () => {
    const riders = new Riders(-780, () => "#ef4444");
    riders.feed([parts([row({ uid: 1, x: -100 }), row({ uid: 2, x: 50, width: 14, length: 36, angle: 30 })])], 1000);
    riders.tick(1000, new Map());
    const [disc, bar] = thingsOf(riders, "part");
    expect(disc.position.toArray()).toEqual([-100, 0, -780 + SIZES.part / 2]);
    expect(bar.rotation.z).toBeCloseTo(Math.PI / 6, 6);
    // Half a second later, 15 mm further along.
    expect(riders.tick(1500, new Map())).toBe(true);
    expect(disc.position.x).toBeCloseTo(-85, 6);
    // A part picked is no longer on the belt; one the tracking forgot is gone.
    riders.feed([parts([row({ uid: 1, x: -85, state: "PICKED" })])], 1500);
    riders.tick(1500, new Map());
    expect(thingsOf(riders, "part")).toHaveLength(0);
  });

  it("is held by a tool that grips over it, and goes into the carton it lets go over", () => {
    const riders = new Riders(-780, () => "#22c55e");
    riders.feed([parts([row({ uid: 7, x: 10 })]), cartons([row({ uid: 3, x: 200, y: -150, kind: 0, width: 30, length: 30 })])], 0);
    const tools = new Map<string, CellTool>([["robot1", { x: 12, y: 1, z: -780, on: false }]]);
    riders.tick(0, tools);
    tools.set("robot1", { x: 12, y: 1, z: -780, on: true });
    riders.tick(0, tools);
    const held = riders.group.children.find((c) => c.userData.cell === "held")!;
    expect(held).toBeDefined();
    expect(thingsOf(riders, "part")).toHaveLength(0);
    // It goes with the tool.
    tools.set("robot1", { x: 200, y: -150, z: -700, on: true });
    riders.tick(0, tools);
    expect(held.position.toArray()).toEqual([200, -150, -700 - SIZES.part / 2]);
    tools.set("robot1", { x: 201, y: -149, z: -765, on: false });
    riders.tick(0, tools);
    expect(riders.group.children.find((c) => c.userData.cell === "held")).toBeUndefined();
    const [carton] = thingsOf(riders, "carton");
    const content = carton.children.find((c) => c.userData.cell === "content")!;
    expect(content.userData.colour).toBe("#22c55e");
  });

  it("has a sensor where the places of a list without a camera come in, lit when one does", () => {
    const riders = new Riders(-780, () => "#888");
    riders.feed([cartons([])], 0);
    riders.feed([cartons([row({ uid: 1, x: -420, y: -150, kind: 0, width: 30, length: 30 })])], 100);
    const sensor = riders.group.children.find((c) => c.userData.cell === "sensor")!;
    expect(sensor).toBeDefined();
    expect(sensor.position.x).toBeCloseTo(-420, 6);
    // Beside the belt, on the near side of the places.
    expect(sensor.position.y).toBeLessThan(-150 - 15);
    expect(riders.tick(200, new Map())).toBe(true);
    const beam = sensor.children.find((c) => c.userData.cell === "beam") as THREE.Mesh;
    expect((beam.material as THREE.MeshBasicMaterial).opacity).toBeGreaterThan(0.5);
    riders.tick(900, new Map());
    expect((beam.material as THREE.MeshBasicMaterial).opacity).toBeLessThan(0.5);
    riders.clear();
    expect(riders.group.children).toHaveLength(0);
  });
});

describe("the cell's machines, side by side", () => {
  const band = (y0: number, y1: number, x0 = -400, x1 = 400): [number, number][] => [[x0, y0], [x1, y0], [x1, y1], [x0, y1]];

  it("narrows two belts running the same way until each has its rails and a gap", () => {
    const parts = { job: "Parts", direction: [1, 0] as [number, number], speed: 30, band: band(-90, 90) };
    const cartons = { job: "Cartons", direction: [1, 0] as [number, number], speed: 40, band: band(-205, -95) };
    const [a, b] = fitBelts([parts, cartons]);
    const sa = stripOf(a.direction, a.band)!;
    const sb = stripOf(b.direction, b.band)!;
    expect(sa.low - sb.high).toBeCloseTo(2 * SIZES.railWidth + 12, 6);
    // Each gives up room in proportion to its width; nothing else moves.
    expect(sa.high).toBe(90);
    expect(sb.low).toBe(-205);
    expect(-90 - sa.low).toBeLessThan(sb.high - -95);
    expect([sa.from, sa.to, sb.from, sb.to]).toEqual([-400, 400, -400, 400]);
  });

  it("leaves belts alone that are apart, cross or do not share a stretch", () => {
    const one = { job: "A", direction: [1, 0] as [number, number], speed: 30, band: band(-50, 50) };
    const apart = { job: "B", direction: [1, 0] as [number, number], speed: 30, band: band(-200, -110) };
    const later = { job: "C", direction: [1, 0] as [number, number], speed: 30, band: band(-60, 40, 500, 900) };
    const across = { job: "D", direction: [0, 1] as [number, number], speed: 30, band: band(-60, 40) };
    const fitted = fitBelts([one, apart, later, across]);
    expect(fitted.map((b) => stripOf(b.direction, b.band))).toEqual([one, apart, later, across].map((b) => stripOf(b.direction, b.band)));
  });

  it("narrows a belt running the other way too", () => {
    const a = { job: "A", direction: [1, 0] as [number, number], speed: 30, band: band(-50, 50) };
    const b = { job: "B", direction: [-1, 0] as [number, number], speed: 30, band: band(-120, -40) };
    const [fa, fb] = fitBelts([a, b]);
    const ya = fa.band.map((p) => p[1]);
    const yb = fb.band.map((p) => p[1]);
    expect(Math.min(...ya) - Math.max(...yb)).toBeCloseTo(2 * SIZES.railWidth + 12, 6);
  });

  it("does not draw what has ridden past its belt's end", () => {
    const riders = new Riders(-780, () => "#c33");
    riders.setBelts([{ job: "Parts", direction: [1, 0], speed: 30, band: band(-60, 60, -400, 400) }]);
    const list = { job: "Parts", list: "Parts", camera: true, direction: [1, 0] as [number, number], velocity: [0, 0] as [number, number] };
    const row = (uid: number, x: number) => ({ uid, kind: 0, label: "", x, y: 0, z: -780, width: 20, length: 20, angle: 0, state: "CONFIRMED", owner: null });
    riders.feed([{ ...list, objects: [row(1, 100), row(2, 520)] }], 0);
    riders.tick(0, new Map());
    const shown = riders.group.children.filter((c) => c.userData.cell === "part").map((c) => [c.userData.key, c.visible]);
    expect(shown).toEqual([["Parts:1", true], ["Parts:2", false]]);
  });

  it("hangs a camera over a robot's arms when asked", () => {
    const camera: CellCamera = { camera: "sim:belt", jobs: ["Parts"], outline: [[-90, -60], [90, -60], [90, 60], [-90, 60]], regions: [] };
    const low = new THREE.Box3().setFromObject(buildCameraBody(camera, -780, new THREE.Color("#555")));
    const high = new THREE.Box3().setFromObject(buildCameraBody(camera, -780, new THREE.Color("#555"), 120));
    expect(low.max.z).toBeLessThan(-400);
    expect(high.max.z).toBeGreaterThan(120);
  });
});

describe("a robot's stand", () => {
  it("has two cross beams the robot hangs from, inside its ring", () => {
    const stand = buildStand(300, 100, -1500);
    const beams = stand.children.filter((c) => Math.abs(c.position.y) === SIZES.mount);
    expect(beams).toHaveLength(2);
    for (const beam of beams) expect(beam.position.z).toBeCloseTo(100 + SIZES.beam / 2, 6);
  });
});

describe("a robot's tool", () => {
  it("puts the point the robot reports at the tool's tip, under the wrist", () => {
    // A Delta X S reports its platform's joints (base 0): the tool hangs below them.
    expect(dropOf(0, 0, "vacuum")).toBe(EFFECTOR_LENGTH.vacuum);
    expect(dropOf(0, 128.5, "vacuum")).toBeCloseTo(128.5 + EFFECTOR_LENGTH.vacuum, 6);
    expect(dropOf(0, 128.5, "none")).toBeCloseTo(128.5, 6);
    expect(dropOf(0, 0, null)).toBe(0);
    // A model whose reported point lies lower already keeps it.
    expect(dropOf(160, 0, "vacuum")).toBe(160);
  });

  it("draws each tool from its tip up to its flange", () => {
    for (const kind of ["vacuum", "gripper", "pen", "laser", "custom"]) {
      const box = new THREE.Box3().setFromObject(buildEffector(kind));
      expect(box.min.z).toBeCloseTo(0, 3);
      expect(box.max.z).toBeCloseTo(EFFECTOR_LENGTH[kind], 3);
    }
    expect(buildEffector("none").children).toHaveLength(0);
    expect(effectorLength("something else")).toBe(0);
  });
});
