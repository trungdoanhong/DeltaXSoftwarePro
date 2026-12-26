import { describe, expect, it } from "vitest";
import type {
  Calibration,
  CalibrationFit,
  CameraInfo,
  CameraSetup,
  ExternalDetectorInfo,
  FoundPart,
  VisionJob,
  VisionPart,
} from "../../api/types";
import {
  anyPartAt,
  halfHeight,
  listNumbers,
  uncalibrated,
  toolPointsDown,
  beltMoves,
  CODE_KINDS,
  codeReader,
  readsCodes,
  hasTriggerLine,
  beltWindow,
  boxOf,
  countFound,
  detectLine,
  detectorFor,
  detectorTypes,
  emptyCalibration,
  emptyJob,
  firstOpenStep,
  fitQuality,
  freeJobName,
  isBox,
  isRound,
  jobScale,
  needsTeachingAgain,
  outline,
  partAt,
  partForType,
  pickOnFrame,
  pickOnSample,
  partSize,
  pointsNeeded,
  reteach,
  middleOf,
  standIns,
  STEPS,
  stepStates,
  toFramePoint,
  turnOf,
  otherBelt,
  usageLines,
  withDetector,
  NEW_DETECTOR,
  envText,
  folderInProject,
  joinArgs,
  NEW_START,
  parseEnv,
  splitArgs,
  withStart,
} from "./model";

const fit = (maxMm: number, checkMaxMm: number | null = null): CalibrationFit => ({
  kind: "homography",
  matrix: [
    [0.25, 0, 0],
    [0, -0.25, 0],
    [0, 0, 1],
  ],
  rmsMm: maxMm / 2,
  maxMm,
  residualsMm: [],
  checkMaxMm,
  mmPerPx: 0.25,
  lens: null,
  boardScale: null,
});

const part = (patch: Partial<VisionPart> = {}): VisionPart => ({
  id: 1,
  name: "Disc",
  color: "#22c55e",
  finder: { kind: "brightness", brighter: true, threshold: 0.5 },
  shape: "any",
  width: 40,
  length: 80,
  tolerance: 0.25,
  sizeMm: null,
  enabled: true,
  ...patch,
});

const calibrated = (f: CalibrationFit | null, imageSize: [number, number] | null = [800, 600]): Calibration => ({
  ...emptyCalibration(),
  points: [
    { image: [0, 0], robot: [0, 0], check: false },
    { image: [100, 0], robot: [25, 0], check: false },
  ],
  imageSize,
  fit: f,
});

const found = (patch: Partial<FoundPart> = {}): FoundPart => ({
  part: 1,
  name: "Disc",
  u: 100,
  v: 50,
  width: 20,
  length: 40,
  angle: 0,
  score: 1,
  unclear: null,
  x: null,
  y: null,
  widthMm: null,
  lengthMm: null,
  angleRobot: null,
  ...patch,
});

