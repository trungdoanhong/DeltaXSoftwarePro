import { afterEach, describe, expect, it, vi } from "vitest";
import type { ApiError, VisionJob } from "../types";
import {
  BELT_PRACTICE_JOB,
  BIN_PRACTICE_JOB,
  beltPartsAt,
  CHECKS_PRACTICE_JOB,
  CLEAR_PRACTICE_JOB,
  CODES_PRACTICE_JOB,
  GLOSSY_PRACTICE_JOB,
  MOCK_GIGE,
  MOCK_GIGE_OFF,
  mockDetect,
  PRACTICE_JOB,
  SIM_BELT_CAMERA,
  SIM_BIN_CAMERA,
  SIM_CAMERA,
  SIM_CLEAR_CAMERA,
  SIM_CODES_CAMERA,
  SIM_SHINY_CAMERA,
  visionMock as api,
  SIM_TEXT_CAMERA,
  TEXT_PRACTICE_JOB,
  ARM_PRACTICE_JOB,
  SIM_ARM_CAMERA,
  SIM_LEFT_CAMERA,
  SIM_RIGHT_CAMERA,
  WIDE_PRACTICE_JOB,
  KINDS_PRACTICE_JOB,
  SIM_KINDS_CAMERA,
} from "./vision";
import { formatFits, formatNeeds, NEW_DETECTOR, partForType, suggestFormat } from "../../panels/vision/model";
import { beltWay, fitCalibration } from "./vision/calib";
import { boardToRobot, CODE_LABELS, SCENE_ITEMS, TEXT_LABELS, textLineOnScreen, toPixel, toRobot } from "./vision/scene";

async function rejection(promise: Promise<unknown>): Promise<ApiError> {
  try {
    await promise;
  } catch (e) {
    return e as ApiError;
  }
  throw new Error("expected the call to be rejected");
}

const blank = (name: string): VisionJob => ({
  id: "",
  name,
  camera: SIM_CAMERA,
  belt: null,
  imageSize: null,
  region: null,
  parts: [],
  output: { list: "Parts", order: "nearestRobot", maxParts: null },
});

/** The revision the table camera's calibration is at: a new one replaces it. */
const tableRevision = async () => (await api.visionState()).setups.find((s) => s.camera === SIM_CAMERA)?.calibration.revision;

