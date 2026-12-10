import { describe, expect, it } from "vitest";
import type { Calibration, CameraSetup, VarEntry, VarValue, VisionJob } from "../../api/types";
import {
  ageOf,
  beltBand,
  beltsWithoutCamera,
  camerasAndBelts,
  extentOf,
  partsOf,
  pickWindows,
  pixelToRobot,
  placed,
  placementsOf,
  takenBy,
  targetsOf,
  traysOf,
  uncalibrated,
  windowAreas,
} from "./model";

const num = (value: number): VarValue => ({ type: "number", value });
const text = (value: string): VarValue => ({ type: "text", value });
const map = (value: Record<string, VarValue>): VarValue => ({ type: "map", value });
const entry = (name: string, value: VarValue, updatedAt = 0): VarEntry => ({ name, value, persistent: false, updatedAt });

/** A camera looking down: 0.5 mm per pixel, the picture's corner at robot (−160, 120), v down. */
function calibration(over: Partial<Calibration> = {}): Calibration {
  return {
    points: [],
    mirrored: false,
    robot: null,
    imageSize: [640, 480],
    board: null,
    fit: {
      kind: "similarity",
      matrix: [
        [0.5, 0, -160],
        [0, -0.5, 120],
        [0, 0, 1],
      ],
      rmsMm: 0,
      maxMm: 0,
      residualsMm: [],
      checkMaxMm: null,
      mmPerPx: 0.5,
      lens: null,
      boardScale: null,
    },
    updatedMs: null,
    ...over,
  };
}

function job(over: Partial<VisionJob> = {}): VisionJob {
  return {
    id: "j1",
    name: "Practice",
    camera: "cam",
    imageSize: [640, 480],
    region: null,
    parts: [{ name: "Red disc", color: "#22c55e" } as VisionJob["parts"][number]],
    output: { list: "Parts", order: "nearestRobot", maxParts: null },
    belt: null,
    ...over,
  };
}

const setups = (c: Calibration = calibration()): CameraSetup[] => [{ camera: "cam", calibration: c }];

describe("pixels to robot millimetres", () => {
  it("applies the matrix, and scales a frame of another size to the calibration picture", () => {
    expect(pixelToRobot(calibration(), 640, [320, 240])).toEqual([0, 0]);
    expect(pixelToRobot(calibration(), 640, [0, 0])).toEqual([-160, 120]);
    // The same place on a picture twice as wide.
    expect(pixelToRobot(calibration(), 1280, [640, 480])).toEqual([0, 0]);
    expect(pixelToRobot(calibration({ fit: null }), 640, [0, 0])).toBeNull();
  });

  it("undoes the lens before the matrix: the centre stays, the corners move", () => {
    const c = calibration();
    c.fit = { ...c.fit!, lens: [0.1, 0] };
    const centre = pixelToRobot(c, 640, [319.5, 239.5])!;
    expect(centre[0]).toBeCloseTo(-0.25, 6);
    const corner = pixelToRobot(c, 640, [0, 0])!;
    // A barrel-free corner lies nearer the centre than the plain matrix says.
    expect(Math.abs(corner[0])).toBeLessThan(160);
    expect(Math.abs(corner[0])).toBeGreaterThan(140);
  });
});

