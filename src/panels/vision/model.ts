// What the Vision panel works out from a job, a camera's calibration and a picture. No React,
// no API calls: everything here is tested on its own. OWNER: ui-vision.
import type {
  Belt,
  Calibration,
  CalibrationFit,
  CalibrationPoint,
  CameraInfo,
  CameraSetup,
  FoundPart,
  TeachBox,
  VisionJob,
  VisionPart,
} from "../../api/types";

export type StepId = "image" | "parts" | "calibration" | "output" | "run";
// Calibration before parts: a part taught on a calibrated camera is measured in mm, so the
// same part far from a tilted camera, which looks smaller, is still found.
export const STEPS: StepId[] = ["image", "calibration", "parts", "output", "run"];
export type StepState = "done" | "todo" | "warn";

/** What a list may be called: programs read it as `#VisionLists.<name>`. */
export const LIST_NAME = /^[A-Za-z0-9_]+$/;

export type Quality = "good" | "fair" | "poor";

/** How far a calibration can be trusted: its worst error, check points included. */
export function fitQuality(fit: CalibrationFit): Quality {
  const worst = Math.max(fit.maxMm, fit.checkMaxMm ?? 0);
  if (worst <= 1) return "good";
  return worst <= 2.5 ? "fair" : "poor";
}

export function fitPointCount(calibration: Calibration | null | undefined): number {
  return calibration ? calibration.points.filter((p) => !p.check && !waitingMark(p)).length : 0;
}

/** How many more fit points a calibration needs before it gives robot positions. */
export function pointsNeeded(calibration: Calibration | null | undefined): number {
  return Math.max(0, 2 - fitPointCount(calibration));
}

/**
 * When the job's USB camera is not found (unplugged, or another camera plugged in in its
 * place): the USB cameras there are now, to take instead. `null` while the camera is there.
 */
export function standIns(camera: string | null | undefined, cameras: readonly CameraInfo[]): CameraInfo[] | null {
  const own = cameras.find((c) => c.id === camera);
  if (!own?.missing || own.kind !== "usb") return null;
  return cameras.filter((c) => c.kind === "usb" && !c.missing);
}

/** The camera's first calibration: parts are listed in its robot's coordinates. */
export function setupOf(job: VisionJob | null | undefined, setups: readonly CameraSetup[]): CameraSetup | undefined {
  return job?.camera ? setups.find((s) => s.camera === job.camera) : undefined;
}

/** Two calibrations of one camera are for the same robot (one without a robot stands for any). */
export function sameRobot(a: Calibration, b: Calibration): boolean {
  return !a.robot || !b.robot || a.robot.toLowerCase() === b.robot.toLowerCase();
}

/** The calibration of `camera` for `robot`, when it has one. */
export function calibrationFor(setups: readonly CameraSetup[], camera: string, robot: string | null): Calibration | undefined {
  const all = setups.filter((s) => s.camera === camera).map((s) => s.calibration);
  if (!robot) return all[0];
  return all.find((c) => c.robot?.toLowerCase() === robot.toLowerCase()) ?? all.find((c) => !c.robot);
}

/** `setups` with `saved` in place of the calibration it replaces (one per camera and robot). */
export function replaceSetup(setups: readonly CameraSetup[], camera: string, saved: Calibration): CameraSetup[] {
  const same = (s: CameraSetup) => s.camera === camera && sameRobot(s.calibration, saved);
  const at = setups.findIndex(same);
  const rest = setups.filter((s) => !same(s));
  if (saved.points.length === 0 && saved.board === null) return rest;
  const setup = { camera, calibration: saved };
  return at < 0 ? [...rest, setup] : [...rest.slice(0, at), setup, ...rest.slice(at)];
}

/** Marks clicked on a picture of the belt, not touched by the robot yet. */
export const waitingMark = (p: CalibrationPoint) => p.beltImage != null && p.beltRobot == null;

/**
 * The state of the five steps. `pictureFailed` is true while the camera gives no picture.
 * "Run" is done when a program can use the job: a doubtful calibration only warns.
 */