describe("vision steps", () => {
  const job: VisionJob = { ...emptyJob("Job 1"), camera: "sim", parts: [part()] };
  const setup = (f: CalibrationFit | null): CameraSetup => ({ camera: "sim", calibration: calibrated(f) });

  it("calibrates before teaching parts", () => {
    expect(STEPS).toEqual(["image", "calibration", "parts", "output", "run"]);
    // A job on a camera that is not calibrated yet opens at calibration, before parts.
    const states = stepStates({ ...job, parts: [] }, [], false);
    expect(firstOpenStep(states)).toBe("calibration");
  });

  it("a new job has everything to do, its output too until it has parts", () => {
    const states = stepStates(emptyJob("Job 1"), [], false);
    expect(states).toEqual({ image: "todo", parts: "todo", calibration: "todo", output: "todo", run: "todo" });
    expect(firstOpenStep(states)).toBe("image");
  });

  it("is ready once it has a camera, a part and a calibration", () => {
    const states = stepStates(job, [setup(fit(0.4))], false);
    expect(states.run).toBe("done");
    expect(firstOpenStep(states)).toBe("run");
  });

  it("opens at calibration while the camera has none", () => {
    const states = stepStates(job, [], false);
    expect(states.calibration).toBe("todo");
    expect(states.run).toBe("todo");
    expect(firstOpenStep(states)).toBe("calibration");
  });

  it("calibrates every camera of the job", () => {
    const two = { ...job, moreCameras: ["second"] };
    expect(stepStates(two, [setup(fit(0.4))], false)).toMatchObject({ calibration: "todo", run: "todo" });
    const second: CameraSetup = { ...setup(fit(0.4)), camera: "second" };
    expect(stepStates(two, [setup(fit(0.4)), second], false)).toMatchObject({ calibration: "done", run: "done" });
  });

  it("warns, but still runs, with a doubtful calibration", () => {
    const states = stepStates(job, [setup(fit(0.4, 6))], false);
    expect(states.calibration).toBe("warn");
    expect(states.run).toBe("warn");
  });

  it("is not ready without a picture, a part switched on or a usable list name", () => {
    expect(stepStates(job, [setup(fit(0.4))], true)).toMatchObject({ image: "warn", run: "todo" });
    const off = { ...job, parts: [part({ enabled: false })] };
    expect(stepStates(off, [setup(fit(0.4))], false)).toMatchObject({ parts: "todo", run: "todo" });
    const named = { ...job, output: { ...job.output, list: "my list" } };
    expect(stepStates(named, [setup(fit(0.4))], false)).toMatchObject({ output: "warn", run: "todo" });
  });

  it("judges a calibration by its worst error, check points included", () => {
    expect(fitQuality(fit(0.8))).toBe("good");
    expect(fitQuality(fit(0.8, 2))).toBe("fair");
    expect(fitQuality(fit(3))).toBe("poor");
  });

  it("asks for two fit points; check points do not count", () => {
    expect(pointsNeeded(undefined)).toBe(2);
    const one = { ...emptyCalibration(), points: [{ image: [1, 1] as [number, number], robot: [0, 0] as [number, number], check: false }] };
    expect(pointsNeeded(one)).toBe(1);
    const checked = { ...one, points: [...one.points, { ...one.points[0], check: true }] };
    expect(pointsNeeded(checked)).toBe(1);
  });
});

describe("vision picture geometry", () => {
  const rect = { left: 10, top: 20, width: 400, height: 300 };
  const frame = { width: 800, height: 600 };

  it("turns a screen position into frame pixels, kept inside the frame", () => {
    expect(toFramePoint(210, 170, rect, frame)).toEqual([400, 300]);
    expect(toFramePoint(0, 0, rect, frame)).toEqual([0, 0]);
    expect(toFramePoint(999, 999, rect, frame)).toEqual([800, 600]);
    expect(toFramePoint(5, 5, { ...rect, width: 0 }, frame)).toEqual([0, 0]);
  });

  it("makes the same box whichever way it is dragged", () => {
    const box = { x: 10, y: 20, width: 30, height: 40 };
    expect(boxOf([10, 20], [40, 60])).toEqual(box);
    expect(boxOf([40, 60], [10, 20])).toEqual(box);
    expect(isBox(box)).toBe(true);
    expect(isBox(boxOf([10, 20], [12, 21]))).toBe(false);
  });

  it("outlines a part along its direction on screen", () => {
    // Flat: 40 long, 20 wide around (100, 50).
    expect(outline(found())).toBe("120.0,60.0 80.0,60.0 80.0,40.0 120.0,40.0");
    // Turned a quarter counter-clockwise the long side stands up.
    const xs = outline(found({ angle: 90 }))
      .split(" ")
      .map((p) => Number(p.split(",")[0]));
    expect(Math.max(...xs) - Math.min(...xs)).toBeCloseTo(20, 5);
    expect(isRound(found({ angle: null }))).toBe(true);
    expect(isRound(found())).toBe(false);
  });

  it("counts clear parts by kind and unclear blobs apart", () => {
    const counts = countFound([found(), found(), found({ part: 2 }), found({ unclear: "tooBig" })]);
    expect(counts.clear).toBe(3);
    expect(counts.unclear).toBe(1);
    expect([...counts.why]).toEqual([["tooBig", 1]]);
    expect([counts.passed, counts.failed]).toEqual([0, 0]);
    const checked = countFound([found({ pass: true }), found({ pass: false }), found({ pass: false }), found({ pass: false, unclear: "atEdge" })]);
    expect([checked.passed, checked.failed, checked.unclear]).toEqual([1, 2, 1]);
    expect(counts.byPart.get(1)).toBe(2);
    expect(counts.byPart.get(2)).toBe(1);
  });
});