describe("cameras and belts", () => {
  it("draws the picture of a calibrated camera once, with the jobs that use it", () => {
    const { cameras, belts } = camerasAndBelts([job(), job({ id: "j2", name: "Second" })], setups(), "robot0", 170, 510);
    expect(belts).toEqual([]);
    expect(cameras).toHaveLength(1);
    expect(cameras[0].jobs).toEqual(["Practice", "Second"]);
    const xs = cameras[0].outline.map((p) => p[0]);
    const ys = cameras[0].outline.map((p) => p[1]);
    expect([Math.min(...xs), Math.max(...xs), Math.min(...ys), Math.max(...ys)]).toEqual([-160, 160, -120, 120]);
  });

  it("leaves out a camera calibrated to another robot, and names the ones not calibrated", () => {
    const other = setups(calibration({ robot: "robot1" }));
    expect(camerasAndBelts([job()], other, "robot0", 170, 510).cameras).toEqual([]);
    expect(camerasAndBelts([job()], other, "robot1", 170, 510).cameras).toHaveLength(1);
    expect(uncalibrated([job()], setups(calibration({ fit: null })))).toEqual(["Practice"]);
    expect(uncalibrated([job()], setups())).toEqual([]);
  });

  it("adds the region a job looks in when it is smaller than the picture", () => {
    const { cameras } = camerasAndBelts([job({ region: { x: 100, y: 100, width: 200, height: 100 } })], setups(), "robot0", 170, 510);
    const xs = cameras[0].regions[0].map((p) => p[0]);
    expect([Math.min(...xs), Math.max(...xs)]).toEqual([-110, -10]);
  });

  it("lays the belt through the picture, as wide as the picture, past the reach", () => {
    const belt = { velocity: [40, 0] as [number, number], encoder: null, encoderScale: 1 };
    const { belts } = camerasAndBelts([job({ belt })], setups(), "robot0", 170, 510);
    expect(belts[0]).toMatchObject({ job: "Practice", direction: [1, 0], speed: 40 });
    expect(belts[0].band).toEqual([
      [-170, -120],
      [170, -120],
      [170, 120],
      [-170, 120],
    ]);
    // With an encoder only the direction counts.
    const encoder = { velocity: [0, -1] as [number, number], encoder: "enc0", encoderScale: 1 };
    expect(camerasAndBelts([job({ belt: encoder })], setups(), "robot0", 170, 510).belts[0].speed).toBeNull();
  });

  it("starts the belt at a camera that hangs upstream of the robot, within the limit", () => {
    const outline: [number, number][] = [
      [-400, -50],
      [-300, -50],
      [-300, 50],
      [-400, 50],
    ];
    expect(beltBand([1, 0], outline, 170, 510)[0]).toEqual([-400, -50]);
    expect(beltBand([1, 0], outline, 170, 350)[0]).toEqual([-350, -50]);
  });
});

/**
 * The calibration of the camera of `calibration()` made with a robot whose frame is turned
 * `turn` degrees and shifted by `shift` from robot0's.
 */
function calibrationFor(robot: string, turn: number, shift: [number, number]): Calibration {
  const a = (turn * Math.PI) / 180;
  const [c, s] = [Math.cos(a), Math.sin(a)];
  const m = [
    [0.5, 0, -160],
    [0, -0.5, 120],
  ];
  return calibration({
    robot,
    fit: {
      ...calibration().fit!,
      matrix: [
        [c * m[0][0] - s * m[1][0], c * m[0][1] - s * m[1][1], c * m[0][2] - s * m[1][2] + shift[0]],
        [s * m[0][0] + c * m[1][0], s * m[0][1] + c * m[1][1], s * m[0][2] + c * m[1][2] + shift[1]],
        [0, 0, 1],
      ],
    },
  });
}

describe("where the other robots stand", () => {
  const two: CameraSetup[] = [
    { camera: "cam", calibration: calibrationFor("robot0", 0, [0, 0]) },
    { camera: "cam", calibration: calibrationFor("robot1", 90, [-250, 30]) },
  ];

  it("is worked out from a camera both robots are calibrated with", () => {
    // robot1's coordinates are robot0's turned 90° and shifted by (−250, 30): its origin is
    // robot0's (−30, −250), and its X runs along robot0's −Y.
    const fromRobot0 = placementsOf(two, ["robot0", "robot1"], "robot0");
    expect(Object.keys(fromRobot0)).toEqual(["robot1"]);
    const place = fromRobot0.robot1;
    expect(place.turn).toBeCloseTo(-90, 6);
    const origin = placed(place, [0, 0]);
    expect(origin[0]).toBeCloseTo(-30, 6);
    expect(origin[1]).toBeCloseTo(-250, 6);
    // A point of robot1's is that point in robot0's coordinates.
    const back = placed(place, [-270, 40]);
    expect(back[0]).toBeCloseTo(10, 6);
    expect(back[1]).toBeCloseTo(20, 6);
    // Seen from robot1, robot0 stands the other way round.
    const fromRobot1 = placementsOf(two, ["robot0", "robot1"], "robot1").robot0;
    expect(fromRobot1.turn).toBeCloseTo(90, 6);
    expect(placed(fromRobot1, [10, 20])[0]).toBeCloseTo(-270, 6);
  });

  it("knows nothing of a robot with no camera in common, and counts an unnamed first calibration as the first robot's", () => {
    expect(placementsOf(two, ["robot0", "robot1", "robot2"], "robot0").robot2).toBeUndefined();
    const legacy: CameraSetup[] = [
      { camera: "cam", calibration: calibrationFor("robot0", 0, [0, 0]) },
      { camera: "cam", calibration: calibrationFor("robot1", 0, [-250, 0]) },
    ];
    legacy[0].calibration.robot = null;
    const place = placementsOf(legacy, ["robot0", "robot1"], "robot0").robot1;
    expect(place.x).toBeCloseTo(250, 6);
    expect(place.y).toBeCloseTo(0, 6);
  });

  it("runs a belt on past the reach of the other robots of the cell", () => {
    const band = beltBand([1, 0], [[-50, -40], [50, -40], [50, 40], [-50, 40]], 220, 660, [[250, 0]]);
    expect(Math.max(...band.map((p) => p[0]))).toBe(470);
    expect(Math.min(...band.map((p) => p[0]))).toBe(-220);
    // Not further than the drawing goes.
    expect(Math.max(...beltBand([1, 0], [[0, 0]], 220, 400, [[300, 0]]).map((p) => p[0]))).toBe(400);
  });

  it("turns a belt's way into a robot's own coordinates when it has its own calibration", () => {
    const belt = job({ belt: { velocity: [40, 0], encoder: null, encoderScale: 1, pictureDelayMs: 0 } as VisionJob["belt"] });
    const [here] = camerasAndBelts([belt], two, "robot1", 220, 660).belts;
    expect(here.direction[0]).toBeCloseTo(0, 6);
    expect(here.direction[1]).toBeCloseTo(1, 6);
  });
});