export function stepStates(
  job: VisionJob,
  setup: CameraSetup | undefined,
  pictureFailed: boolean,
): Record<StepId, StepState> {
  const image: StepState = !job.camera ? "todo" : pictureFailed ? "warn" : "done";
  const parts: StepState = job.parts.some((p) => p.enabled) ? "done" : "todo";
  const fit = setup?.calibration.fit ?? null;
  const calibration: StepState = !fit ? "todo" : fitQuality(fit) === "poor" ? "warn" : "done";
  const output: StepState = LIST_NAME.test(job.output.list) ? "done" : "warn";
  const usable = image === "done" && parts === "done" && fit !== null && output === "done";
  const run: StepState = !usable ? "todo" : calibration === "warn" ? "warn" : "done";
  return { image, parts, calibration, output, run };
}

/** The first step that still needs work: where the panel opens a job. */
export function firstOpenStep(states: Record<StepId, StepState>): StepId {
  return STEPS.find((step) => states[step] !== "done") ?? "run";
}

export interface Size {
  width: number;
  height: number;
}

/** A point of the shown picture, in frame pixels (kept inside the frame). */
export function toFramePoint(
  clientX: number,
  clientY: number,
  rect: { left: number; top: number; width: number; height: number },
  frame: Size,
): [number, number] {
  if (!(rect.width > 0 && rect.height > 0)) return [0, 0];
  const u = ((clientX - rect.left) / rect.width) * frame.width;
  const v = ((clientY - rect.top) / rect.height) * frame.height;
  return [Math.min(frame.width, Math.max(0, u)), Math.min(frame.height, Math.max(0, v))];
}

/** The box two corners span, whichever way it was dragged. */
export function boxOf(a: [number, number], b: [number, number]): TeachBox {
  return {
    x: Math.round(Math.min(a[0], b[0])),
    y: Math.round(Math.min(a[1], b[1])),
    width: Math.round(Math.abs(a[0] - b[0])),
    height: Math.round(Math.abs(a[1] - b[1])),
  };
}

/** A drag shorter than this (frame pixels) is a click, not a box. */
export const MIN_BOX = 8;

export const isBox = (box: TeachBox) => box.width >= MIN_BOX && box.height >= MIN_BOX;

/** "Job 1", "Job 2", …: a name no job has yet. */
export function freeJobName(base: string, jobs: readonly VisionJob[]): string {
  const used = new Set(jobs.map((j) => j.name.trim().toLowerCase()));
  for (let n = 1; ; n++) {
    const name = `${base} ${n}`;
    if (!used.has(name.toLowerCase())) return name;
  }
}

export function emptyJob(name: string): VisionJob {
  return {
    id: "",
    name,
    camera: null,
    imageSize: null,
    region: null,
    parts: [],
    output: { list: "Parts", order: "nearestRobot", maxParts: null },
    belt: null,
  };
}

export function emptyCalibration(): Calibration {
  return { points: [], mirrored: false, robot: null, imageSize: null, board: null, fit: null, updatedMs: null };
}

/**
 * Millimetres per pixel of the picture a job was taught on, or null before calibration.
 * The calibration may have been made on a picture of another size.
 */
export function jobScale(job: VisionJob, calibration: Calibration | null | undefined): number | null {
  const fit = calibration?.fit;
  if (!fit) return null;
  const taught = job.imageSize?.[0];
  const calibrated = calibration?.imageSize?.[0];
  return taught && calibrated ? (fit.mmPerPx * calibrated) / taught : fit.mmPerPx;
}

/**
 * A part's short and long side as the core compares them: as measured on the table when it
 * was taught on a calibrated camera; in mm through the camera's scale (near enough to show)
 * when the core can measure it where it was taught; else in pixels.
 */
export function partSize(part: VisionPart, scale: number | null): { width: number; length: number; unit: "mm" | "px" } {
  if (part.sizeMm) {
    const [w, l] = part.sizeMm;
    return { width: Math.round(w * 10) / 10, length: Math.round(l * 10) / 10, unit: "mm" };
  }
  if (scale === null || !part.taughtAt) return { width: Math.round(part.width), length: Math.round(part.length), unit: "px" };
  const mm = (px: number) => Math.round(px * scale * 10) / 10;
  return { width: mm(part.width), length: mm(part.length), unit: "mm" };
}

