// What the Vision panel works out from a job, a camera's calibration and a picture. No React,
// no API calls: everything here is tested on its own. OWNER: ui-vision.
import { cameraOf } from "../../api/cameras";
import type {
  Belt,
  BinPick,
  Calibration,
  CalibrationFit,
  CalibrationPoint,
  CameraInfo,
  CameraSetup,
  Detector,
  DetectorStart,
  ExternalDetectorInfo,
  ExternalState,
  FoundPart,
  IgnoredObject,
  ShapeModel,
  TeachBox,
  CodeKind,
  Unclear,
  VisionJob,
  VisionPart,
} from "../../api/types";
import { turnMatrix } from "../../api/armPose";
import { hasChecks } from "./checks";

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
  setups: readonly CameraSetup[],
  pictureFailed: boolean,
): Record<StepId, StepState> {
  const image: StepState = !job.camera ? "todo" : pictureFailed ? "warn" : "done";
  const parts: StepState = job.parts.some((p) => p.enabled) ? "done" : "todo";
  // A bin job's depth camera is calibrated in the job itself (more than 2 mm off on average is poor).
  const binFit = job.bin ? job.bin.fit : null;
  const cameraFit = job.bin ? null : (setupOf(job, setups)?.calibration.fit ?? null);
  // Every camera of the job gives places: a program is refused while one has no calibration.
  const others = !uncalibrated(job, setups).some((id) => id !== job.camera);
  const fit = binFit ?? cameraFit;
  const poor = binFit ? binFit.rmsMm > 2 : cameraFit ? fitQuality(cameraFit) === "poor" : false;
  const calibration: StepState = !fit || !others ? "todo" : poor ? "warn" : "done";
  // A list name alone is not a finished step: it is ticked once there are parts to give out.
  const output: StepState = !LIST_NAME.test(job.output.list) ? "warn" : parts === "done" ? "done" : "todo";
  const usable = image === "done" && parts === "done" && calibration !== "todo" && output === "done";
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
  return scale !== null && !["external", "code", "text"].includes(part.finder.kind) && !part.sizeMm && !part.taughtAt;
}

/** Every kind of code, in the order the app lists them. */
export const CODE_KINDS: CodeKind[] = ["qr", "dataMatrix", "code128", "ean13", "upcA", "code39"];

/** A new part of `job` that reads printed codes of every kind. */
export function codeReader(job: VisionJob): VisionPart {
  const id = Math.max(0, ...job.parts.map((p) => p.id)) + 1;
  const taken = new Set(job.parts.map((p) => p.name.toLowerCase()));
  let name = "Codes";
  for (let n = 2; taken.has(name.toLowerCase()); n++) name = `Codes ${n}`;
  return {
    id,
    name,
    color: PART_COLORS[(id - 1) % PART_COLORS.length],
    finder: { kind: "code", kinds: [...CODE_KINDS] },
    shape: "any",
    width: 0,
    length: 0,
    tolerance: 0.25,
    sizeMm: null,
    enabled: true,
  };
}

/** One place of a text format: what may stand there. */
type Slot = { kind: "digit" } | { kind: "letter" } | { kind: "any" } | { kind: "is"; ch: string };

/** A text format's places, spaces left out (a space only says where the gaps are). */
function slotsOf(format: string): Slot[] {
  const slots: Slot[] = [];
  const chars = [...format];
  for (let i = 0; i < chars.length; i++) {
    const c = chars[i];
    if (c === " ") continue;
    if (c === "\\" && i + 1 < chars.length) slots.push({ kind: "is", ch: chars[++i] });
    else if (c === "9") slots.push({ kind: "digit" });
    else if (c === "A") slots.push({ kind: "letter" });
    else if (c === "*") slots.push({ kind: "any" });
    else slots.push({ kind: "is", ch: c });
  }
  return slots;
}

/** The format a sample's text suggests: each digit a `9`, the format's own signs written `\A`. */
export function suggestFormat(text: string): string {
  return [...text.trim()].map((c) => (/[0-9]/.test(c) ? "9" : "A*\\".includes(c) ? `\\${c}` : c)).join("");
}