describe("vision job helpers", () => {
  it("names a new job with the first free number", () => {
    const jobs = [emptyJob("Job 1"), emptyJob("job 2")];
    expect(freeJobName("Job", jobs)).toBe("Job 3");
    expect(freeJobName("Job", [])).toBe("Job 1");
  });

  it("gives sizes in mm once the camera is calibrated", () => {
    const job = { ...emptyJob("J"), imageSize: [800, 600] as [number, number] };
    expect(jobScale(job, undefined)).toBeNull();
    expect(partSize(part(), null)).toEqual({ width: 40, length: 80, unit: "px" });
    const scale = jobScale(job, calibrated(fit(0.2)));
    expect(scale).toBeCloseTo(0.25, 9);
    // Taught before calibration, where it was taught is known: the core measures it in mm.
    const taughtAt = { u: 400, v: 300, angle: 0 };
    expect(partSize(part({ taughtAt }), scale)).toEqual({ width: 10, length: 20, unit: "mm" });
    // Taught before that was kept: still compared in pixels, so shown in pixels.
    expect(partSize(part(), scale)).toEqual({ width: 40, length: 80, unit: "px" });
    // Measured on the table when taught: a tilted camera has no single scale.
    expect(partSize(part({ sizeMm: [19.96, 20.04] }), scale)).toEqual({ width: 20, length: 20, unit: "mm" });
    // The calibration was made on a picture twice as wide: one job pixel is two of its.
    expect(jobScale(job, calibrated(fit(0.2), [1600, 1200]))).toBeCloseTo(0.5, 9);
  });

  it("asks to teach again only a part a calibrated camera cannot measure in mm", () => {
    expect(needsTeachingAgain(part(), 0.25)).toBe(true);
    expect(needsTeachingAgain(part(), null)).toBe(false);
    expect(needsTeachingAgain(part({ taughtAt: { u: 1, v: 2, angle: 0 } }), 0.25)).toBe(false);
    expect(needsTeachingAgain(part({ sizeMm: [20, 20] }), 0.25)).toBe(false);
  });

  it("teaching again keeps what programs and the user set, and takes the new size", () => {
    const old = part({ id: 3, name: "Pink", color: "#ec4899", shape: "circle", tolerance: 0.9, enabled: false });
    const proposal = part({
      id: 7,
      name: "Part 7",
      color: "#22c55e",
      shape: "any",
      finder: { kind: "color", hue: 300, hueTolerance: 15, saturationMin: 0.3, valueMin: 0.2 },
      width: 50,
      length: 52,
      tolerance: 0.25,
      sizeMm: [20, 21],
      taughtAt: { u: 10, v: 20, angle: 5 },
    });
    expect(reteach(old, proposal)).toEqual({
      ...old,
      width: 50,
      length: 52,
      tolerance: 0.25,
      sizeMm: [20, 21],
      taughtAt: { u: 10, v: 20, angle: 5 },
    });
  });

  it("teaching again by shape takes the new outline and keeps how closely it must match", () => {
    const model = { sample: "", pixel: 1, area: { x: 0, y: 0, width: 80, height: 80 }, contrast: 20, centre: [40, 40] as [number, number], angle: 10, turns: 1 };
    const old = part({ id: 2, name: "Bracket", finder: { kind: "shape", minScore: 0.8 }, model: { ...model, turns: 2 } });
    const proposal = part({ id: 5, finder: { kind: "shape", minScore: 0.7 }, model, width: 30, length: 60, taughtAt: { u: 1, v: 2, angle: 10 } });
    const again = reteach(old, proposal);
    expect(again.finder).toEqual({ kind: "shape", minScore: 0.8 });
    expect(again.model).toEqual(model);
    expect([again.id, again.name, again.width]).toEqual([2, "Bracket", 30]);
    // Taught again by its look: the look measured, no outline.
    const look = part({ finder: { kind: "brightness", brighter: true, threshold: 0.6 } });
    expect(reteach(old, look)).toMatchObject({ finder: look.finder, model: null });
    // Checks drawn on the old sample go with it; a width stays on a part found by its look.
    const line = { type: "distance" as const, from: [1, 1] as [number, number], to: [40, 1] as [number, number] };
    const checked = { ...old, checks: [{ id: 1, name: "Gap", kind: line, min: null, max: null, enabled: true }] };
    expect(reteach(checked, proposal).checks).toEqual([]);
    const width = { id: 2, name: "Width", kind: { type: "width" as const }, min: 9, max: 11, enabled: true };
    expect(reteach({ ...part(), checks: [width] }, look).checks).toEqual([width]);
  });

  it("puts the pick point where a part is clicked, and turns it with every part found", () => {
    // Sample pixels are half the job's pixels, the frame twice the job's image: k = 1.
    const model = { sample: "", pixel: 0.5, area: { x: 10, y: 10, width: 80, height: 60 }, contrast: 20, centre: [50, 40] as [number, number], angle: 20, turns: 1 };
    const zoom = 2;
    // On the sample as taught (no turn): 15 px right of its middle.
    expect(pickOnSample(model, [315, 200], [300, 200], 0, zoom)).toEqual([65, 40]);
    // On a part found turned 90° counter-clockwise: a point above its middle is that same point.
    const found: FoundPart = {
      part: 3, name: "Bracket", u: 400, v: 300, width: 30, length: 60, angle: 110, anglePeriod: 360,
      score: 0.95, unclear: null, x: null, y: null, widthMm: null, lengthMm: null, angleRobot: null,
    };
    const turn = turnOf(model, found);
    expect(turn).toBe(90);
    const pick = pickOnSample(model, [400, 285], middleOf(found), turn, zoom)!;
    expect(pick[0]).toBeCloseTo(65);
    expect(pick[1]).toBeCloseTo(40);
    // And back: the core's way of laying it on a part turned 90°.
    const back = pickOnFrame({ ...model, pick }, [400, 300], 90, zoom)!;
    expect(back[0]).toBeCloseTo(400);
    expect(back[1]).toBeCloseTo(285);
    // Outside the box the sample was taught in; a round part is always picked at its middle.
    expect(pickOnSample(model, [300, 260], [300, 200], 0, zoom)).toBeNull();
    expect(pickOnFrame({ ...model, pick, turns: 0 }, [400, 300], 0, zoom)).toBeNull();
    expect(pickOnFrame(model, [400, 300], 0, zoom)).toBeNull();
    // The part clicked: its box's middle, not its pick point, decides.
    const moved = { ...found, u: 400, v: 285, boxCentre: [400, 300] as [number, number] };
    expect(middleOf(moved)).toEqual([400, 300]);
    expect(partAt([moved, { ...found, part: 4 }], 3, [405, 310])).toBe(moved);
    expect(partAt([moved], 3, [460, 300])).toBeNull();
    expect(partAt([{ ...moved, unclear: "atEdge" }], 3, [400, 300])).toBeNull();
  });

  it("writes the lines a program uses", () => {
    const job = { ...emptyJob("Bolts"), output: { list: "Found", order: "byX" as const, maxParts: null } };
    expect(detectLine(job)).toBe('detect("Bolts", "Found")');
    expect(usageLines(job)).toEqual([
      'detect("Bolts", "Found")',
      "#Count = #VisionLists.Found.Count",
      'readDetection("Found", 0, "P")',
      "IF #VisionItems.P.Found == 1",
      "    G01 X[#VisionItems.P.X] Y[#VisionItems.P.Y]",
      "ENDIF",
    ]);
    // Parts that are checked: only a good one is picked.
    const part = { ...partForType(job, 0, "bolt"), checks: [{ id: 1, name: "Length", kind: { type: "length" as const }, min: 10, max: 12, enabled: true }] };
    expect(usageLines({ ...job, parts: [part] }).slice(3)).toEqual([
      "IF #VisionItems.P.Found == 1",
      '    logPart("P")',
      "    IF #VisionItems.P.Pass == 1",
      "        G01 X[#VisionItems.P.X] Y[#VisionItems.P.Y]",
      "    ELSE",
      "        #Why = #VisionItems.P.Failed",
      "    ENDIF",
      "ENDIF",
    ]);
    expect(usageLines({ ...job, parts: [{ ...part, checks: [{ ...part.checks[0], enabled: false }] }] })[4]).toBe("    G01 X[#VisionItems.P.X] Y[#VisionItems.P.Y]");
  });
});