describe("a belt without a camera", () => {
  const cartons = job({
    name: "Cartons",
    camera: null,
    belt: { velocity: [40, 0], encoder: "conveyor1", encoderScale: 1, pictureDelayMs: 0 } as VisionJob["belt"],
    output: { list: "Cartons", order: "firstToLeave", maxParts: null },
  });
  const row = (x: number, y: number) => map({ X: num(x), Y: num(y), W: num(30), L: num(30) });
  const vars = { Cartons: entry("Cartons", map({ Count: num(2), 0: row(-420, -150), 1: row(-340, -150) })) };

  it("is drawn where its places lie across it, through the cell along it", () => {
    const [belt] = beltsWithoutCamera([cartons], vars, null, 220, 660);
    expect(belt.job).toBe("Cartons");
    expect(belt.speed).toBeNull();
    const ys = belt.band.map((p) => p[1]);
    expect(Math.min(...ys)).toBeCloseTo(-205, 6);
    expect(Math.max(...ys)).toBeCloseTo(-95, 6);
    const xs = belt.band.map((p) => p[0]);
    expect(Math.min(...xs)).toBe(-440);
    expect(Math.max(...xs)).toBe(440);
  });

  it("is moved into the coordinates of a robot other than the first", () => {
    // Robot0 (the first) stands 250 mm further along X than this robot.
    const [belt] = beltsWithoutCamera([cartons], vars, { x: 250, y: 0, turn: 0 }, 220, 660);
    const ys = belt.band.map((p) => p[1]);
    expect(Math.min(...ys)).toBeCloseTo(-205, 6);
    expect(belt.direction).toEqual([1, 0]);
  });

  it("is not drawn before a place is on its list, nor for a job with a camera", () => {
    expect(beltsWithoutCamera([cartons], {}, null, 220, 660)).toEqual([]);
    expect(beltsWithoutCamera([job()], vars, null, 220, 660)).toEqual([]);
  });
});

describe("the pick window", () => {
  it("is read from the waitForPart lines written with numbers", () => {
    const source = ['detect("Belt", "Parts")', 'waitForPart("P", "X", -60, 40) ; wait', '; waitForPart("P", "Y", 1, 2)', 'waitForPart("P", "x", -60, 40)', 'waitForPart("Q", "Y", #from, 40)'].join("\n");
    expect(pickWindows(source)).toEqual([{ axis: "X", from: -60, to: 40 }]);
  });

  it("knows the variables the program sets before, and the project's", () => {
    const source = ["#From = -60 ; a part is picked once it rides to here", "#To = #From + 100", '#Missed = waitForPart("P", "X", #From, #To)', 'waitForPart("P", "Y", #Edge, #Edge + 30)', 'waitForPart("P", "Y", #Seen.X, 0)'].join("\n");
    expect(pickWindows(source)).toEqual([{ axis: "X", from: -60, to: 40 }]);
    expect(pickWindows(source, new Map([["Edge", 10]]))).toEqual([
      { axis: "X", from: -60, to: 40 },
      { axis: "Y", from: 10, to: 40 },
    ]);
  });

  it("is the part of the belt between its two ends, or a strip across the reach", () => {
    const band: [number, number][] = [
      [-170, -50],
      [170, -50],
      [170, 50],
      [-170, 50],
    ];
    const [area] = windowAreas({ axis: "X", from: -60, to: 40 }, [{ job: "J", direction: [1, 0], speed: 40, band }], 170);
    const xs = area.map((p) => p[0]);
    const ys = area.map((p) => p[1]);
    expect([Math.min(...xs), Math.max(...xs), Math.min(...ys), Math.max(...ys)]).toEqual([-60, 40, -50, 50]);
    // A belt along −X: the window is written from +60 down to −40.
    expect(windowAreas({ axis: "X", from: 60, to: -40 }, [], 170)[0]).toEqual([
      [-40, -170],
      [60, -170],
      [60, 170],
      [-40, 170],
    ]);
  });
});