/**
 * True when the camera is calibrated but the part is still compared in pixels: it was taught
 * before the app kept where, so its size cannot be measured in mm. Teaching it again fixes it.
 */
export function needsTeachingAgain(part: VisionPart, scale: number | null): boolean {
  return scale !== null && !part.sizeMm && !part.taughtAt;
}

/**
 * `part` taught again from `proposal`: the new size, where it was taught and the usual
 * tolerance; its number (programs use it), name, colour, shape and colour tuning are kept.
 */
export function reteach(part: VisionPart, proposal: VisionPart): VisionPart {
  return {
    ...part,
    width: proposal.width,
    length: proposal.length,
    sizeMm: proposal.sizeMm,
    taughtAt: proposal.taughtAt ?? null,
    tolerance: proposal.tolerance,
  };
}

/** How many clear parts of each kind a picture shows, and how many unclear blobs. */
export function countFound(found: readonly FoundPart[]): { byPart: Map<number, number>; clear: number; unclear: number } {
  const byPart = new Map<number, number>();
  let unclear = 0;
  for (const f of found) {
    if (f.unclear) unclear++;
    else byPart.set(f.part, (byPart.get(f.part) ?? 0) + 1);
  }
  return { byPart, clear: found.length - unclear, unclear };
}

/** The line a program writes to use a job. */
export function detectLine(job: VisionJob): string {
  return `detect("${job.name}", "${job.output.list}")`;
}

/** True when a belt carries the parts at all. */
export const beltMoves = (belt: Belt | null | undefined): belt is Belt =>
  !!belt && Math.hypot(belt.velocity[0], belt.velocity[1]) > 0;

/**
 * The robot axis a belt carries the parts along (the larger part of its velocity), which way,
 * and a pick window on it: from where a part is waited for, to where it is too late. The
 * window is a starting point the user changes for their cell.
 */
export function beltWindow(belt: Belt): { axis: "X" | "Y"; from: number; to: number } {
  const [vx, vy] = belt.velocity;
  const alongX = Math.abs(vx) >= Math.abs(vy);
  const sign = (alongX ? vx : vy) < 0 ? -1 : 1;
  return { axis: alongX ? "X" : "Y", from: -60 * sign, to: 40 * sign };
}

/** The lines that read the first part of a job's list (and follow it, on a belt). */
export function usageLines(job: VisionJob): string[] {
  const list = job.output.list;
  if (beltMoves(job.belt)) {
    const w = beltWindow(job.belt);
    return [
      detectLine(job),
      `readDetection("${list}", 0, "P")`,
      `waitForPart("P", "${w.axis}", ${w.from}, ${w.to})`,
      "SYNC #VisionItems.P.Belt AT #VisionItems.P.Time",
      "G01 X[#VisionItems.P.X] Y[#VisionItems.P.Y]",
      "SYNC OFF",
    ];
  }
  return [
    detectLine(job),
    `#Count = #VisionLists.${list}.Count`,
    `readDetection("${list}", 0, "P")`,
    "G01 X[#VisionItems.P.X] Y[#VisionItems.P.Y]",
  ];
}

/** The four corners of a found part's box, as an SVG `points` value in frame pixels. */
export function outline(found: FoundPart): string {
  // On screen v grows downwards, the angle is counter-clockwise.
  const a = ((found.angle ?? 0) * Math.PI) / 180;
  const [c, s] = [Math.cos(a), -Math.sin(a)];
  const [hl, hw] = [found.length / 2, found.width / 2];
  return (
    [
      [hl, hw],
      [-hl, hw],
      [-hl, -hw],
      [hl, -hw],
    ] as const
  )
    .map(([x, y]) => `${(found.u + x * c - y * s).toFixed(1)},${(found.v + x * s + y * c).toFixed(1)}`)
    .join(" ");
}

/** True when a found part is drawn as a circle: round parts have no direction. */
export const isRound = (found: FoundPart) => found.angle === null;