describe("what the picture tells", () => {
  it("a click finds the part under it, an unclear one too", () => {
    const [a, b] = [found({ u: 100, v: 100 }), found({ u: 200, v: 100, unclear: "covered" })];
    expect(anyPartAt([a, b], [196, 102])).toBe(b);
    expect(anyPartAt([a, b], [104, 100])).toBe(a);
    expect(anyPartAt([a, b], [400, 400])).toBeNull();
  });

  it("numbers the parts as the list made just before has them, each once", () => {
    const at = (x: number, y: number, more: Partial<FoundPart> = {}) => found({ x, y, widthMm: 20, lengthMm: 20, ...more });
    const listed = [at(50, 0), at(0, 0), at(0, 0, { part: 2 })];
    expect([...listNumbers([at(0.4, 0), at(50, 0.2), at(90, 0), at(0, 0, { unclear: "tooBig" })], listed)]).toEqual([[0, 1], [1, 0]]);
    // A part that moved on since is not given another one's number.
    expect(listNumbers([at(20, 0)], listed).size).toBe(0);
  });

  it("the top of a part is that of its box as it lies", () => {
    const box = { u: 0, v: 0, width: 20, length: 60 };
    expect(halfHeight({ ...box, angle: 0 })).toBeCloseTo(10);
    expect(halfHeight({ ...box, angle: 90 })).toBeCloseTo(30);
    expect(halfHeight({ ...box, width: 60, angle: null })).toBe(30);
  });

  it("names the cameras of a job that still need calibrating", () => {
    const job = { ...emptyJob("Wide"), camera: "usb:a", moreCameras: ["usb:b"] };
    const fit = { kind: "homography" } as unknown as CalibrationFit;
    const done = { camera: "usb:a", calibration: { ...emptyCalibration(), fit } };
    expect(uncalibrated(job, [])).toEqual(["usb:a", "usb:b"]);
    expect(uncalibrated(job, [done])).toEqual(["usb:b"]);
    expect(stepStates(job, [done], false).calibration).toBe("todo");
  });
});