/** The characters a format names itself: each must be taught. */
export function formatNeeds(format: string): string[] {
  const out: string[] = [];
  for (const slot of slotsOf(format)) if (slot.kind === "is" && !out.includes(slot.ch)) out.push(slot.ch);
  return out;
}

/** Whether `text` reads in `format` (any text when the format is empty). */
export function formatFits(format: string, text: string): boolean {
  const slots = slotsOf(format);
  const chars = [...text].filter((c) => c !== " ");
  if (!slots.length) return chars.length > 0;
  return (
    slots.length === chars.length &&
    slots.every((slot, i) => {
      const c = chars[i];
      return slot.kind === "digit" ? /[0-9]/.test(c) : slot.kind === "letter" ? /[A-Z]/i.test(c) : slot.kind === "any" ? true : c === slot.ch;
    })
  );
}

/** The characters a text part knows, in the order taught. */
export const knownChars = (part: VisionPart): string[] => [...new Set((part.font?.glyphs ?? []).map((g) => g.ch))];

/**
 * `part` taught again from `proposal`: the new size, where it was taught and the usual
 * tolerance; its number (programs use it), name, colour, shape and colour tuning are kept.
 * Taught by its shape, the outline is new too, and how closely it must match is kept.
 * Checks drawn on the old sample go with it (they would land elsewhere on the new one); a
 * width or a length stays while the part is still found by its look.
 */
export function reteach(part: VisionPart, proposal: VisionPart): VisionPart {
  const bySize = (part.checks ?? []).filter((c) => c.kind.type === "width" || c.kind.type === "length");
  const sized = {
    ...part,
    ...(part.checks ? { checks: proposal.finder.kind === "shape" ? [] : bySize } : {}),
    width: proposal.width,
    length: proposal.length,
    sizeMm: proposal.sizeMm,
    taughtAt: proposal.taughtAt ?? null,
    tolerance: proposal.tolerance,
  };
  if (proposal.finder.kind === "shape") {
    const finder = part.finder.kind === "shape" ? part.finder : proposal.finder;
    return { ...sized, finder, shape: proposal.shape, model: proposal.model ?? null };
  }
  // Taught by its look after its shape: the look the proposal measured.
  if (part.finder.kind === "shape") return { ...sized, finder: proposal.finder, shape: proposal.shape, model: null };
  return sized;
}

// ── the pick point of a part found by its shape ──

type Xy = [number, number];

/** The middle of a found part's box: it may be picked elsewhere. */
export const middleOf = (found: FoundPart): Xy => found.boxCentre ?? [found.u, found.v];

/** How far a part found by its shape is turned from its sample, degrees counter-clockwise on screen. */
export const turnOf = (model: ShapeModel, found: FoundPart): number => (found.angle ?? model.angle) - model.angle;

/**
 * The pick point on a part's sample (sample pixels) for a click at `click` on a part of its
 * kind lying with the middle of its box at `middle`, turned `turn` degrees from the sample
 * (frame pixels; `zoom`: frame pixels per pixel of the job's image). Null when the click is
 * outside the box the sample was taught in.
 */
export function pickOnSample(model: ShapeModel, click: Xy, middle: Xy, turn: number, zoom: number): Xy | null {
  const k = model.pixel * zoom;
  if (!(k > 0)) return null;
  const a = (turn * Math.PI) / 180;
  const [c, s] = [Math.cos(a), Math.sin(a)];
  const [fx, fy] = [click[0] - middle[0], click[1] - middle[1]];
  // Back from the picture to the sample: the turn the core lays the sample's points with, undone.
  const x = model.centre[0] + (fx * c - fy * s) / k;
  const y = model.centre[1] + (fx * s + fy * c) / k;
  const { area } = model;
  const inside = x >= area.x - 0.5 && y >= area.y - 0.5 && x < area.x + area.width - 0.5 && y < area.y + area.height - 0.5;
  return inside ? [Math.round(x * 10) / 10, Math.round(y * 10) / 10] : null;
}

/**
 * Where a sample's pick point lies on the picture (frame pixels) for a part lying with the
 * middle of its box at `middle`, turned `turn` degrees. Null: it is picked at the middle (a
 * round part always is).
 */
