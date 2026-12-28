// The mock's cell layout plays the core's rules: the cases and numbers of the core's own
// `cell_layout` tests give the same answers here.
import { describe, expect, it } from "vitest";
import type { Calibration, CameraSetup, LayoutBelt, VarValue, VisionJob } from "../../types";
import { BELT_GAP, cellLayoutOf, pixelToRobot } from "./cellLayout";

const num = (value: number): VarValue => ({ type: "number", value });
const map = (value: Record<string, VarValue>): VarValue => ({ type: "map", value });

/** A camera 800 × 600 px seen by a robot standing `dx` mm further down X (0.3 mm/px). */
function calibration(robot: string | null, dx: number, over: Partial<Calibration> = {}): Calibration {
  return {
    points: [],
    mirrored: false,
    robot,
    imageSize: [800, 600],
    board: null,
    fit: {
      kind: "affine",
      matrix: [
        [0.3, 0, -125 + dx],
        [0, -0.3, 90],
        [0, 0, 1],
      ],
      rmsMm: 0,
      maxMm: 0,
      residualsMm: [],
      checkMaxMm: null,
      mmPerPx: 0.3,
      lens: null,
      boardScale: null,
    },
    updatedMs: null,
    ...over,
  } as Calibration;
}

const robots = [
  { id: "robot0", reach: 220 },
  { id: "robot1", reach: 220 },
];
const setups: CameraSetup[] = [
  { camera: "cam", calibration: calibration(null, 0) },
  { camera: "cam", calibration: calibration("robot1", -1000) },
];
const job = (over: Partial<VisionJob>): VisionJob =>
  ({ id: over.name, camera: null, imageSize: null, region: null, parts: [], output: { list: over.name, order: "firstToLeave", maxParts: null }, belt: null, ...over }) as VisionJob;
const jobs = (cartonsWidth: number | null = null): VisionJob[] => [
  job({ name: "Parts", camera: "cam", belt: { velocity: [30, 0], encoder: null, encoderScale: 1 } as VisionJob["belt"] }),
  job({ name: "Cartons", belt: { velocity: [40, 0], encoder: null, encoderScale: 1, width: cartonsWidth } as VisionJob["belt"] }),
];
const row = (x: number) => map({ X: num(x), Y: num(-150), W: num(30), L: num(30) });
const lists = (name: string) => (name === "Cartons" ? map({ "0": row(-300), "1": row(-220), Count: num(2) }) : undefined);

const xs = (b: LayoutBelt) => [Math.min(...b.band.map((p) => p[0])), Math.max(...b.band.map((p) => p[0]))];
const ys = (b: LayoutBelt) => [Math.min(...b.band.map((p) => p[1])), Math.max(...b.band.map((p) => p[1]))];

describe("pixels to robot millimetres", () => {
  it("applies the matrix, scales another frame size and undoes the lens", () => {
    expect(pixelToRobot(calibration(null, 0), 800, [400, 300])).toEqual([-5, 0]);
    expect(pixelToRobot(calibration(null, 0), 1600, [800, 600])).toEqual([-5, 0]);
    expect(pixelToRobot(calibration(null, 0, { fit: null }), 800, [0, 0])).toBeNull();
    const c = calibration(null, 0);
    c.fit = { ...c.fit!, lens: [0.1, 0] };
    const corner = pixelToRobot(c, 800, [0, 0])!;
    expect(corner[0]).toBeGreaterThan(-125);
  });
});