describe("reading codes", () => {
  it("a new code part reads every kind, is named apart and is never taught again", () => {
    const job = emptyJob("Labels");
    const first = codeReader(job);
    expect(first).toMatchObject({ id: 1, name: "Codes", finder: { kind: "code", kinds: CODE_KINDS }, width: 0, length: 0 });
    const second = codeReader({ ...job, parts: [first] });
    expect(second).toMatchObject({ id: 2, name: "Codes 2" });
    expect(needsTeachingAgain(first, 0.5)).toBe(false);
    // The program it suggests keeps each code's text.
    expect(readsCodes([first])).toBe(true);
    expect(readsCodes([{ ...first, enabled: false }])).toBe(false);
    expect(usageLines({ ...job, parts: [first] })).toContain("    #Label = #VisionItems.P.Text");
  });
});

describe("vision on a belt", () => {
  it("only an industrial camera or the practice belt takes pictures on a trigger", () => {
    expect(["gige:A1", "u3v:B2", "sim:belt"].map(hasTriggerLine)).toEqual([true, true, true]);
    expect(["sim", "cam:0", "file:/a.png", null].map(hasTriggerLine)).toEqual([false, false, false, false]);
  });

  it("waits along the axis the belt runs, the way it runs", () => {
    expect(beltMoves(null)).toBe(false);
    expect(beltMoves({ velocity: [0, 0] as [number, number], encoder: null, encoderScale: 1 })).toBe(false);
    expect(beltWindow({ velocity: [30, 2] as [number, number], encoder: null, encoderScale: 1 })).toEqual({ axis: "X", from: -60, to: 40 });
    expect(beltWindow({ velocity: [0, -50] as [number, number], encoder: null, encoderScale: 1 })).toEqual({ axis: "Y", from: 60, to: -40 });
  });

  it("follows the part from the moment of its picture", () => {
    const job = { ...emptyJob("Belt"), belt: { velocity: [30, 0] as [number, number], encoder: null, encoderScale: 1 } };
    expect(usageLines(job)).toEqual([
      'detect("Belt", "Parts")',
      'readDetection("Parts", 0, "P")',
      "IF #VisionItems.P.Found == 1",
      '    waitForPart("P", "X", -60, 40)',
      "    SYNC #VisionItems.P.Belt AT #VisionItems.P.Time",
      "    G01 X[#VisionItems.P.X] Y[#VisionItems.P.Y]",
      "    SYNC OFF",
      "ENDIF",
    ]);
    // Parts that are checked: a failed one is not followed.
    const checks = [{ id: 1, name: "Length", kind: { type: "length" as const }, min: 10, max: null, enabled: true }];
    const checked = usageLines({ ...job, parts: [{ ...part(), checks }] });
    expect(checked[4]).toBe("    IF #VisionItems.P.Pass == 1");
    expect(checked[checked.length - 1]).toBe("ENDIF");
    // A belt that does not move yet reads like a table.
    expect(usageLines({ ...job, belt: { velocity: [0, 0] as [number, number], encoder: null, encoderScale: 1 } })[1]).toBe("#Count = #VisionLists.Parts.Count");
  });
});