describe("mock vision slice", () => {
  it("the practice camera maps pixels and robot positions both ways", () => {
    for (const item of SCENE_ITEMS) {
      const [u, v] = toPixel(item.x, item.y);
      const [x, y] = toRobot(u, v);
      expect(x).toBeCloseTo(item.x, 9);
      expect(y).toBeCloseTo(item.y, 9);
      expect(u).toBeGreaterThan(0);
      expect(v).toBeLessThan(600);
    }
  });

  it("practice makes a taught, calibrated job that finds the parts where they are", async () => {
    const job = await api.visionPractice();
    expect(job.name).toBe(PRACTICE_JOB);
    expect(job.parts.map((p) => p.name)).toEqual(["Red disc", "Blue bar", "Green disc", "White block"]);
    // Asking again keeps the one job.
    expect((await api.visionPractice()).id).toBe(job.id);
    const state = await api.visionState();
    expect(state.jobs.filter((j) => j.name === PRACTICE_JOB)).toHaveLength(1);
    expect(state.setups.find((s) => s.camera === SIM_CAMERA)?.calibration.fit?.maxMm).toBeLessThan(1e-6);

    const seen = await api.visionDetect(PRACTICE_JOB);
    expect(seen.parts).toHaveLength(11);
    expect(seen.unclear).toBe(1);
    const clear = SCENE_ITEMS.filter((i) => !i.touching);
    for (const part of seen.parts) {
      const truth = clear.find((i) => Math.hypot(i.x - part.x!, i.y - part.y!) < 0.01);
      expect(truth, `${part.name} at ${part.x}, ${part.y}`).toBeDefined();
      expect(part.name).toBe(truth!.name);
    }
    // Nearest to the robot's centre first.
    const reach = seen.parts.map((p) => Math.hypot(p.x!, p.y!));
    expect([...reach].sort((a, b) => a - b)).toEqual(reach);

    const frame = await api.visionFrame(job.id);
    expect(frame.calibrated).toBe(true);
    expect(frame.found.filter((f) => f.unclear === "tooBig")).toHaveLength(1);
  });

  it("order, limit and search area shape the list", async () => {
    const job = await api.visionPractice();
    const some = await api.visionSaveJob({ ...job, output: { list: "Top", order: "byX", maxParts: 3 } });
    let seen = mockDetect(some.id);
    expect(seen.list).toBe("Top");
    expect(seen.parts).toHaveLength(3);
    expect(seen.parts[0].x!).toBeLessThan(seen.parts[2].x!);
    // Only the right half of the picture.
    await api.visionSaveJob({ ...some, region: { x: 400, y: 0, width: 400, height: 600 }, output: { ...some.output, maxParts: null } });
    seen = mockDetect(some.id);
    expect(seen.parts.length).toBeGreaterThan(0);
    expect(seen.parts.every((p) => p.u >= 400)).toBe(true);
    expect(seen.unclear).toBe(0);
    await api.visionPractice();
  });

  it("teaches a part from a box around it and counts the ones like it", async () => {
    const job = await api.visionSaveJob(blank("t-teach"));
    const [u, v] = toPixel(-20, 12);
    const proposal = await api.visionTeach(job.id, { x: u - 80, y: v - 80, width: 160, height: 160 });
    expect(proposal.found).toBe(3);
    expect(proposal.like?.filter((f) => !f.unclear)).toHaveLength(3);
    expect(proposal.quality).toBe("good");
    expect(proposal.part.finder.kind).toBe("color");
    expect(proposal.part.length / proposal.part.width).toBeCloseTo(32 / 12, 5);
    // A box around nothing gives a proposal nobody should accept.
    expect((await api.visionTeach(job.id, { x: 2, y: 2, width: 30, height: 30 })).quality).toBe("poor");
    expect((await rejection(api.visionTeach(job.id, { x: 2, y: 2, width: 3, height: 3 }))).code).toBe("invalidArgument");
    await api.visionDeleteJob(job.id);
  });

  it("teaches a part by its shape, its outline drawn and areas of it left out", async () => {
    const job = await api.visionSaveJob(blank("t-shape"));
    const [u, v] = toPixel(-20, 12);
    const box = { x: u - 80, y: v - 80, width: 160, height: 160 };
    const proposal = await api.visionTeach(job.id, { ...box, by: "shape" });
    expect(proposal.part.finder).toEqual({ kind: "shape", minScore: 0.7 });
    // A bar looks the same after half a turn; a colour does not matter, its outline does.
    expect(proposal.part.model?.turns).toBe(2);
    expect(proposal.found).toBe(3);
    expect(proposal.edges?.length).toBeGreaterThan(20);
    const left = await api.visionTeach(job.id, { ...box, by: "shape", ignore: [{ x: u - 80, y: v - 80, width: 80, height: 160 }] });
    expect(left.edges!.length).toBeLessThan(proposal.edges!.length);
    expect(left.part.model?.ignore).toHaveLength(1);
    // Found by its shape, with its direction known to its half turn.
    const saved = await api.visionSaveJob({ ...job, parts: [proposal.part] });
    const seen = mockDetect(saved.id);
    expect(seen.parts.length).toBe(3);
    expect(seen.parts.every((p) => p.anglePeriod === 180)).toBe(true);
    // Picked 10 px along the sample from its middle: every bar is picked that far along its own length, its box still around its middle.
    const model = proposal.part.model!;
    const picked = await api.visionSaveJob({ ...saved, parts: [{ ...proposal.part, model: { ...model, pick: [model.centre[0] + 10, model.centre[1]] } }] });
    const moved = mockDetect(picked.id);
    expect(moved.parts.length).toBe(3);
    for (const p of moved.parts) {
      const [cu, cv] = p.boxCentre!;
      expect(Math.hypot(p.u - cu, p.v - cv)).toBeCloseTo(10, 6);
    }
    await api.visionDeleteJob(job.id);
  });

  it("refuses jobs it cannot use and detection without robot positions", async () => {
    expect((await rejection(api.visionSaveJob(blank("  ")))).code).toBe("invalidArgument");
    const bad = { ...blank("t-bad"), output: { list: "my list", order: "byX" as const, maxParts: null } };
    expect((await rejection(api.visionSaveJob(bad))).code).toBe("invalidArgument");
    await api.visionPractice();
    expect((await rejection(api.visionSaveJob(blank("practice")))).code).toBe("conflict");
    expect((await rejection(api.visionFrame("nowhere"))).code).toBe("notFound");

    const file = await api.visionSaveJob({ ...blank("t-file"), camera: "file:/tmp/table.png" });
    expect((await rejection(api.visionDetect(file.id))).message).toContain("not calibrated");
    expect((await api.visionState()).cameras.map((c) => c.kind)).toContain("file");
    await api.visionDeleteJob(file.id);
    expect((await rejection(api.visionDeleteJob(file.id))).code).toBe("notFound");
  });

  it("shows a folder of pictures one after the other", async () => {
    const camera = "folder:/tmp/Shots";
    await api.visionSaveJob({ ...blank("t-folder"), camera });
    const placeOf = (state: Awaited<ReturnType<typeof api.visionState>>) => state.cameras.find((c) => c.id === camera)?.folder;
    expect(placeOf(await api.visionState())).toEqual({ at: 0, count: 3, name: "part-01.jpg" });
    expect(placeOf(await api.visionStepFolder(camera, 1))?.at).toBe(1);
    expect(placeOf(await api.visionStepFolder(camera, -2))?.at).toBe(2);
    expect((await rejection(api.visionStepFolder("sim", 1))).code).toBe("invalidArgument");
  });

  it("fits a calibration from clicked points and reports the error of each", () => {
    const at = (x: number, y: number, check = false) => ({ image: toPixel(x, y), robot: [x, y] as [number, number], check });
    const two = fitCalibration([at(-60, -40), at(60, 40)], false);
    expect(two?.kind).toBe("similarity");
    expect(two?.maxMm).toBeLessThan(1e-6);
    expect(two?.mmPerPx).toBeCloseTo(0.25, 6);
    expect(fitCalibration([at(0, 0)], false)).toBeNull();

    // One point typed 2 mm off shows up in the errors; the check point is not used.
    const wrong = { ...at(60, -40), robot: [62, -40] as [number, number] };
    const fit = fitCalibration([at(-60, -40), wrong, at(60, 40), at(-60, 40), at(0, 0, true)], false);
    expect(fit?.kind).toBe("homography");
    expect(fit?.residualsMm).toHaveLength(5);
    expect(fit!.maxMm).toBeGreaterThan(0.3);
    expect(fit!.checkMaxMm).toBeGreaterThan(0.2);
    expect(fit!.checkMaxMm).toBeLessThan(1.5);
  });

  describe("the practice belt", () => {
    afterEach(() => vi.useRealTimers());

    it("lists each part riding past once, with the moment of the picture", async () => {
      vi.useFakeTimers({ toFake: ["Date"] });
      const start = Date.now();
      const job = await api.visionPractice(true);
      expect(job.name).toBe(BELT_PRACTICE_JOB);
      expect(job.camera).toBe(SIM_BELT_CAMERA);
      expect(job.belt?.velocity).toEqual([30, 0]);
      expect(job.output).toEqual({ list: "BeltParts", order: "firstToLeave", maxParts: null });
      expect((await api.visionState()).cameras.map((c) => c.id)).toContain(SIM_BELT_CAMERA);

      // Some time after the belt started: a few parts in view, furthest along first.
      vi.setSystemTime(start + 9000);
      const first = mockDetect(job.id);
      expect(first.parts.length).toBeGreaterThanOrEqual(2);
      expect(first.belt).toEqual([30, 0]);
      expect(first.time).toBeCloseTo((start + 9000) / 1000, 6);
      const xs = first.parts.map((p) => p.x!);
      expect([...xs].sort((a, b) => b - a)).toEqual(xs);

      // Half a second later the same parts are known: only one that came in since is new.
      vi.setSystemTime(start + 9500);
      expect(mockDetect(job.id).parts).toEqual([]);
      vi.setSystemTime(start + 12000);
      const next = mockDetect(job.id);
      expect(next.parts.length).toBeLessThanOrEqual(1);
      for (const part of [...first.parts, ...next.parts]) {
        const at = start + (part === next.parts[0] ? 12000 : 9000);
        expect(beltPartsAt(at).some((i) => Math.hypot(i.x - part.x!, i.y - part.y!) < 0.01)).toBe(true);
      }
    });
  });

  it("a chessboard and two marks calibrate the practice camera", async () => {
    const spec = { cols: 9, rows: 6, squareMm: 15 };
    expect((await rejection(api.visionFindBoard(SIM_CAMERA, spec))).message).toMatch(/corners were found/);
    expect((await api.visionPracticeBoard(true)).practiceBoard).toBe(true);
    expect((await rejection(api.visionFindBoard(SIM_CAMERA, { ...spec, cols: 8 }))).message).toMatch(/number of corners/);
    const board = await api.visionFindBoard(SIM_CAMERA, spec);
    expect(board.corners).toHaveLength(54);
    // The picture shows the board, nothing to pick.
    await api.visionPractice();
    expect((await api.visionFrame(PRACTICE_JOB, { image: false })).found).toEqual([]);

    const mark = (bx: number, by: number, check = false) => {
      const robot = boardToRobot(bx, by);
      return { image: toPixel(robot[0], robot[1]), robot, check };
    };
    const calibration = {
      points: [mark(0, 0), mark(120, 75), mark(120, 0, true)],
      mirrored: false,
      robot: null,
      imageSize: board.imageSize,
      board,
      fit: null,
      updatedMs: null,
    };
    const stored = await api.visionSetCalibration(SIM_CAMERA, { ...calibration, revision: await tableRevision() });
    expect(stored.fit?.kind).toBe("board");
    expect(stored.fit?.boardScale).toBeCloseTo(1, 6);
    expect(stored.fit?.checkMaxMm).toBeLessThan(1e-6);
    // A square size typed wrong shows as a board scale far from 1.
    const wrong = await api.visionFindBoard(SIM_CAMERA, { ...spec, squareMm: 20 });
    const off = await api.visionSetCalibration(SIM_CAMERA, { ...calibration, revision: stored.revision, board: wrong });
    expect(off.fit?.boardScale).toBeCloseTo(0.75, 6);
    // A board alone is kept: the marks come next.
    await api.visionSetCalibration(SIM_CAMERA, { ...calibration, revision: off.revision, points: [] });
    expect((await api.visionState()).setups.find((s) => s.camera === SIM_CAMERA)?.calibration.board).not.toBeNull();
    await api.visionPracticeBoard(false);
  });

  it("a tool laid along the belt places the board and gives the belt direction", async () => {
    await api.visionPracticeBoard(true);
    const board = await api.visionFindBoard(SIM_CAMERA, { cols: 9, rows: 6, squareMm: 15 });
    await api.visionPracticeBoard(false);
    // The belt runs 30° in robot coordinates; P1 lies at the board's corner 0.
    const d = [Math.cos(Math.PI / 6), Math.sin(Math.PI / 6)] as const;
    const placement = (across: number, check = false) => {
      const start = boardToRobot(10, 20 + across);
      const at = (k: number): [number, number] => [start[0] + d[0] * k, start[1] + d[1] * k];
      return {
        image: [toPixel(...at(0)), toPixel(...at(50))],
        robot: [at(150), at(200)],
        check,
      };
    };
    const stored = await api.visionSetCalibration(SIM_CAMERA, {
      revision: await tableRevision(),
      points: [],
      mirrored: false,
      robot: null,
      imageSize: board.imageSize,
      board,
      tool: { gapsMm: [50, 100, 50], placements: [placement(0), placement(30), placement(15, true), { image: [], robot: [], check: false }] },
      fit: null,
      updatedMs: null,
    });
    const fit = stored.fit!;
    expect(fit.kind).toBe("board");
    expect(fit.belt![0]).toBeCloseTo(d[0], 6);
    expect(fit.belt![1]).toBeCloseTo(d[1], 6);
    expect(fit.checkMaxMm).toBeLessThan(1e-3);
    expect(fit.tool!.placements).toHaveLength(4);
    expect(fit.tool!.placements[0].touchedMm).toBeCloseTo(50, 6);
    expect(fit.tool!.placements[0].seenMm).toBeCloseTo(50, 3);
    expect(fit.tool!.placements[3].errorMm).toBeNull();
  });

  it("the camera measures the practice belt's velocity", async () => {
    const belt = await api.visionPractice(true);
    const m = await api.visionMeasureBelt(belt.id, 0.5);
    expect(m.velocity[0]).toBeCloseTo(30, 0);
    expect(m.tracks).toBeGreaterThan(0);
    const still = await api.visionMeasureBelt((await api.visionPractice()).id, 0.5);
    expect(still.speed).toBe(0);
  });

  it("a mark touched again gives the belt's way only when the tool followed it", () => {
    const mark = { image: [100, 100] as [number, number], robot: [-40, 10] as [number, number], check: false, beltImage: 0, beltRobot: 200 };
    const calibration = {
      points: [mark],
      mirrored: false,
      robot: null,
      imageSize: null,
      board: null,
      fit: null,
      updatedMs: null,
      again: { point: 0, robot: [20, 10] as [number, number], belt: 260 },
    };
    expect(beltWay(calibration)).toEqual([1, 0]);
    // The belt ran but the tool stayed where it was: it did not follow the mark.
    expect(beltWay({ ...calibration, again: { point: 0, robot: [-40, 10], belt: 260 } })).toBeNull();
    // The belt hardly ran.
    expect(beltWay({ ...calibration, again: { point: 0, robot: [-35, 10], belt: 205 } })).toBeNull();
  });

  it("an industrial camera keeps its settings, and one off the network gets an address first", async () => {
    vi.useFakeTimers();
    const searching = api.visionFindCameras();
    await vi.runAllTimersAsync();
    const state = await searching;
    const ready = state.cameras.find((c) => c.id === MOCK_GIGE);
    expect(ready?.kind).toBe("industrial");
    expect(state.cameras.find((c) => c.id === MOCK_GIGE_OFF)?.offNetwork).toBe("192.168.1.10/24");

    const set = await api.visionSetCameraSettings({ camera: MOCK_GIGE, exposureUs: 8000, gain: null });
    expect(set.cameraSettings).toEqual([{ camera: MOCK_GIGE, exposureUs: 8000, gain: null }]);
    expect((await rejection(api.visionSetCameraSettings({ camera: MOCK_GIGE, exposureUs: 0, gain: null }))).code).toBe(
      "invalidArgument",
    );
    expect((await api.visionSetCameraSettings({ camera: MOCK_GIGE, exposureUs: null, gain: null })).cameraSettings).toEqual([]);

    const job = await api.visionSaveJob({ ...blank("Off network"), camera: MOCK_GIGE_OFF });
    const refused = rejection(api.visionFrame(job.id));
    await vi.runAllTimersAsync();
    expect((await refused).code).toBe("notConnected");
    const taking = api.visionCameraTakeAddress(MOCK_GIGE_OFF);
    await vi.runAllTimersAsync();
    const after = (await taking).cameras.find((c) => c.id === MOCK_GIGE_OFF);
    expect(after?.offNetwork).toBeUndefined();
    expect(after?.address).toBe("192.168.1.204");
    const picture = api.visionFrame(job.id);
    await vi.runAllTimersAsync();
    expect((await picture).width).toBeGreaterThan(0);
    vi.useRealTimers();
  });

  it("a detector command runs only once it is allowed on this computer", async () => {
    const job = await api.visionSaveJob({
      ...blank("Started by the app"),
      detector: { ...NEW_DETECTOR, start: { command: "python", args: ["detect.py", "--port", "{port}"], folder: "detectors", env: {} } },
    });
    let run = (await api.visionDetectors()).runs?.find((r) => r.job === job.id);
    expect(run?.state).toBe("needsApproval");
    expect(run?.commandLine).toBe("python detect.py --port 52011");
    // The app asks it at the port it gave it.
    expect((await api.visionDetectors()).detectors.find((d) => d.job === job.id)?.url).toBe("http://127.0.0.1:52011");
    expect((await rejection(api.visionRunDetector(job.id, true))).code).toBe("invalidArgument");
    run = (await api.visionAllowDetector(job.id)).runs?.find((r) => r.job === job.id);
    expect(run?.state).toBe("running");
    run = (await api.visionRunDetector(job.id, false)).runs?.find((r) => r.job === job.id);
    expect(run?.state).toBe("stopped");
    // Another command: asked again.
    const changed = await api.visionSaveJob({ ...job, detector: { ...job.detector!, start: { ...job.detector!.start!, args: ["other.py"] } } });
    run = (await api.visionDetectors()).runs?.find((r) => r.job === changed.id);
    expect(run?.state).toBe("needsApproval");
    // No command: nothing to allow.
    const plain = await api.visionSaveJob({ ...blank("By hand"), detector: NEW_DETECTOR });
    expect((await rejection(api.visionAllowDetector(plain.id))).code).toBe("invalidArgument");
  });

  it("a job can let the practice detector find its parts, one way only", async () => {
    await api.visionPractice();
    const made = await api.visionSaveJob({ ...blank("Detector job"), detector: { ...NEW_DETECTOR, url: "localhost:8765/" } });
    expect(made.detector?.url).toBe("http://localhost:8765");
    const info = (await api.visionDetectors()).detectors.find((d) => d.job === made.id)!;
    expect(info.ready).toBe(true);
    const types = info.classes;
    expect(types.map((c) => c.label)).toEqual(["red-disc", "blue-bar", "green-disc", "white-block"]);
    // Nothing is a part yet: every object is left out, greyed on the picture.
    let frame = await api.visionFrame(made.id);
    expect(frame.found).toEqual([]);
    expect(frame.ignored?.every((o) => o.why === "noPart")).toBe(true);
    const job = await api.visionSaveJob({ ...made, parts: [partForType(made, 0, "red-disc")] });
    frame = await api.visionFrame(job.id);
    expect(frame.found.length).toBe(4);
    // The two red discs that touch leave the detector unsure.
    expect(frame.ignored?.filter((o) => o.why === "lowConfidence")).toHaveLength(2);
    // A colour part in a detector job, or two parts on one type, are refused.
    const colour = (await api.visionState()).jobs.find((j) => j.name === PRACTICE_JOB)!.parts[0];
    expect((await rejection(api.visionSaveJob({ ...job, parts: [...job.parts, { ...colour, id: 9 }] }))).message).toMatch(/one way/);
    const twin = { ...partForType(job, 0, null), id: 9 };
    expect((await rejection(api.visionSaveJob({ ...job, parts: [...job.parts, twin] }))).message).toMatch(/type 0/);
    // On another camera the detector does not answer: the picture says why, a program fails.
    const away = await api.visionSaveJob({ ...job, camera: MOCK_GIGE });
    expect((await api.visionFrame(away.id)).problem).toMatch(/does not answer at http:\/\/localhost:8765/);
    expect((await rejection(api.visionDetect(away.name))).code).toBe("invalidArgument");
  });

  it("an address is written out in full, https and other schemes are refused", async () => {
    const job = await api.visionSaveJob({ ...blank("Remote"), detector: { ...NEW_DETECTOR, url: " http://gpu-pc:8000/yolo/ " } });
    expect(job.detector?.url).toBe("http://gpu-pc:8000/yolo");
    for (const url of ["https://gpu-pc:8000", "ftp://gpu-pc", "http://gpu-pc:99999"]) {
      expect((await rejection(api.visionSaveJob({ ...job, detector: { ...job.detector!, url } }))).code).toBe("invalidArgument");
    }
    const none = await api.visionSaveJob({ ...job, detector: { ...job.detector!, url: "" } });
    expect(none.detector?.url).toBeNull();
    const info = (await api.visionDetectors()).detectors.find((d) => d.job === none.id)!;
    expect(info.url).toBeNull();
    expect(info.problem).toMatch(/no detector yet/);
  });

  it("a detector to start from is set up and started in one step", async () => {
    await api.visionPractice();
    const made = await api.visionSaveJob({ ...blank("From the sample"), detector: NEW_DETECTOR });
    const job = await api.visionCreateDetector(made.id);
    expect(job.detector?.start).toEqual({ command: "python3", args: ["detector.py"], folder: "detectors", env: {} });
    const state = await api.visionDetectors();
    expect(state.runs?.find((r) => r.job === job.id)?.state).toBe("running");
    expect(state.detectors.find((d) => d.job === job.id)?.ready).toBe(true);
    // A job that finds its parts itself has no detector to create.
    const plain = await api.visionSaveJob(blank("Plain"));
    expect((await rejection(api.visionCreateDetector(plain.id))).code).toBe("invalidArgument");
  });

  it("the checking practice passes the good bars and fails the scratched one for its surface", async () => {
    const job = await api.visionPractice(false, true);
    expect(job.name).toBe(CHECKS_PRACTICE_JOB);
    expect(job.parts[0].checks?.map((c) => c.name)).toEqual(["Length", "End", "Surface"]);
    const seen = await api.visionDetect(CHECKS_PRACTICE_JOB);
    expect(seen.parts).toHaveLength(3);
    const failed = seen.parts.filter((p) => p.pass === false);
    expect(failed).toHaveLength(1);
    const scratched = SCENE_ITEMS.find((i) => i.scratched)!;
    expect(Math.hypot(failed[0].x! - scratched.x, failed[0].y! - scratched.y)).toBeLessThan(0.01);
    expect(failed[0].checks?.filter((c) => c.fail).map((c) => [c.name, c.fail])).toEqual([["Surface", "high"]]);
    for (const part of seen.parts) {
      const length = part.checks!.find((c) => c.name === "Length")!;
      expect(length.unit).toBe("mm");
      expect(length.value!).toBeCloseTo(32, 1);
      expect(length.points).toHaveLength(2);
    }
    // Checks switched off are not measured; a hole that is not there is not found.
    const hole = { id: 4, name: "Hole", kind: { type: "circle" as const, area: { x: 60, y: 60, width: 30, height: 30 }, maxOffset: null }, min: 5, max: 6, enabled: true };
    const part = job.parts[0];
    await api.visionSaveJob({ ...job, parts: [{ ...part, checks: [...part.checks!.map((c) => ({ ...c, enabled: false })), hole] }] });
    const again = await api.visionDetect(CHECKS_PRACTICE_JOB);
    expect(again.parts.every((p) => p.pass === false && p.checks?.length === 1 && p.checks[0].fail === "notFound")).toBe(true);
  });

  it("a check learned from good parts says so until two are learned, then fails the scratched bar", async () => {
    const job = await api.visionPractice(false, true);
    const part = job.parts[0];
    const defects = { id: 9, name: "Defects", kind: { type: "learned" as const, area: null, tolerance: 5, look: null }, min: null, max: 1, enabled: true };
    const saved = await api.visionSaveJob({ ...job, parts: [{ ...part, checks: [...part.checks!.map((c) => ({ ...c, enabled: false })), defects] }] });
    const before = await api.visionDetect(CHECKS_PRACTICE_JOB);
    expect(before.parts.every((p) => p.checks?.[0].fail === "notLearned")).toBe(true);
    // One good bar clicked on the picture, then every bar shown.
    const frame = await api.visionFrame(saved.id, { detect: true });
    // Not learned yet, every bar fails: the first one shown is clicked.
    const good = frame.found.find((f) => f.part === part.id)!;
    const one = await api.visionLearnCheck(saved.id, part.id, 9, [good.u, good.v]);
    expect(one.parts[0].checks?.find((c) => c.id === 9)?.kind).toMatchObject({ look: { parts: 1 } });
    expect((await rejection(api.visionLearnCheck(saved.id, part.id, 9, [3, 3]))).code).toBe("invalidArgument");
    expect((await rejection(api.visionLearnCheck(saved.id, part.id, 1, null))).code).toBe("invalidArgument");
    const all = await api.visionLearnCheck(saved.id, part.id, 9, null);
    expect(all.parts[0].checks?.find((c) => c.id === 9)?.kind).toMatchObject({ look: { parts: 4 } });
    const after = await api.visionDetect(CHECKS_PRACTICE_JOB);
    expect(after.parts.filter((p) => p.pass === false)).toHaveLength(1);
  });

  it("a belt job takes its pictures every so many mm or on a sensor, where the camera has one", async () => {
    const job = await api.visionPractice(true);
    const belt = job.belt!;
    const travel = await api.visionSaveJob({ ...job, belt: { ...belt, pictures: { kind: "travel", mm: 40 } } });
    expect(travel.belt?.pictures).toEqual({ kind: "travel", mm: 40 });
    expect((await rejection(api.visionSaveJob({ ...travel, belt: { ...belt, pictures: { kind: "travel", mm: 0 } } }))).code).toBe("invalidArgument");
    const sensor = { kind: "line" as const, line: 0, falling: false, strobe: 1 };
    expect((await api.visionSaveJob({ ...travel, belt: { ...belt, pictures: sensor } })).belt?.pictures).toEqual(sensor);
    expect((await rejection(api.visionSaveJob({ ...job, belt: { ...belt, pictures: { ...sensor, strobe: 0 } } }))).code).toBe("invalidArgument");
    // The table camera has no input line.
    const table = { ...job, camera: SIM_CAMERA, belt: { ...belt, pictures: sensor } };
    expect((await rejection(api.visionSaveJob(table))).code).toBe("invalidArgument");
  });

  it("the codes practice reads every label with its text, where it lies and which way it reads", async () => {
    const job = await api.visionPractice(false, false, true);
    expect(job.name).toBe(CODES_PRACTICE_JOB);
    expect(job.camera).toBe(SIM_CODES_CAMERA);
    expect(job.parts.map((p) => p.name)).toEqual(["Square codes", "Barcodes"]);
    const frame = await api.visionFrame(CODES_PRACTICE_JOB, { image: false });
    expect(frame.found).toHaveLength(CODE_LABELS.length);
    for (const label of CODE_LABELS) {
      const read = frame.found.find((f) => f.text === label.text)!;
      expect(read.code).toBe(label.kind);
      expect(read.name).toBe(label.kind === "qr" || label.kind === "dataMatrix" ? "Square codes" : "Barcodes");
      expect(Math.hypot(read.x! - label.x, read.y! - label.y)).toBeLessThan(0.01);
      expect(read.corners).toHaveLength(4);
      // The top left corner to the top right one is the way it reads.
      const [a, b] = read.corners!;
      const way = (Math.atan2(-(b[1] - a[1]), b[0] - a[0]) * 180) / Math.PI;
      expect(Math.abs(((way - read.angle! + 540) % 360) - 180)).toBeLessThan(0.5);
    }
    // A part reads only its kinds; no kind at all, or a check on a code, is refused.
    const qr = { ...job.parts[0], finder: { kind: "code" as const, kinds: ["qr" as const] } };
    await api.visionSaveJob({ ...job, parts: [qr] });
    expect((await api.visionFrame(CODES_PRACTICE_JOB, { image: false })).found.map((f) => f.code)).toEqual(["qr", "qr", "qr"]);
    expect((await rejection(api.visionSaveJob({ ...job, parts: [{ ...qr, finder: { kind: "code", kinds: [] } }] }))).code).toBe("invalidArgument");
    const check = { id: 1, name: "Surface", kind: { type: "compare" as const, area: null, threshold: 40 }, min: null, max: 1, enabled: true };
    expect((await rejection(api.visionSaveJob({ ...job, parts: [{ ...qr, checks: [check] }] }))).code).toBe("invalidArgument");
  });

  it("the text practice reads each lot number and date, not the scratched or missing one", async () => {
    const job = await api.visionPractice(false, false, false, false, false, true);
    expect(job.name).toBe(TEXT_PRACTICE_JOB);
    expect(job.camera).toBe(SIM_TEXT_CAMERA);
    expect(job.parts.map((p) => p.name)).toEqual(["Lot", "Expiry"]);
    const frame = await api.visionFrame(TEXT_PRACTICE_JOB, { image: false });
    expect(frame.found.map((f) => f.text).sort()).toEqual(
      ["LOT 4471-B", "LOT 4471-B", "LOT 4472-A", "LOT 4472-A", "LOT 5509-C", "LOT 5509-C", "EXP 2027-03-18", "EXP 2027-03-18", "EXP 2027-04-02", "EXP 2026-11-30"].sort(),
    );
    expect(frame.found.every((f) => f.code === null && f.corners?.length === 4)).toBe(true);
    // A line taught from a box round it: its format, and how many lines of it read.
    const date = textLineOnScreen(TEXT_LABELS[0], 1);
    const box = { x: date.u - date.length / 2 - 6, y: date.v - date.height, width: date.length + 12, height: 2 * date.height };
    const fresh = await api.visionSaveJob({ ...job, id: "", name: "Dates", parts: [] });
    const taught = await api.visionTeach(fresh.id, { ...box, by: "text", text: "EXP 2027-03-18" });
    expect(taught.part.finder).toEqual({ kind: "text", format: "EXP 9999-99-99", minScore: 0.75 });
    expect(taught.found).toBe(2);
    expect((await rejection(api.visionTeach(fresh.id, { ...box, by: "text", text: "EXP 2027" }))).code).toBe("invalidArgument");
    // A format naming a character not taught is refused.
    const wrong = { ...taught.part, finder: { kind: "text" as const, format: "BBD 9999", minScore: 0.75 } };
    expect((await rejection(api.visionSaveJob({ ...fresh, parts: [wrong] }))).message).toContain("not taught");
    // Formats.
    expect(suggestFormat("LOT 4471-A")).toBe("LOT 9999-\\A");
    expect(formatNeeds("LOT 9999-\\A")).toEqual(["L", "O", "T", "-", "A"]);
    expect(formatFits("LOT 9999-A", "LOT 4471-B")).toBe(true);
    expect(formatFits("LOT 9999-A", "LOT 44Z1-B")).toBe(false);
  });

  it("makes the glossy and clear practice jobs, with their light, and keeps HDR for a camera", async () => {
    const before = (await api.visionState()).jobs.length;
    const glossy = await api.visionPractice(false, false, false, true);
    expect(glossy.name).toBe(GLOSSY_PRACTICE_JOB);
    expect(glossy.camera).toBe(SIM_SHINY_CAMERA);
    expect(glossy.light).toEqual({ glare: true, backlight: false });
    const state = await api.visionState();
    const clear = state.jobs.find((j) => j.name === CLEAR_PRACTICE_JOB)!;
    expect(clear.camera).toBe(SIM_CLEAR_CAMERA);
    expect(clear.light).toEqual({ glare: false, backlight: true });
    expect(state.cameras.map((c) => c.id)).toEqual(expect.arrayContaining([SIM_SHINY_CAMERA, SIM_CLEAR_CAMERA]));
    // The two jobs only: nothing else is left behind.
    expect(state.jobs.length - before).toBe(2);
    expect((await api.visionFrame(GLOSSY_PRACTICE_JOB, { image: false })).found.length).toBeGreaterThan(0);
    // Made again, the same jobs.
    expect((await api.visionPractice(false, false, false, true)).id).toBe(glossy.id);
    // HDR: kept for a practice camera on its own, refused for an industrial one without an exposure.
    const kept = await api.visionSetCameraSettings({ camera: SIM_SHINY_CAMERA, exposureUs: null, gain: null, hdr: true });
    expect(kept.cameraSettings.find((c) => c.camera === SIM_SHINY_CAMERA)?.hdr).toBe(true);
    const refused = await rejection(api.visionSetCameraSettings({ camera: MOCK_GIGE, exposureUs: null, gain: null, hdr: true }));
    expect(refused.code).toBe("invalidArgument");
  });

  it("makes the bin practice: parts on top, highest first, covered ones unclear, calibrated from touched points", async () => {
    const job = await api.visionPractice(false, false, false, false, true);
    expect(job.name).toBe(BIN_PRACTICE_JOB);
    expect(job.camera).toBe(SIM_BIN_CAMERA);
    expect(job.output.order).toBe("highest");
    expect(job.bin?.fit).not.toBeNull();
    const found = (await api.visionFrame(BIN_PRACTICE_JOB, { image: false })).found;
    const clear = found.filter((f) => !f.unclear);
    expect(clear.length).toBeGreaterThan(0);
    expect(found.filter((f) => f.unclear === "covered").length).toBeGreaterThan(0);
    // Highest first, each with its height.
    const heights = clear.map((f) => f.z!);
    expect(heights).toEqual([...heights].sort((a, b) => b - a));
    // A box leaning on another, steeper than the tool takes, is not given; level ones are.
    const steep = found.filter((f) => f.unclear === "tilted");
    expect(steep.map((f) => f.tilt)).toEqual([34]);
    expect(clear.every((f) => f.tilt === 0)).toBe(true);
    const anyTilt = await api.visionSaveJob({ ...job, bin: { ...job.bin!, maxTilt: null } });
    expect((await api.visionFrame(anyTilt.id, { image: false })).found.some((f) => f.tilt === 34 && !f.unclear)).toBe(true);
    const back = await api.visionSaveJob({ ...job, revision: anyTilt.revision });
    // A spot on the picture: where the depth camera sees it.
    const [, , depth] = await api.visionDepthPoint(job.id, [320, 240]);
    expect(depth).toBeGreaterThan(0);
    // Two points do not calibrate; a part drawn as a sample, or not found by its top, is refused.
    const two = await api.visionSaveJob({ ...back, bin: { ...job.bin!, points: job.bin!.points.slice(0, 2) } });
    expect(two.bin?.fit).toBeNull();
    expect((await rejection(api.visionTeach(job.id, { x: 10, y: 10, width: 40, height: 40 }))).code).toBe("invalidArgument");
    const plain = { ...job.parts[0], finder: { kind: "brightness" as const, brighter: true, threshold: 128 } };
    expect((await rejection(api.visionSaveJob({ ...job, parts: [plain] }))).code).toBe("invalidArgument");
    // Made again, the same job; a plain camera has no depth.
    expect((await api.visionPractice(false, false, false, false, true)).id).toBe(job.id);
    const flat = await api.visionPractice();
    expect((await rejection(api.visionDepthPoint(flat.id, [10, 10]))).code).toBe("invalidArgument");
  });

  it("sample pictures for trying a detector are numbered by job", async () => {
    await api.visionPractice();
    const made = await api.visionSaveJob({ ...blank("Phân loại màu"), detector: NEW_DETECTOR });
    expect(await api.visionSaveDetectorSample(made.id)).toBe("detectors/samples/phân-loại-màu-1.jpg");
    expect(await api.visionSaveDetectorSample(made.id)).toBe("detectors/samples/phân-loại-màu-2.jpg");
    const plain = await api.visionSaveJob(blank("Plain sample"));
    expect((await rejection(api.visionSaveDetectorSample(plain.id))).code).toBe("invalidArgument");
  });

  it("makes the wide table practice: a camera on the arm, and two cameras side by side", async () => {
    const arm = await api.visionPractice(false, false, false, false, false, false, true);
    expect(arm.name).toBe(ARM_PRACTICE_JOB);
    expect(arm.camera).toBe(SIM_ARM_CAMERA);
    const state = await api.visionState();
    const onArm = state.setups.find((s) => s.camera === SIM_ARM_CAMERA)?.calibration;
    expect(onArm?.onArm).toEqual([0, 0, -340]);
    expect(onArm?.fit).not.toBeNull();
    const wide = state.jobs.find((j) => j.name === WIDE_PRACTICE_JOB)!;
    expect(wide.camera).toBe(SIM_LEFT_CAMERA);
    expect(wide.moreCameras).toEqual([SIM_RIGHT_CAMERA]);
    expect(state.setups.some((s) => s.camera === SIM_RIGHT_CAMERA && s.calibration.fit)).toBe(true);
    // Each of its cameras can be looked at, and none that is not in the job.
    expect((await api.visionFrame(wide.id, { camera: SIM_RIGHT_CAMERA })).found.length).toBeGreaterThan(0);
    expect((await rejection(api.visionFrame(wide.id, { camera: SIM_ARM_CAMERA }))).message).toMatch(/does not use the camera/);
    // Each camera once, never the job's own; not on a belt.
    const same = await api.visionSaveJob({ ...wide, moreCameras: [SIM_LEFT_CAMERA, SIM_RIGHT_CAMERA, SIM_RIGHT_CAMERA, " "] });
    expect(same.moreCameras).toEqual([SIM_RIGHT_CAMERA]);
    const belt = await api.visionPractice(true);
    const refused = await rejection(api.visionSaveJob({ ...belt, moreCameras: [SIM_RIGHT_CAMERA] }));
    expect(refused.message).toMatch(/belt/);
  });

  it("sorts look-alike parts into kinds named on the picture, once trained", async () => {
    const job = await api.visionPractice(false, false, false, false, false, false, false, true);
    expect(job.name).toBe(KINDS_PRACTICE_JOB);
    expect(job.camera).toBe(SIM_KINDS_CAMERA);
    const kinds = job.parts[0].kinds!;
    expect(kinds.names).toEqual(["Blank", "Dimple", "Ring", "Dot", "Slot"]);
    expect(kinds.trained?.samples).toBe(24);
    const seen = await api.visionDetect(job.id);
    expect(seen.parts.length).toBeGreaterThan(0);
    expect(seen.parts.every((p) => typeof p.kind === "string" && kinds.names.includes(p.kind))).toBe(true);
    // An example named on the picture: training is asked again, and no kind is given till then.
    const frame = await api.visionFrame(job.id);
    const disc = frame.found.find((f) => f.part === job.parts[0].id && !f.unclear)!;
    const named = await api.visionAddKindExample(job.id, job.parts[0].id, "Odd", [disc.u, disc.v]);
    expect(named.parts[0].kinds?.names).toContain("Odd");
    expect(named.parts[0].kinds?.trained).toBeNull();
    expect((await api.visionDetect(job.id)).parts.every((p) => p.kind == null)).toBe(true);
    expect((await rejection(api.visionTrainKinds(job.id, job.parts[0].id))).message).toMatch(/Odd/);
    expect((await rejection(api.visionAddKindExample(job.id, job.parts[0].id, "Odd", [2, 2]))).message).toMatch(/click/);
    // Kinds renamed and removed with their examples; codes are not sorted.
    const renamed = await api.visionSaveJob({
      ...named,
      parts: named.parts.map((p, n) => (n === 0 ? { ...p, kinds: { ...p.kinds!, names: p.kinds!.names.filter((k) => k !== "Odd") } } : p)),
    });
    expect(renamed.parts[0].kinds?.samples.length).toBe(24);
    const trained = await api.visionTrainKinds(job.id, job.parts[0].id);
    expect(trained.parts[0].kinds?.trained?.samples).toBe(24);
    expect(await api.visionPracticeLayout()).toBeGreaterThan(2);
    const codes = await api.visionPractice(false, false, true);
    const refused = await rejection(
      api.visionSaveJob({ ...codes, parts: codes.parts.map((p) => ({ ...p, kinds: { names: ["A", "B"], samples: [], trained: null, minAgree: 0.66 } })) }),
    );
    expect(refused.message).toMatch(/not sorted into kinds/);
  });
});