describe("the mock's cell layout", () => {
  it("places each robot through the camera they share, both ways", () => {
    const a = cellLayoutOf(robots, "robot0", setups, jobs(), lists);
    expect(a.robots).toHaveLength(1);
    expect(a.robots[0].x).toBeCloseTo(1000, 2);
    expect(a.robots[0].turn).toBeCloseTo(0, 2);
    const b = cellLayoutOf(robots, "robot1", setups, jobs(), lists);
    expect(b.robots[0].x).toBeCloseTo(-1000, 2);
  });

  it("draws the belts through both robots, the same whichever robot looks, and keeps them apart", () => {
    const a = cellLayoutOf(robots, "robot0", setups, jobs(), lists);
    expect(a.cameras.map((c) => c.jobs)).toEqual([["Parts"]]);
    const [parts, boxes] = a.belts;
    expect([parts.camera, boxes.camera]).toEqual([true, false]);
    expect(xs(parts)[1]).toBeGreaterThanOrEqual(1220 - 1e-6);
    expect(xs(boxes)[1]).toBeGreaterThanOrEqual(1220 - 1e-6);
    expect(ys(parts)[0] - ys(boxes)[1]).toBeGreaterThanOrEqual(BELT_GAP - 1e-6);
    expect(ys(boxes)[0]).toBeLessThanOrEqual(-165);
    const b = cellLayoutOf(robots, "robot1", setups, jobs(), lists);
    a.belts.forEach((mine, i) => {
      expect(xs(b.belts[i])[0]).toBeCloseTo(xs(mine)[0] - 1000, 2);
      expect(xs(b.belts[i])[1]).toBeCloseTo(xs(mine)[1] - 1000, 2);
      expect(ys(b.belts[i])[0]).toBeCloseTo(ys(mine)[0], 2);
    });
  });

  it("keeps a set width, and the other belt gives way", () => {
    const a = cellLayoutOf(robots, "robot0", setups, jobs(120), lists);
    const [parts, boxes] = a.belts;
    expect(boxes.widthSet).toBe(true);
    expect(ys(boxes)[1] - ys(boxes)[0]).toBeCloseTo(120, 6);
    expect(ys(parts)[0] - ys(boxes)[1]).toBeGreaterThanOrEqual(BELT_GAP - 1e-6);
  });

  it("draws a belt as wide as the area its job looks in, as long as the picture", () => {
    const [cam] = jobs();
    const narrow = { ...cam, region: { x: 100, y: 200, width: 300, height: 200 } } as VisionJob;
    const [whole] = cellLayoutOf(robots, "robot0", [setups[0]], [cam], lists).belts;
    const [belt] = cellLayoutOf(robots, "robot0", [setups[0]], [narrow], lists).belts;
    expect(ys(belt)[0]).toBeCloseTo(-30, 6);
    expect(ys(belt)[1]).toBeCloseTo(30, 6);
    expect(xs(belt)).toEqual(xs(whole));
  });

  it("draws a belt where it was put", () => {
    const [cam] = jobs();
    const put = (drawn: NonNullable<VisionJob["belt"]>["drawn"], robot = "robot0") =>
      cellLayoutOf(robots, robot, setups, [{ ...cam, belt: { ...cam.belt!, drawn } }], lists).belts[0];
    const auto = put(null);
    // To the left of a belt that runs along +X is +Y; its length stays.
    const moved = put({ shift: 25 });
    expect(ys(moved)).toEqual(ys(auto).map((y) => y + 25));
    expect(xs(moved)).toEqual(xs(auto));
    expect(xs(put({ shift: 0, from: -500 }))).toEqual([-500, xs(auto)[1]]);
    const both = { shift: -10, from: -300, to: 400 };
    expect(xs(put(both))).toEqual([-300, 400]);
    // The same strip seen by the robot 1000 mm down the belt.
    const theirs = put(both, "robot1");
    expect(xs(theirs)[0]).toBeCloseTo(-1300, 2);
    expect(xs(theirs)[1]).toBeCloseTo(-600, 2);
    expect(theirs.origin[0]).toBeCloseTo(-1000, 2);
    expect(xs(put({ shift: 0, from: 400, to: -300 }))).toEqual([400, 500]);
  });

  it("places no robot without a camera in common, and draws no camera a robot is not calibrated with", () => {
    const one: CameraSetup[] = [setups[0]];
    expect(cellLayoutOf(robots, "robot0", one, jobs(), lists).robots).toEqual([]);
    expect(cellLayoutOf(robots, "robot1", one, jobs(), lists).cameras).toEqual([]);
  });

  it("draws a camera-less belt only once a place is on its list", () => {
    expect(cellLayoutOf(robots, "robot0", setups, jobs(), () => undefined).belts.map((b) => b.job)).toEqual(["Parts"]);
  });
});