describe("two jobs on one belt", () => {
  const on = (id: string, belt: Partial<VisionJob["belt"]>) => ({
    ...emptyJob(id), id, camera: "sim:belt", belt: { velocity: [30, 0] as [number, number], encoder: null, encoderScale: 1, ...belt },
  });

  it("names the job whose belt is followed otherwise", () => {
    const job = on("a", {});
    // The direction may differ: another robot's coordinates.
    expect(otherBelt(job, [job, on("b", { velocity: [0, 30] })])).toBeNull();
    expect(otherBelt(job, [job, on("b", { velocity: [28, 0] })])?.id).toBe("b");
    expect(otherBelt(job, [job, on("b", { encoder: "enc1" })])?.id).toBe("b");
    expect(otherBelt(on("a", { encoder: "enc1" }), [on("b", { encoder: "enc1", velocity: [10, 0] })])).toBeNull();
    // A belt with no speed yet, and a table, say nothing.
    expect(otherBelt(job, [on("b", { velocity: [0, 0] }), { ...on("c", {}), belt: null }])).toBeNull();
    expect(otherBelt({ ...job, belt: null }, [on("b", {})])).toBeNull();
  });
});

describe("standIns", () => {
  const cameras: CameraInfo[] = [
    { id: "sim", name: "Practice camera", kind: "simulated" },
    { id: "usb:MacBook Pro Camera", name: "MacBook Pro Camera", kind: "usb" },
    { id: "usb:KS2A543", name: "KS2A543", kind: "usb" },
    { id: "gige:A1", name: "A1", kind: "industrial", missing: true },
    { id: "usb:HD USB Camera", name: "HD USB Camera", kind: "usb", missing: true },
  ];
  it("offers the USB cameras there now when the job's USB camera is not found", () => {
    expect(standIns("usb:HD USB Camera", cameras)?.map((c) => c.id)).toEqual(["usb:MacBook Pro Camera", "usb:KS2A543"]);
  });
  it("offers nothing while the camera is there, or for other kinds of camera", () => {
    expect(standIns("usb:KS2A543", cameras)).toBeNull();
    expect(standIns("gige:A1", cameras)).toBeNull();
    expect(standIns(null, cameras)).toBeNull();
  });
  it("says so when no USB camera is there", () => {
    expect(standIns("usb:HD USB Camera", cameras.filter((c) => c.kind !== "usb" || c.missing))).toEqual([]);
  });
});