export function pickOnFrame(model: ShapeModel, middle: Xy, turn: number, zoom: number): Xy | null {
  if (!model.pick || model.turns === 0) return null;
  const k = model.pixel * zoom;
  const [dx, dy] = [(model.pick[0] - model.centre[0]) * k, (model.pick[1] - model.centre[1]) * k];
  const a = (turn * Math.PI) / 180;
  const [c, s] = [Math.cos(a), Math.sin(a)];
  return [middle[0] + dx * c + dy * s, middle[1] - dx * s + dy * c];
}

/** The clear part of kind `part` whose box a click at `click` (frame pixels) is on or nearest to; null when none is near. */
export function partAt(found: readonly FoundPart[], part: number, click: Xy): FoundPart | null {
  let best: FoundPart | null = null;
  let bestDistance = Infinity;
  for (const f of found) {
    if (f.part !== part || f.unclear) continue;
    const [u, v] = middleOf(f);
    const distance = Math.hypot(click[0] - u, click[1] - v);
    if (distance <= Math.hypot(f.length, f.width) / 2 && distance < bestDistance) {
      best = f;
      bestDistance = distance;
    }
  }
  return best;
}

/** Any part, unclear ones too, whose box a click at `click` (frame pixels) is on or nearest to; null when none is near. */
export function anyPartAt(found: readonly FoundPart[], click: Xy): FoundPart | null {
  const near = found
    .map((f) => ({ f, d: Math.hypot(click[0] - middleOf(f)[0], click[1] - middleOf(f)[1]) }))
    .filter(({ f, d }) => d <= Math.max(Math.hypot(f.length, f.width) / 2, 8))
    .sort((a, b) => a.d - b.d);
  return near[0]?.f ?? null;
}

export interface FoundCounts {
  byPart: Map<number, number>;
  clear: number;
  unclear: number;
  /** Clear parts whose checks passed and failed; both 0 when nothing is checked. */
  passed: number;
  failed: number;
  /** How many of the unclear ones there are for each reason. */
  why: Map<Unclear, number>;
}

/** How many clear parts of each kind a picture shows, how many unclear blobs and why, and what the checks said. */
export function countFound(found: readonly FoundPart[]): FoundCounts {
  const counts: FoundCounts = { byPart: new Map(), clear: 0, unclear: 0, passed: 0, failed: 0, why: new Map() };
  for (const f of found) {
    if (f.unclear) {
      counts.unclear++;
      counts.why.set(f.unclear, (counts.why.get(f.unclear) ?? 0) + 1);
      continue;
    }
    counts.clear++;
    counts.byPart.set(f.part, (counts.byPart.get(f.part) ?? 0) + 1);
    if (f.pass != null) counts[f.pass ? "passed" : "failed"]++;
  }
  return counts;
}

/**
 * The number each part of a picture has in a list made just before, by its place in `found`:
 * the listed part of its kind that lies where it lies (robot mm). For parts that stay put.
 */
export function listNumbers(found: readonly FoundPart[], listed: readonly FoundPart[]): Map<number, number> {
  const numbers = new Map<number, number>();
  const taken = new Set<number>();
  found.forEach((f, at) => {
    if (f.unclear || f.x === null || f.y === null) return;
    const reach = Math.max(1, Math.min(f.widthMm ?? 0, f.lengthMm ?? 0) / 4);
    let [best, bestDistance] = [-1, Infinity];
    listed.forEach((l, i) => {
      if (taken.has(i) || l.part !== f.part || l.x === null || l.y === null) return;
      const d = Math.hypot(l.x - f.x!, l.y - f.y!);
      if (d <= reach && d < bestDistance) [best, bestDistance] = [i, d];
    });
    if (best < 0) return;
    taken.add(best);
    numbers.set(at, best);
  });
  return numbers;
}

/** The cameras of a job, its own first. */
export const camerasOf = (job: VisionJob): string[] => (job.camera ? [job.camera, ...(job.moreCameras ?? [])] : []);

/** The cameras of a job that give no robot positions yet. A bin's depth camera is calibrated in the job. */
export const uncalibrated = (job: VisionJob, setups: readonly CameraSetup[]): string[] =>
  job.bin ? [] : camerasOf(job).filter((id) => !setups.some((s) => s.camera === id && s.calibration.fit));

/** The line a program writes to use a job. */
export function detectLine(job: VisionJob): string {
  return `detect("${job.name}", "${job.output.list}")`;
}