describe("the parts of the last picture", () => {
  const row = (x: number, y: number, more: Record<string, VarValue> = {}) =>
    map({ X: num(x), Y: num(y), A: num(30), AngleKnown: num(1), W: num(12), L: num(32), Label: text("Red disc"), ...more });
  const still = entry("VisionLists.Parts", map({ Status: text("OK"), Count: num(2), CaptureNs: num(1_000_000 * 1e6), "0": row(10, 20), "1": row(-30, 5, { AngleKnown: num(0) }) }));

  it("places every row, with the colour of its kind in the job", () => {
    const { parts, lists } = partsOf({ a: still }, [job()], { now: 1_005_000, encoders: {} }, 510);
    expect(parts).toEqual([
      { key: "Parts.0", label: "Red disc", x: 10, y: 20, angle: 30, width: 12, length: 32, color: "#22c55e", moving: false, old: false },
      { key: "Parts.1", label: "Red disc", x: -30, y: 5, angle: null, width: 12, length: 32, color: "#22c55e", moving: false, old: false },
    ]);
    expect(lists).toEqual([{ list: "Parts", shown: 2, count: 2, capturedMs: 1_000_000, moving: false }]);
    // Two minutes later nobody knows whether they still lie there.
    expect(partsOf({ a: still }, [job()], { now: 1_120_000, encoders: {} }, 510).parts.map((part) => part.old)).toEqual([true, true]);
  });

  it("skips a list whose picture failed and variables that are not lists", () => {
    const failed = entry("VisionLists.Parts", map({ Status: text("Error"), Count: num(0) }));
    expect(partsOf({ a: failed, b: entry("Count", num(3)) }, [job()], { now: 0, encoders: {} }, 510).parts).toEqual([]);
  });

  const belt = { type: "point3", value: { x: 40, y: 0, z: 0 } } as VarValue;
  const riding = (travel?: number) =>
    entry(
      "VisionLists.Parts",
      map({ Status: text("OK"), Count: num(1), CaptureNs: num(1_000_000 * 1e6), "0": row(-200, 10, { Belt: belt, ...(travel === undefined ? {} : { Travel: num(travel) }) }) }),
    );

  it("carries a part on a steady belt by the time since the picture", () => {
    const { parts, lists } = partsOf({ a: riding() }, [job({ belt: { velocity: [40, 0], encoder: null, encoderScale: 1 } })], { now: 1_002_500, encoders: {} }, 510);
    expect(parts[0]).toMatchObject({ x: -100, y: 10, moving: true });
    expect(lists[0].moving).toBe(true);
  });

  it("no longer draws a belt part the robot went for", () => {
    const fields = { X: num(-200), Y: num(10), W: num(12), L: num(32), Label: text("Red disc"), Belt: belt, Found: num(1), Index: num(0) };
    const vars = (more: Record<string, VarValue>) => ({ a: riding(), p: entry("VisionItems.P", map({ ...fields, ...more })) });
    // Read, not waited for yet; then missed: it still rides.
    expect(takenBy(vars({}))).toEqual([]);
    expect(takenBy(vars({ Missed: num(1) }))).toEqual([]);
    // In the window in time: the robot picks it.
    expect(takenBy(vars({ Missed: num(0) }))).toEqual(["Parts.0"]);
    // Another kind of part with the same number in another list is not it.
    expect(takenBy(vars({ Missed: num(0), Label: text("Blue bar") }))).toEqual([]);
    const { parts, lists } = partsOf(vars({ Missed: num(0) }), [job()], { now: 1_001_000, encoders: {} }, 510, new Set(["Parts.0"]));
    expect(parts).toEqual([]);
    expect(lists[0]).toMatchObject({ shown: 0, count: 1, moving: true });
  });

  it("carries a part by the encoder when the belt has one that reports", () => {
    const withEncoder = job({ belt: { velocity: [1, 0], encoder: "enc0", encoderScale: -1 } });
    // The encoder counts down: −1250 units are 1250 mm of belt; the picture was at 1200 mm.
    const { parts } = partsOf({ a: riding(1200) }, [withEncoder], { now: 9_999_999, encoders: { enc0: -1250 } }, 510);
    expect(parts[0]).toMatchObject({ x: -150, y: 10 });
    // No report: the time since the picture stands in.
    expect(partsOf({ a: riding(1200) }, [withEncoder], { now: 1_001_000, encoders: {} }, 510).parts[0].x).toBe(-160);
  });

  it("drops a part the belt carried out of the drawing, and says how many are shown", () => {
    const { parts, lists } = partsOf({ a: riding() }, [job()], { now: 1_060_000, encoders: {} }, 510);
    expect(parts).toEqual([]);
    expect(lists[0]).toMatchObject({ shown: 0, count: 1 });
  });
});