describe("external detector", () => {
  const info = (job: string, name: string): ExternalDetectorInfo => ({
    job,
    jobName: job,
    url: "http://127.0.0.1:52011",
    ready: true,
    name,
    sent: 0,
    answered: 0,
    failed: 0,
    lastMs: null,
    classes: [
      { type: 0, label: "bottle" },
      { type: 2, label: null },
    ],
    problem: null,
  });
  const job = withDetector({ ...emptyJob("Cans"), id: "j" }, NEW_DETECTOR);

  it("each job has its own detector", () => {
    expect(detectorFor(job, { detectors: [info("other", "x"), info("j", "own")] })?.name).toBe("own");
    expect(detectorFor(job, { detectors: [info("other", "x")] })).toBeNull();
    expect(detectorFor(job, null)).toBeNull();
  });

  it("lists the types reported, seen and taken, and makes parts for them", () => {
    const bottle = partForType(job, 0, "bottle");
    expect(bottle).toMatchObject({ id: 1, name: "bottle", finder: { kind: "external", type: 0 }, enabled: true });
    expect(partForType({ ...job, parts: [bottle] }, 5, null)).toMatchObject({ id: 2, name: "Type 5" });
    const off = { ...partForType({ ...job, parts: [bottle] }, 2, "cap"), enabled: false };
    const withParts = { ...job, parts: [bottle, off] };
    const found = [{ part: 1 } as FoundPart, { part: 1 } as FoundPart];
    const ignored = [{ type: 7, label: "can", confidence: 0.9, u: 0, v: 0, width: 1, length: 1, angle: null, why: "noPart" as const }];
    const rows = detectorTypes(withParts, info("j", "d"), found, ignored);
    expect(rows.map((r) => [r.type, r.label, r.part?.id ?? null, r.seen])).toEqual([
      [0, "bottle", 1, 2],
      [2, null, 2, 0],
      [7, "can", null, 1],
    ]);
    // Detector parts have no size to teach again.
    expect(needsTeachingAgain(bottle, 0.25)).toBe(false);
  });

  it("switching how a job finds its parts drops them", () => {
    const taught = { ...emptyJob("A"), parts: [{ id: 1 } as VisionPart] };
    expect(withDetector(taught, NEW_DETECTOR)).toMatchObject({ parts: [], detector: { kind: "external", minConfidence: 0.5 } });
    expect(withDetector(job, null).detector).toBeNull();
  });
});

describe("the detector the app starts", () => {
  it("reads and writes arguments like a shell", () => {
    expect(splitArgs('yolov8_detect.py --host {host}  --port {port}')).toEqual(["yolov8_detect.py", "--host", "{host}", "--port", "{port}"]);
    expect(splitArgs(`"C:\\My models\\best.pt" --name 'a b' "" x`)).toEqual(["C:\\My models\\best.pt", "--name", "a b", "", "x"]);
    expect(splitArgs("   ")).toEqual([]);
    const args = ["detect.py", "--model", "models/my best.pt", "", 'say "hi"'];
    expect(splitArgs(joinArgs(args))).toEqual(args);
  });

  it("reads variables one per line", () => {
    expect(parseEnv("DELTAX_MODEL_PATH = models/best.pt\n\nbroken\n=x\nA=b=c")).toEqual({ DELTAX_MODEL_PATH: "models/best.pt", A: "b=c" });
    expect(parseEnv(envText({ A: "1", B: "two" }))).toEqual({ A: "1", B: "two" });
  });

  it("writes a folder inside the project relative to it", () => {
    expect(folderInProject("/p/Cell/detectors", "/p/Cell")).toBe("detectors");
    expect(folderInProject("/p/Cell", "/p/Cell/")).toBe("");
    expect(folderInProject("/p/Cell2/x", "/p/Cell")).toBe("/p/Cell2/x");
    expect(folderInProject("C:\\Users\\me\\Cell\\det", "c:\\users\\me\\cell")).toBe("det");
  });

  it("keeps the rest of the detector when the command changes", () => {
    const job = withDetector(emptyJob("Job 1"), NEW_DETECTOR);
    const started = withStart(job, NEW_START);
    expect(started.detector).toEqual({ ...NEW_DETECTOR, start: NEW_START });
    expect(withStart(started, null).detector?.start).toBeNull();
    expect(withStart(emptyJob("Job 2"), NEW_START).detector).toBeFalsy();
  });
});

describe("an arm's tool on the calibration marks", () => {
  it("must point straight down, within 2°", () => {
    expect(toolPointsDown({ w: 180, u: 0 }, true)).toBe(true);
    expect(toolPointsDown({ w: -179, u: 1 }, true)).toBe(true);
    expect(toolPointsDown({ w: -90, u: 0 }, true)).toBe(false);
    expect(toolPointsDown({ w: 180, u: 10 }, true)).toBe(false);
    // A delta's W is an axis, not the tool's tilt.
    expect(toolPointsDown({ w: 45, u: null }, false)).toBe(true);
    expect(toolPointsDown(null, true)).toBe(true);
  });
});