/** True when a belt carries the parts at all. */
export const beltMoves = (belt: Belt | null | undefined): belt is Belt =>
  !!belt && Math.hypot(belt.velocity[0], belt.velocity[1]) > 0;

/**
 * Another job on a moving belt whose belt is set otherwise than this one's, and how: when both
 * watch one belt, a part is known as one only if both follow it alike.
 */
export function otherBelt(job: VisionJob, jobs: VisionJob[]): VisionJob | null {
  const { belt } = job;
  if (!beltMoves(belt)) return null;
  const follow = (b: Belt) => (b.encoder ? `enc:${b.encoder}` : b.conveyor ? `conv:${b.conveyor}` : "");
  const same = (b: Belt) =>
    follow(b) === follow(belt) &&
    (follow(b) ? b.encoderScale === belt.encoderScale : Math.abs(Math.hypot(...b.velocity) - Math.hypot(...belt.velocity)) < 0.05);
  return jobs.find((j) => j.id !== job.id && j.camera && beltMoves(j.belt) && !same(j.belt)) ?? null;
}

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

const indent = (lines: readonly string[]) => lines.map((l) => `    ${l}`);
/** Lines that use the part read: left out when the picture had none, or the program would stop there. */
const whenFound = (lines: readonly string[]) => ["IF #VisionItems.P.Found == 1", ...indent(lines), "ENDIF"];

/** The lines that read the first part of a job's list (and follow it, on a belt). */
export function usageLines(job: VisionJob): string[] {
  const list = job.output.list;
  if (beltMoves(job.belt)) {
    const w = beltWindow(job.belt);
    const follow = [
      `waitForPart("P", "${w.axis}", ${w.from}, ${w.to})`,
      "SYNC #VisionItems.P.Belt AT #VisionItems.P.Time",
      "G01 X[#VisionItems.P.X] Y[#VisionItems.P.Y]",
      "SYNC OFF",
    ];
    return [
      detectLine(job),
      `readDetection("${list}", 0, "P")`,
      ...whenFound(hasChecks(job.parts) ? ['logPart("P")', "IF #VisionItems.P.Pass == 1", ...indent(follow), "ENDIF"] : follow),
    ];
  }
  const lines = [detectLine(job), `#Count = #VisionLists.${list}.Count`, `readDetection("${list}", 0, "P")`];
  // From a bin: the highest part first, down onto its top from above the walls.
  if (job.bin)
    return [
      detectLine(job),
      `readDetection("${list}", 0, "P")`,
      ...whenFound(["G01 X[#VisionItems.P.X] Y[#VisionItems.P.Y]", "G01 Z[#VisionItems.P.Z + 20]", "G01 Z[#VisionItems.P.Z]"]),
    ];
  // A job that checks its parts picks the good ones; a failed one says which check failed.
  // Each part is written down in the run's journal (its result, values and code).
  if (hasChecks(job.parts))
    return [...lines, ...whenFound(["logPart(\"P\")", "IF #VisionItems.P.Pass == 1", "    G01 X[#VisionItems.P.X] Y[#VisionItems.P.Y]", "ELSE", "    #Why = #VisionItems.P.Failed", "ENDIF"])];
  // A job that reads codes hands each one's text to the program.
  if (readsCodes(job.parts)) return [...lines, ...whenFound(["logPart(\"P\")", "#Label = #VisionItems.P.Text", "G01 X[#VisionItems.P.X] Y[#VisionItems.P.Y]"])];
  return [...lines, ...whenFound(["G01 X[#VisionItems.P.X] Y[#VisionItems.P.Y]"])];
}

/** Whether `camera` is a depth camera: the practice bin, a depth picture file, a 3D camera's program. */
export const isDepthCamera = (camera: string | null | undefined) =>
  !!camera && cameraOf(camera).depth;

/** A new bin, as the core fills one in: 300 × 200 mm around the robot's centre. */
export const defaultBin = (): BinPick => ({
  x: 0,
  y: 0,
  width: 200,
  length: 300,
  angle: 0,
  floorZ: -400,
  topZ: -340,
  toolRadius: 8,
  clearance: 3,
  step: 5,
  maxTilt: null,
  lens: null,
  points: [],
  fit: null,
});