describe("the part a program is going for", () => {
  const belt = { type: "point3", value: { x: 0, y: -50, z: 0 } } as VarValue;
  it("is a part read from a list, and on a belt only once it was waited for", () => {
    const vars = {
      a: entry("VisionItems.P", map({ Found: num(1), X: num(5), Y: num(6) })),
      b: entry("VisionItems.Q", map({ Found: num(0) })),
      c: entry("VisionItems.R", map({ Found: num(1), X: num(0), Y: num(100), Belt: belt })),
      d: entry("VisionItems.S", map({ Found: num(1), X: num(0), Y: num(40), Belt: belt, Missed: num(0) }), 2_000),
      e: entry("VisionItems.T", map({ Found: num(1), X: num(0), Y: num(-90), Belt: belt, Missed: num(1) }), 3_000),
    };
    expect(targetsOf(vars, { now: 3_000, encoders: {} }, 510)).toEqual([
      { item: "P", x: 5, y: 6, missed: false, moving: false },
      { item: "S", x: 0, y: -10, missed: false, moving: true },
      { item: "T", x: 0, y: -90, missed: true, moving: true },
    ]);
    // What an earlier run left behind is not a part this run is going for.
    expect(targetsOf(vars, { now: 3_000, encoders: {} }, 510, 2_500).map((target) => target.item)).toEqual(["T"]);
  });
});

describe("what the drawing shows", () => {
  it("is the reach, widened to the cell around it but not past the limit", () => {
    expect(extentOf(170, [], 510)).toEqual({ extent: { minX: -170, maxX: 170, minY: -170, maxY: 170 }, cut: false });
    const camera: [number, number][] = [
      [-400, -60],
      [-300, 60],
    ];
    expect(extentOf(170, [camera], 510).extent).toEqual({ minX: -412, maxX: 170, minY: -170, maxY: 170 });
    expect(extentOf(170, [[[-900, 0]]], 510)).toEqual({ extent: { minX: -510, maxX: 170, minY: -170, maxY: 170 }, cut: true });
  });

  it("says how long ago in seconds, then minutes", () => {
    expect(ageOf(4_400)).toEqual({ unit: "s", n: 4 });
    expect(ageOf(89_000)).toEqual({ unit: "s", n: 89 });
    expect(ageOf(150_000)).toEqual({ unit: "min", n: 3 });
    expect(ageOf(-5)).toEqual({ unit: "s", n: 0 });
  });
});

describe("trays", () => {
  it("draws a tray as the outline around its places", () => {
    const places = [];
    for (let row = 0; row < 3; row++) for (let column = 0; column < 4; column++) places.push({ x: 20 + column * 10, y: -40 + row * 15, z: -300 });
    expect(traysOf([["Tray", places]], 500)).toEqual([
      {
        name: "Tray",
        outline: [
          [20, -40],
          [50, -40],
          [50, -10],
          [20, -10],
        ],
      },
    ]);
  });

  it("keeps a short list, leaves out places too far away, and sorts by name", () => {
    const trays = traysOf(
      [
        ["Out", [{ x: 0, y: 0 }, { x: 60, y: 0 }]],
        ["Far", [{ x: 9000, y: 0 }]],
        ["Bin", [{ x: 5, y: 5 }, { x: 5, y: 5 }]],
      ],
      500,
    );
    expect(trays).toEqual([
      { name: "Bin", outline: [[5, 5]] },
      { name: "Out", outline: [[0, 0], [60, 0]] },
    ]);
  });
});