/** A part found on top of a pile, by the size of its top (mm). */
export const topPart = (id: number, name: string, color: string): VisionPart => ({
  id,
  name,
  color,
  finder: { kind: "top" },
  shape: "any",
  width: 25,
  length: 40,
  tolerance: 0.2,
  sizeMm: [25, 40],
  enabled: true,
});

/** The job with `camera`: a depth camera makes it a bin job (parts on top of a pile), another camera a plain one. */
export function withCamera(job: VisionJob, camera: string | null): VisionJob {
  const next = { ...job, camera, region: null };
  if (isDepthCamera(camera)) {
    const parts = job.parts.filter((p) => p.finder.kind === "top");
    return { ...next, bin: job.bin ?? defaultBin(), detector: null, belt: null, parts, output: { ...job.output, order: job.bin ? job.output.order : "highest" } };
  }
  if (!job.bin) return next;
  return { ...next, bin: null, parts: job.parts.filter((p) => p.finder.kind !== "top"), output: { ...job.output, order: job.output.order === "highest" ? "nearestRobot" : job.output.order } };
}

/** Whether `camera` has an input line to take pictures on a trigger (the practice belt has a simulated sensor). */
export const hasTriggerLine = (camera: string | null | undefined) =>
  !!camera && (cameraOf(camera).kind === "industrial" || camera === "sim:belt");

/** Whether a part of `parts` reads printed codes or printed text: each part found has a text. */
export const readsCodes = (parts: readonly VisionPart[]) => parts.some((p) => p.enabled && (p.finder.kind === "code" || p.finder.kind === "text"));

/** A box on the picture, frame pixels: a found part or an object the detector reported. */
export type PictureBox = Pick<FoundPart, "u" | "v" | "width" | "length" | "angle">;

/** The four corners of a found part's box, as an SVG `points` value in frame pixels. */
export function outline(found: PictureBox): string {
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

/** Half the height a part takes on the picture, turned as it lies: from its middle to its top. */
export function halfHeight(found: PictureBox): number {
  if (found.angle === null) return found.length / 2;
  const a = (found.angle * Math.PI) / 180;
  return (Math.abs(Math.sin(a)) * found.length + Math.abs(Math.cos(a)) * found.width) / 2;
}

/** True when a found part is drawn as a circle: round parts have no direction. */
export const isRound = (found: PictureBox) => found.angle === null;

// ── external detector ──

/** What a job gets when it switches to an external detector. */
export const NEW_DETECTOR: Detector = { kind: "external", timeoutMs: 2000, minConfidence: 0.5, maxImageWidth: null, url: null, start: null };

/** Outline colours of new parts, the core's own when it teaches one. */
export const PART_COLORS = ["#22c55e", "#3b82f6", "#f59e0b", "#ec4899", "#14b8a6", "#a855f7"];

/** What the app knows of `job`'s detector. */
export function detectorFor(job: VisionJob, external: ExternalState | null | undefined): ExternalDetectorInfo | null {
  return external?.detectors.find((d) => d.job === job.id) ?? null;
}

/** One object type of the detector, as the Parts step lists it. */
export interface DetectorType {
  type: number;
  label: string | null;
  /** The part that takes it, if any. */
  part: VisionPart | null;
  /** How many the current picture shows (found or left out). */
  seen: number;
}

/**
 * Every type the job knows of: those the detector listed or reported, those on the current
 * picture, and those parts already take. Sorted by type.
 */
export function detectorTypes(
  job: VisionJob,
  info: ExternalDetectorInfo | null,
  found: readonly FoundPart[],
  ignored: readonly IgnoredObject[],
): DetectorType[] {
  const rows = new Map<number, DetectorType>();
  const row = (type: number): DetectorType => {
    let r = rows.get(type);
    if (!r) {
      r = { type, label: null, part: null, seen: 0 };
      rows.set(type, r);
    }
    return r;
  };
  for (const c of info?.classes ?? []) row(c.type).label ??= c.label;
  for (const o of ignored) {
    const r = row(o.type);
    r.label ??= o.label;
    r.seen++;
  }
  for (const part of job.parts) {
    if (part.finder.kind !== "external") continue;
    const r = row(part.finder.type);
    // An enabled part wins over a switched-off one with the same type.
    if (!r.part || (!r.part.enabled && part.enabled)) r.part = part;
    r.seen += found.filter((f) => f.part === part.id).length;
  }
  return [...rows.values()].sort((a, b) => a.type - b.type);
}

/** A new part for type `type` of the detector: its label as name, a colour, the next number. */
export function partForType(job: VisionJob, type: number, label: string | null): VisionPart {
  const id = Math.max(0, ...job.parts.map((p) => p.id)) + 1;
  return {
    id,
    name: label?.trim() || `Type ${type}`,
    color: PART_COLORS[(id - 1) % PART_COLORS.length],
    finder: { kind: "external", type },
    shape: "any",
    width: 0,
    length: 0,
    tolerance: 0.3,
    sizeMm: null,
    taughtAt: null,
    enabled: true,
  };
}

/** `job` switched to `detector` (or back to the app's own search): its parts go. */
export function withDetector(job: VisionJob, detector: Detector | null): VisionJob {
  return { ...job, detector, parts: [] };
}

// ── the detector the app starts ──

/** What a new start command looks like: the sample YOLO detector, in `detectors/`. */
export const NEW_START: DetectorStart = {
  command: "python",
  args: ["yolov8_detect.py", "--model", "best.pt", "--port", "{port}"],
  folder: "detectors",
  env: {},
};

/** Arguments typed on one line, as a shell splits them: spaces separate, quotes keep together. */
export function splitArgs(text: string): string[] {
  const args: string[] = [];
  let current = "";
  let quote: '"' | "'" | null = null;
  let started = false;
  for (const ch of text) {
    if (quote) {
      if (ch === quote) quote = null;
      else current += ch;
    } else if (ch === '"' || ch === "'") {
      quote = ch;
      started = true;
    } else if (/\s/.test(ch)) {
      if (started) args.push(current);
      current = "";
      started = false;
    } else {
      current += ch;
      started = true;
    }
  }
  if (started) args.push(current);
  return args;
}

/** The other way: one line, an argument with spaces (or none at all) in quotes. */
export function joinArgs(args: readonly string[]): string {
  return args.map((a) => (a === "" || /\s/.test(a) ? (a.includes('"') ? `'${a}'` : `"${a}"`) : a)).join(" ");
}

/** `NAME=value` lines; blank lines and lines without `=` are left out. */
export function parseEnv(text: string): Record<string, string> {
  const env: Record<string, string> = {};
  for (const line of text.split(/\r?\n/)) {
    const at = line.indexOf("=");
    const name = line.slice(0, Math.max(at, 0)).trim();
    if (at > 0 && name) env[name] = line.slice(at + 1).trim();
  }
  return env;
}

export function envText(env: Record<string, string> | undefined): string {
  return Object.entries(env ?? {})
    .map(([k, v]) => `${k}=${v}`)
    .join("\n");
}

/** A folder picked anywhere, written relative to the project when it is inside it. */
export function folderInProject(picked: string, project: string | null | undefined): string {
  if (!project) return picked;
  const norm = (p: string) => p.replace(/\\/g, "/").replace(/\/+$/, "");
  const [inside, root] = [norm(picked), norm(project)];
  if (inside === root) return "";
  const same = /^[a-z]:/i.test(root) ? inside.toLowerCase().startsWith(`${root.toLowerCase()}/`) : inside.startsWith(`${root}/`);
  return same ? inside.slice(root.length + 1) : picked;
}

/** The job with `start` as the command of its detector (`null`: the operator starts it). */
export function withStart(job: VisionJob, start: DetectorStart | null): VisionJob {
  if (!job.detector) return job;
  return { ...job, detector: { ...job.detector, start } };
}

/**
 * Whether an arm's tool points straight down, so that the X Y it reports (the flange's) are
 * the tip's too. Within 2°. A robot that is not an arm (no joint angles) always does.
 */
export function toolPointsDown(position: { w?: number | null; u?: number | null } | null | undefined, arm: boolean): boolean {
  if (!arm || !position) return true;
  // The tool's axis is the turned Z axis: its height is the turn's bottom right corner.
  const height = turnMatrix([position.w ?? 0, position.u ?? 0, 0])[2][2];
  return height <= -Math.cos((2 * Math.PI) / 180);
}
