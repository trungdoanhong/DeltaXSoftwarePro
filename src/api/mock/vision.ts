// Mock backend slice: Vision. One practice camera (the table of ./vision/scene.ts), jobs and
// calibrations kept per project in memory. Parts are "found" from what the mock drew, with
// the same rules the core applies to pixels: the finder must accept the part's colour, the
// size must fit within the tolerance, parts that touch are unclear. OWNER: ui-vision.

import { atTheComputer } from "./access";
import { homeMock } from "./vision/home";
import type {
  Calibration,
  CodeKind,
  CameraInfo,
  FolderPlace,
  CheckResult,
  CheckUnit,
  CameraSettings,
  CameraSetup,
  PracticeLayout,
  PracticePart,
  DepthPoint,
  Detection,
  DetectorRun,
  DetectorStart,
  ExternalState,
  Finder,
  FoundPart,
  IgnoredObject,
  ShapeModel,
  TeachBox,
  TeachProposal,
  CellLayout,
  TrackedList,
  TrackedObject,
  Unclear,
  VisionJob,
  VisionPart,
  VisionRegion,
} from "../types";
import * as THREE from "three";
import { GLTFLoader } from "three/addons/loaders/GLTFLoader.js";
import { cameraOf as readCamera } from "../cameras";
import { db, delay, emit, fail, now, type VisionApi } from "./state";
import { defaultBin, formatFits, formatNeeds, isDepthCamera, knownChars, suggestFormat, topPart } from "../../panels/vision/model";
import { applyPlane, cellLayoutOf, degreesOf, planeBetween, planeThroughCameras, turnPlane, USUAL_REACH, type Plane } from "./vision/cellLayout";
import { applyMatrix, boardCalibration, solved } from "./vision/calib";
import {
  angleOnScreen,
  boardCorners,
  PRACTICE_BOARD,
  renderBoard,
  BELT_VELOCITY,
  beltItems,
  beltPicture, pouchItems,
  CODE_LABELS,
  renderCodes,
  renderTexts,
  TEXT_LABELS,
  textLineOnScreen,
  renderItems,
  renderScene,
  sampleOf,
  SCENE,
  SCRATCH,
  SCENE_ITEMS,
  sizePx,
  toPixel,
  type SceneItem,
} from "./vision/scene";

import { clearBatch, currentBatch, practiceWorld } from "./vision/feeder";

export const SIM_CAMERA = "sim";
export const SIM_BELT_CAMERA = "sim:belt";
export const SIM_CODES_CAMERA = "sim:codes";
export const SIM_TEXT_CAMERA = "sim:text";
/** The core's glossy and clear practice cameras; the mock draws its practice table on both. */
export const SIM_SHINY_CAMERA = "sim:shiny";
export const SIM_CLEAR_CAMERA = "sim:clear";
/** The core's practice depth camera over a bin: the mock draws its boxes from above. */
export const SIM_BIN_CAMERA = "sim:bin";
/** The core's camera on the arm and two cameras side by side over a wide table; the mock draws its practice table on each. */
export const SIM_ARM_CAMERA = "sim:arm";
export const SIM_LEFT_CAMERA = "sim:left";
export const SIM_RIGHT_CAMERA = "sim:right";
export const ARM_PRACTICE_JOB = "Arm practice";
export const WIDE_PRACTICE_JOB = "Two cameras practice";
/** The core's look-alike discs, told apart by the marks pressed into them; the mock draws its practice table. */
export const SIM_KINDS_CAMERA = "sim:kinds";
export const KINDS_PRACTICE_JOB = "Kinds practice";
/** The kinds of the practice discs, as the core's practice names them. */
const PRACTICE_KINDS = ["Blank", "Dimple", "Ring", "Dot", "Slot"];
/** The most kinds a part is sorted into. */
const MAX_KINDS = 12;
/** The look-alike practice's layout: the mock deals the kinds out anew for each. */
let kindsLayout = 2;
/** Where the practice robot stood when the arm camera was calibrated, mm. */
const PRACTICE_ARM_AT: [number, number, number] = [0, 0, -340];
export const PRACTICE_JOB = "Practice";
export const BELT_PRACTICE_JOB = "Belt practice";
export const CHECKS_PRACTICE_JOB = "Checks practice";
export const CODES_PRACTICE_JOB = "Codes practice";
export const TEXT_PRACTICE_JOB = "Text practice";
export const GLOSSY_PRACTICE_JOB = "Glossy practice";
export const CLEAR_PRACTICE_JOB = "Clear practice";
export const BIN_PRACTICE_JOB = "Bin practice";
/** When the practice belt started (mock clock, ms). */
const beltStart = now();
const beltTime = (at: number) => (at - beltStart) / 1000;
/** How far a job's belt has run at `at` (belt mm): the mock belts run steadily. */
const beltRun = (job: VisionJob, at: number): number | null =>
  job.belt ? beltTime(at) * Math.hypot(...job.belt.velocity) : null;
/** The parts on the practice belt at `at` (mock clock, ms): tests compare with it. */
export function beltPartsAt(at: number): SceneItem[] {
  const s = store();
  const layout = s.cameraSettings.find(c => c.camera === SIM_BELT_CAMERA)?.simParts;
  const id = layout?.parts[0]?.part;
  const run = beltTime(at) * practiceBeltSpeed();
  if (!layout || !id?.startsWith("pouch:")) return beltItems(run / BELT_VELOCITY[0]);
  return pouchItems(run, Number(id.slice(6)), layout.spacingMm);
}
/** How fast the practice belt runs, mm/s: its own setting, whatever its job says. */
const practiceBeltSpeed = () => store().cameraSettings.find((c) => c.camera === SIM_BELT_CAMERA)?.simSpeed ?? BELT_VELOCITY[0];
const emptySettings = (c: CameraSettings) =>
  c.exposureUs == null && c.gain == null && !c.hdr && !c.simPlace && !c.simParts && c.simSpeed == null;

/** A detection as the mock program runner gets it: on a belt, when and how fast. */
export type MockDetection = Detection & { time: number; belt: [number, number] | null };
const COLORS = ["#22c55e", "#3b82f6", "#f59e0b", "#ec4899", "#14b8a6", "#a855f7"];

interface Store {
  setups: CameraSetup[];
  jobs: VisionJob[];
  cameraSettings: CameraSettings[];
  /** Practice parts from 3D files, with their GLB in base64. */
  parts: { part: PracticePart; glb: string }[];
  /** The highest revision given to a job or a calibration: one counter, never reused. */
  revision: number;
}

const stores = new Map<string, Store>();
let frames = 0;
/** The practice cameras show the chessboard instead of parts. */
let practiceBoard = false;
/** The cameras the app draws, as the core lists them. */
const PRACTICE_CAMERAS = [
  [SIM_CAMERA, "Practice camera"],
  [SIM_BELT_CAMERA, "Practice belt"],
  [SIM_CODES_CAMERA, "Practice codes"],
  [SIM_TEXT_CAMERA, "Practice text"],
  [SIM_SHINY_CAMERA, "Practice glossy"],
  [SIM_CLEAR_CAMERA, "Practice clear"],
  [SIM_BIN_CAMERA, "Practice bin (3D)"],
  [SIM_KINDS_CAMERA, "Practice look-alikes"],
  [SIM_ARM_CAMERA, "Practice on the arm"],
  [SIM_LEFT_CAMERA, "Practice wide, left"],
  [SIM_RIGHT_CAMERA, "Practice wide, right"],
] as const;
const practiceCamera = (camera: string) => camera !== SIM_BIN_CAMERA && PRACTICE_CAMERAS.some(([id]) => id === camera);

/** The mock's industrial cameras: one ready, one outside the computer's network. */
export const MOCK_GIGE = "gige:MOCK01";
export const MOCK_GIGE_OFF = "gige:MOCK02";
const industrial: CameraInfo[] = [
  {
    id: MOCK_GIGE,
    name: "Practice GigE camera (MOCK01)",
    kind: "industrial",
    address: "192.168.1.64",
    exposureRange: [15, 9999976],
    gainRange: [0, 23.98],
  },
  {
    id: MOCK_GIGE_OFF,
    name: "Practice GigE camera (MOCK02)",
    kind: "industrial",
    address: "169.254.12.7",
    offNetwork: "192.168.1.10/24",
  },
];

function store(): Store {
  let found = stores.get(db.project.path);
  if (!found) {
    found = { setups: [], jobs: [], cameraSettings: [], parts: [], revision: 0 };
    stores.set(db.project.path, found);
  }
  return found;
}

/** The set-up changed: every window asks for it again. */
const changed = () => emit({ kind: "vision" });

/** The name of a program that runs now, as the core's messages say it. */
const runningProgram = () => {
  const id = db.cell.running[0];
  return id === undefined ? null : db.programs.get(id)?.meta.name || id;
};
function noneRuns(what: string) {
  const program = runningProgram();
  if (program) fail("cellAuto", `Stop “${program}” before ${what}.`);
}
const stale = (what: string, is: number, sent: number): never =>
  fail("conflict", `${what} is at revision ${is}, not ${sent}: it was saved by someone else`);

/** The core's `VisionJob::only_tuned`: how parts are found and checked, and nothing else. */
export function onlyTuned(now: VisionJob, next: VisionJob): boolean {
  const same = copy(now);
  Object.assign(same, { revision: next.revision, imageSize: next.imageSize, region: next.region, light: next.light });
  if (same.belt && next.belt) same.belt.drawn = next.belt.drawn;
  Object.assign(same.output, { order: next.output.order, maxParts: next.output.maxParts, keepFailed: next.output.keepFailed });
  if (same.detector && next.detector) {
    const { minConfidence, timeoutMs, maxImageWidth } = next.detector;
    Object.assign(same.detector, { minConfidence, timeoutMs, maxImageWidth });
  }
  const listed = (p: VisionPart) => JSON.stringify((p.checks ?? []).map((c) => [c.id, c.name, c.enabled]));
  same.parts.forEach((a, i) => {
    const b = next.parts[i];
    if (!b) return;
    const { color, tolerance, width, length, sizeMm, taughtAt, enabled, font } = b;
    Object.assign(a, { color, tolerance, width, length, sizeMm, taughtAt, enabled, font });
    const [x, y] = [a.finder, b.finder];
    if (x.kind === y.kind && !(x.kind === "external" && y.kind === "external" && x.type !== y.type)) a.finder = y;
    if (listed(a) === listed(b)) a.checks = b.checks;
    if (a.kinds && b.kinds) a.kinds.minAgree = b.kinds.minAgree;
  });
  return sameValue(same, next);
}

/** Equal whatever the order of the fields; a field that is absent, null or its plain value counts the same. */
function sameValue(a: unknown, b: unknown): boolean {
  const plain = (v: unknown): unknown => {
    if (Array.isArray(v)) return v.length ? v.map(plain) : null;
    if (v === null || typeof v !== "object") return v === false || v === undefined ? null : v;
    const fields = Object.entries(v).map(([k, x]) => [k, plain(x)] as const).filter(([, x]) => x !== null);
    return fields.length ? Object.fromEntries(fields.sort(([x], [y]) => (x < y ? -1 : 1))) : null;
  };
  return JSON.stringify(plain(a)) === JSON.stringify(plain(b));
}

const copy = <T>(value: T): T => JSON.parse(JSON.stringify(value)) as T;

/**
 * What the mock reads of a GLB, as the core does: its size (mm, glTF's Y up turned to the
 * part's Z up, node moves applied), the triangle count and whether a texture is used.
 */
async function measureGlb(base64: string): Promise<{ size: [number, number, number]; triangles: number; textured: boolean }> {
  let bytes: Uint8Array;
  try {
    bytes = Uint8Array.from(atob(base64.trim()), (c) => c.charCodeAt(0));
  } catch {
    fail("invalidArgument", "The part's file did not arrive whole: try again.");
  }
  if (bytes.length < 20 || new DataView(bytes.buffer).getUint32(0, true) !== 0x46546c67)
    fail("invalidArgument", "This is not a GLB file (binary glTF): the window turns other 3D files into one before sending.");
  if (bytes.length > 20 * 1024 * 1024) fail("invalidArgument", "The part's file is larger than 20 MB.");
  let scene: THREE.Object3D;
  try {
    scene = (await new GLTFLoader().parseAsync(bytes.buffer as ArrayBuffer, "")).scene;
  } catch (e) {
    fail("invalidArgument", `The GLB cannot be read (${e instanceof Error ? e.message : String(e)}).`);
  }
  let triangles = 0;
  let textured = false;
  scene.traverse((o) => {
    const mesh = o as THREE.Mesh;
    if (!mesh.isMesh) return;
    const g = mesh.geometry;
    triangles += Math.floor((g.index ? g.index.count : (g.getAttribute("position")?.count ?? 0)) / 3);
    for (const m of [mesh.material].flat() as THREE.MeshStandardMaterial[]) if (m.map) textured = true;
  });
  if (!triangles) fail("invalidArgument", "The file has no triangles to draw.");
  if (triangles > 100_000) fail("invalidArgument", `The part has ${triangles} triangles: at most 100000. Simplify it first.`);
  const box = new THREE.Box3().setFromObject(scene, true).getSize(new THREE.Vector3());
  const mm = (v: number) => Math.round(v * 1000 * 100) / 100;
  const size: [number, number, number] = [mm(box.x), mm(box.z), mm(box.y)];
  if (Math.min(size[0], size[1]) < 2 || Math.max(...size) > 800)
    fail("invalidArgument", `The part measures ${size.map((v) => v.toFixed(1)).join(" × ")} mm: it must be 2 to 800 mm. Check the unit.`);
  return { size, triangles, textured };
}

/** A part's id from its name, unique among the project's parts. */
function partId(name: string, taken: PracticePart[]): string {
  const base = name.trim().toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-+|-+$/g, "").slice(0, 40) || "part";
  let id = base;
  for (let n = 2; taken.some((p) => p.id === id); n++) id = `${base}-${n}`;
  return id;
}

function checkPracticeLayout(camera: string, layout: PracticeLayout, parts: PracticePart[]) {
  if (camera !== SIM_CAMERA && camera !== SIM_BELT_CAMERA)
    fail("invalidArgument", "Only the practice camera's table and the practice belt carry the project's parts.");
  if (!layout.parts.length) fail("invalidArgument", "Choose at least one practice part.");
  let longest = 0;
  for (const share of layout.parts) {
    if (camera === SIM_BELT_CAMERA && /^pouch:(32|40|48)$/.test(share.part) && share.share === 1) {
      const l = Number(share.part.slice(6));
      longest = Math.max(longest, Math.hypot(l, l / 2));
      continue;
    }
    const part = parts.find((p) => p.id === share.part);
    if (!part) fail("invalidArgument", `There is no practice part "${share.part}".`);
    if (!(share.share >= 1 && share.share <= 20)) fail("invalidArgument", "Each part comes 1 to 20 times in a round.");
    longest = Math.max(longest, layout.turned ? Math.hypot(part.size[0], part.size[1]) : part.size[0]);
  }
  if (camera === SIM_BELT_CAMERA) {
    if (!(layout.spacingMm >= 10 && layout.spacingMm <= 2000))
      fail("invalidArgument", "The belt run from one part to the next must be 10 to 2000 mm.");
    const need = Math.ceil(longest + 5);
    if (layout.spacingMm < need)
      fail("invalidArgument", `Parts this long would lie on one another: leave at least ${need} mm of belt from one part to the next.`);
  } else if (!(layout.count >= 1 && layout.count <= 40)) fail("invalidArgument", "Lay 1 to 40 parts on the table.");
}

/** The vision job with this id, if the project has it. */
export function mockJobById(id: string): VisionJob | undefined {
  return store().jobs.find((j) => j.id === id);
}

function jobOf(job: string): VisionJob {
  const jobs = store().jobs;
  const wanted = job.trim().toLowerCase();
  const found = jobs.find((j) => j.id === job) ?? jobs.find((j) => j.name.toLowerCase() === wanted);
  return found ?? fail("notFound", `vision job "${job}" not found`);
}

// ── colour ──

/** Hue in degrees, saturation and value 0–1. */
export function hsv([r8, g8, b8]: [number, number, number]): [number, number, number] {
  const [r, g, b] = [r8 / 255, g8 / 255, b8 / 255];
  const max = Math.max(r, g, b);
  const delta = max - Math.min(r, g, b);
  let hue = 0;
  if (delta > 1e-9) {
    if (max === r) hue = 60 * ((((g - b) / delta) % 6) + 6);
    else if (max === g) hue = 60 * ((b - r) / delta + 2);
    else hue = 60 * ((r - g) / delta + 4);
  }
  return [hue % 360, max <= 1e-9 ? 0 : delta / max, max];
}

const luma = ([r, g, b]: [number, number, number]) => (0.299 * r + 0.587 * g + 0.114 * b) / 255;

function accepts(finder: Finder, color: [number, number, number]): boolean {
  if (finder.kind === "external" || finder.kind === "code" || finder.kind === "text" || finder.kind === "top") return false;
  // A part found by its outline does not care about colour.
  if (finder.kind === "shape") return true;
  if (finder.kind === "brightness") {
    return finder.brighter ? luma(color) >= finder.threshold : luma(color) <= finder.threshold;
  }
  const [h, s, v] = hsv(color);
  const d = Math.abs(h - finder.hue) % 360;
  return s >= finder.saturationMin && v >= finder.valueMin && Math.min(d, 360 - d) <= finder.hueTolerance;
}

function finderFor(color: [number, number, number]): Finder {
  const [h, s, v] = hsv(color);
  if (s < 0.2) {
    const level = luma(color);
    const table = luma(SCENE.table);
    return { kind: "brightness", brighter: level >= table, threshold: Math.round(((level + table) / 2) * 100) / 100 };
  }
  return {
    kind: "color",
    hue: Math.round(h),
    hueTolerance: 14,
    saturationMin: Math.round(Math.max(0.12, s * 0.5) * 100) / 100,
    valueMin: Math.round(Math.max(0.08, v * 0.4) * 100) / 100,
  };
}

// ── finding ──

/** `degrees` folded into (−span/2, span/2]: a direction that repeats every `span`. */
const fold = (degrees: number, span = 180) => {
  const a = ((degrees % span) + span) % span;
  return a > span / 2 ? a - span : a;
};

function located(part: FoundPart, calibration: Calibration | undefined): FoundPart {
  const fit = calibration?.fit;
  if (!fit) return part;
  const [x, y] = applyMatrix(fit.matrix, part.u, part.v);
  const out: FoundPart = {
    ...part,
    x,
    y,
    widthMm: part.width * fit.mmPerPx,
    lengthMm: part.length * fit.mmPerPx,
  };
  if (part.boxCentre) out.boxCentreMm = applyMatrix(fit.matrix, part.boxCentre[0], part.boxCentre[1]);
  if (part.angle != null) {
    const a = (part.angle * Math.PI) / 180;
    const [x2, y2] = applyMatrix(fit.matrix, part.u + Math.cos(a), part.v - Math.sin(a));
    out.angleRobot = fold((Math.atan2(y2 - y, x2 - x) * 180) / Math.PI, part.anglePeriod ?? 180);
  }
  return out;
}

function candidate(part: VisionPart, item: SceneItem, scale: number): FoundPart | null {
  if (!accepts(part.finder, item.color)) return null;
  const size = sizePx(item);
  const [wantW, wantL] = [part.width * scale, part.length * scale];
  const error = Math.max(Math.abs(size.width - wantW) / wantW, Math.abs(size.length - wantL) / wantL);
  const round = item.shape.kind === "disc";
  if (error > part.tolerance || (part.shape === "circle" && !round)) return null;
  // By its shape: a disc is never mistaken for a square block of its size.
  const turns = part.model?.turns;
  if (part.finder.kind === "shape" && turns !== turnsOf(item)) return null;
  const [u, v] = toPixel(item.x, item.y);
  // By its shape a part's direction is known to a whole turn, or to the turn after which it looks the same.
  if (part.shape === "marked" && item.name !== "Marked pouch") return null;
  const period = part.shape === "marked" ? 360 : part.finder.kind === "shape" && turns ? 360 / turns : null;
  const pick = part.finder.kind === "shape" && part.model ? pickAt(part.model, [u, v], angleOnScreen(item.angle), scale) : null;
  return {
    part: part.id,
    name: part.name,
    u: pick?.[0] ?? u,
    v: pick?.[1] ?? v,
    ...(pick ? { boxCentre: [u, v] as [number, number] } : {}),
    width: size.width,
    length: size.length,
    // Only a round part has no direction; a square keeps the one of its sides.
    angle: round ? null : fold(angleOnScreen(item.angle), period ?? 180),
    ...(period ? { anglePeriod: period } : {}),
    score: Math.max(0, 1 - error),
    unclear: null,
    x: null,
    y: null,
    widthMm: null,
    lengthMm: null,
    angleRobot: null,
  };
}

/** Where a part found by its shape lying at `middle` (frame pixels), its long side at `angle`, is picked; null: at its middle. */
function pickAt(model: ShapeModel, middle: [number, number], angle: number, scale: number): [number, number] | null {
  if (!model.pick || model.turns === 0) return null;
  const k = model.pixel * scale;
  const [dx, dy] = [(model.pick[0] - model.centre[0]) * k, (model.pick[1] - model.centre[1]) * k];
  const a = ((angle - model.angle) * Math.PI) / 180;
  const [c, s] = [Math.cos(a), Math.sin(a)];
  return [middle[0] + dx * c + dy * s, middle[1] - dx * s + dy * c];
}

// ── checks ──

/**
 * What the checks of `kind` measure on `found` (lying as `item`), as the core measures them on
 * pixels: a distance from edge to edge of the part along the line drawn, a likeness of 97 %
 * where the part is, no hole (the practice parts have none), and the spot of a scratched bar.
 */
function checked(kind: VisionPart, found: FoundPart, item: SceneItem, scale: number, calibration: Calibration | undefined): FoundPart {
  const checks = (kind.checks ?? []).filter((c) => c.enabled);
  if (checks.length === 0) return found;
  const mmPerPx = calibration?.fit?.mmPerPx ?? null;
  const len: CheckUnit = mmPerPx ? "mm" : "px";
  const size = sizePx(item);
  const model = kind.finder.kind === "shape" ? kind.model : null;
  // Sample pixels to frame pixels, as Pose::frame does it.
  const k = model ? model.pixel * scale : 1;
  const [mu, mv] = toPixel(item.x, item.y);
  const turn = model ? ((angleOnScreen(item.angle) - model.angle) * Math.PI) / 180 : 0;
  const [c, s] = [Math.cos(turn), Math.sin(turn)];
  const frame = (p: [number, number]): [number, number] => {
    if (!model) return p;
    const [dx, dy] = [(p[0] - model.centre[0]) * k, (p[1] - model.centre[1]) * k];
    return [mu + dx * c + dy * s, mv - dx * s + dy * c];
  };
  const corners = (a: VisionRegion): [number, number][] =>
    [
      [a.x, a.y],
      [a.x + a.width, a.y],
      [a.x + a.width, a.y + a.height],
      [a.x, a.y + a.height],
    ].map((p) => frame(p as [number, number]));
  const whole = model ? model.area : null;
  const results: CheckResult[] = checks.map((check) => {
    const out = (value: number | null, unit: CheckUnit, extra: Partial<CheckResult> = {}): CheckResult => {
      const fail = value == null ? "notFound" : check.min != null && value < check.min ? "low" : check.max != null && value > check.max ? "high" : null;
      return { check: check.id, name: check.name, value, unit, fail, ...extra };
    };
    const mm = (px: number) => round3(mmPerPx ? px * mmPerPx : px);
    const kd = check.kind;
    switch (kd.type) {
      case "width":
        return out(mm(found.width), len);
      case "length":
        return out(mm(found.length), len);
      case "distance": {
        if (!model) return out(null, len);
        // Through the middle, the line meets the part's sides at this length.
        const [a, b] = [frame(kd.from), frame(kd.to)];
        const along = Math.hypot(b[0] - a[0], b[1] - a[1]);
        const [ux, uy] = [(b[0] - a[0]) / along, (b[1] - a[1]) / along];
        const axis = (angleOnScreen(item.angle) * Math.PI) / 180;
        const cos = Math.abs(ux * Math.cos(axis) - uy * Math.sin(axis));
        const sin = Math.sqrt(Math.max(0, 1 - cos * cos));
        const extent = Math.min(cos > 1e-6 ? size.length / cos : Infinity, sin > 1e-6 ? size.width / sin : Infinity);
        if (!(extent < along)) return out(null, len, { points: [a, b] });
        const mid = [(a[0] + b[0]) / 2, (a[1] + b[1]) / 2];
        const ends: [number, number][] = [
          [mid[0] - (ux * extent) / 2, mid[1] - (uy * extent) / 2],
          [mid[0] + (ux * extent) / 2, mid[1] + (uy * extent) / 2],
        ];
        return out(mm(extent), len, { points: ends });
      }
      case "circle":
        return out(null, len, { points: [frame([kd.area.x + kd.area.width / 2, kd.area.y + kd.area.height / 2])] });
      case "present":
        return out(97, "percent", { points: corners(kd.area) });
      case "learned":
      case "compare": {
        // Learned from good parts, it finds the scratch as comparing does.
        if (kd.type === "learned" && (kd.look?.parts ?? 0) < 2) return { check: check.id, name: check.name, value: null, unit: mmPerPx ? "mm2" : "px2", fail: "notLearned" };
        const area = kd.area ?? whole;
        const unit: CheckUnit = mmPerPx ? "mm2" : "px2";
        // The scratch crosses the part's middle: it counts where the area holds that middle.
        const middle = model?.centre ?? [0, 0];
        const holds = !area || (middle[0] >= area.x && middle[0] <= area.x + area.width && middle[1] >= area.y && middle[1] <= area.y + area.height);
        if (!item.scratched || !holds) return out(0, unit, { points: area ? corners(area) : [], spots: [] });
        const px2 = (Math.hypot(2 * SCRATCH.half, size.width - 6 / SCENE.mmPerPx) * 0.6) / SCENE.mmPerPx;
        const value = round3(mmPerPx ? px2 * mmPerPx * mmPerPx : px2);
        return out(value, unit, { points: area ? corners(area) : [], spots: [[mu, mv, Math.hypot(SCRATCH.half, size.width / 2 - 3 / SCENE.mmPerPx)]] });
      }
    }
  });
  return { ...found, pass: results.every((r) => r.fail === null), checks: results };
}

const round3 = (v: number) => Math.round(v * 1000) / 1000;

/** What the job's camera sees at `at` (mock clock, ms). */
function itemsOf(job: VisionJob, at: number): readonly SceneItem[] {
  if (job.camera === SIM_CAMERA) return currentBatch()?.parts ?? SCENE_ITEMS;
  return job.camera === SIM_BELT_CAMERA ? beltPartsAt(at) : job.camera === SIM_CODES_CAMERA || job.camera === SIM_TEXT_CAMERA ? [] : SCENE_ITEMS;
}

/** True when part of `item` is outside the picture: it rides in or out of view. */
function cut(item: SceneItem): boolean {
  const [u, v] = toPixel(item.x, item.y);
  const half = sizePx(item).length / 2;
  return u - half < 0 || v - half < 0 || u + half > SCENE.width || v + half > SCENE.height;
}

// ── external detector ──

/**
 * The mock's external detector: a "YOLO" that knows the practice scene. It answers for the
 * jobs of the practice cameras that have an address, or whose command runs; a job on any
 * other camera gets no answer.
 */
const DETECTOR_CLASSES = ["Red disc", "Blue bar", "Green disc", "White block"];
const detectorLabel = (name: string) => name.toLowerCase().replace(/ /g, "-");
const detectorCounts = { sent: 0, answered: 0 };
/** The port the mock "picks" for a detector it starts. */
const MOCK_PORT = 52011;
function detectorUrl(job: VisionJob): string | null {
  const detector = job.detector;
  if (!detector) return null;
  if (detector.url) return detector.url;
  return detector.start?.command.trim() ? `http://127.0.0.1:${MOCK_PORT}` : null;
}
function detectorConnected(job: VisionJob): boolean {
  if (!job.camera || !practiceCamera(job.camera) || !detectorUrl(job)) return false;
  return Boolean(job.detector?.url) || detectorRuns().some((r) => r.job === job.id && r.state === "running");
}
const NO_DETECTOR = (job: VisionJob) => {
  const url = detectorUrl(job);
  return url
    ? `The external detector of vision job "${job.name}" does not answer at ${url}: is it running? (nothing answers at ${url})`
    : `Vision job "${job.name}": The job has no detector yet: give the address of its detector, or a command for the app to start it.`;
};

/**
 * Detectors the app starts itself (`detector.start`): the mock keeps the approvals of this
 * "computer" (project folder + exact command) and the ones the operator stopped, and makes up
 * a running process with a little output.
 */
const approvals = new Set<string>();
const held = new Set<string>();
/** Sample pictures saved per job file name (the mock writes nothing). */
const samples = new Map<string, number>();
const startKey = (start: DetectorStart) => `${db.project.path}\n${JSON.stringify(start)}`;
const fill = (text: string) => text.replace(/\{host\}/g, "127.0.0.1").replace(/\{port\}/g, String(MOCK_PORT));
const quote = (part: string) => (part === "" || /\s/.test(part) ? `"${part}"` : part);
const startedAt = new Map<string, number>();

function detectorRuns(): DetectorRun[] {
  return store().jobs.flatMap((job): DetectorRun[] => {
    const start = job.detector?.start;
    if (!start?.command.trim()) return [];
    const key = `${job.id}\n${startKey(start)}`;
    const allowed = approvals.has(startKey(start));
    const state = !allowed ? "needsApproval" : held.has(key) ? "stopped" : "running";
    if (state === "running" && !startedAt.has(key)) startedAt.set(key, now());
    if (state !== "running") startedAt.delete(key);
    const folder = start.folder?.trim() ? `${db.project.path}/${start.folder.trim()}` : db.project.path;
    return [
      {
        job: job.id,
        jobName: job.name,
        state,
        commandLine: [start.command, ...start.args.map(fill)].map(quote).join(" "),
        folder,
        env: start.env && Object.keys(start.env).length ? Object.fromEntries(Object.entries(start.env).map(([k, v]) => [k, fill(v)])) : undefined,
        pid: state === "running" ? 4242 : null,
        startedMs: startedAt.get(key) ?? null,
        restarts: 0,
        problem: null,
        output:
          state === "running"
            ? ["loading best.pt", `Practice YOLO answers at http://127.0.0.1:${MOCK_PORT}`]
            : [],
      },
    ];
  });
}

function runFor(job: string): { job: VisionJob; start: DetectorStart } {
  const found = jobOf(job);
  const start = found.detector?.start;
  if (!start?.command.trim()) fail("invalidArgument", `job ${found.name} has no command for the app to start`);
  return { job: found, start };
}

function detectorState(): ExternalState {
  return {
    detectors: store()
      .jobs.filter((job) => job.detector)
      .map((job) => {
        const ready = detectorConnected(job);
        const url = detectorUrl(job);
        return {
          job: job.id,
          jobName: job.name,
          url,
          ready,
          name: ready ? "Practice YOLO" : null,
          sent: ready ? detectorCounts.sent : 0,
          answered: ready ? detectorCounts.answered : 0,
          failed: 0,
          lastMs: ready && detectorCounts.answered ? 38 : null,
          classes: ready ? DETECTOR_CLASSES.map((name, type) => ({ type, label: detectorLabel(name) })) : [],
          problem: ready
            ? null
            : url
              ? `Nothing answers at ${url} yet: the detector is not running, or still starting.`
              : "The job has no detector yet: give the address of its detector, or a command for the app to start it.",
        };
      }),
    runs: detectorRuns(),
  };
}

/** What the mock detector reports for `job` at `at`, sorted out like the core does. */
function detected(job: VisionJob, at: number): { found: FoundPart[]; ignored: IgnoredObject[] } {
  const detector = job.detector!;
  detectorCounts.sent++;
  detectorCounts.answered++;
  const calibration = store().setups.find((s) => s.camera === job.camera)?.calibration;
  const scale = job.imageSize ? SCENE.width / job.imageSize[0] : 1;
  const r = job.region;
  const inRegion = (u: number, v: number) =>
    !r || (u >= r.x * scale && u <= (r.x + r.width) * scale && v >= r.y * scale && v <= (r.y + r.height) * scale);
  const found: FoundPart[] = [];
  const ignored: IgnoredObject[] = [];
  itemsOf(job, at).forEach((item, i) => {
    const type = DETECTOR_CLASSES.indexOf(item.name);
    const [u, v] = toPixel(item.x, item.y);
    if (type < 0 || !inRegion(u, v) || u < 0 || v < 0 || u > SCENE.width || v > SCENE.height) return;
    // Two parts that touch leave a detector unsure.
    const confidence = item.touching ? 0.41 : 0.97 - 0.06 * (i % 4);
    const size = sizePx(item);
    const box = { u, v, width: size.width, length: size.length, angle: item.shape.kind === "disc" ? null : fold(angleOnScreen(item.angle)) };
    const typed = job.parts.filter((p) => p.finder.kind === "external" && p.finder.type === type);
    const part = typed.find((p) => p.enabled);
    const why = !part ? (typed.length ? "partOff" : "noPart") : confidence < detector.minConfidence ? "lowConfidence" : null;
    if (!part || why) {
      ignored.push({ type, label: detectorLabel(item.name), confidence, ...box, why: why ?? "noPart" });
      return;
    }
    const f: FoundPart = {
      part: part.id,
      name: part.name,
      ...box,
      score: confidence,
      unclear: cut(item) ? "atEdge" : null,
      x: null,
      y: null,
      widthMm: null,
      lengthMm: null,
      angleRobot: null,
    };
    found.push(located(f, calibration));
  });
  return { found, ignored };
}

function find(job: VisionJob, at: number = now()): FoundPart[] {
  if (job.bin) return binFound(job);
  if (job.detector) {
    if (!detectorConnected(job)) fail("notConnected", NO_DETECTOR(job));
    return detected(job, at).found;
  }
  const scale = job.imageSize ? SCENE.width / job.imageSize[0] : 1;
  const region = job.region;
  const inRegion = (u: number, v: number) =>
    !region ||
    (u >= region.x * scale &&
      u <= (region.x + region.width) * scale &&
      v >= region.y * scale &&
      v <= (region.y + region.height) * scale);
  const calibration = store().setups.find((s) => s.camera === job.camera)?.calibration;
  const found: FoundPart[] = [];
  const items = itemsOf(job, at);
  for (const [index, item] of items.filter((i) => !i.touching).entries()) {
    const [u, v] = toPixel(item.x, item.y);
    if (!inRegion(u, v) || u < 0 || v < 0 || u > SCENE.width || v > SCENE.height) continue;
    const best = job.parts
      .filter((p) => p.enabled)
      .map((p) => candidate(p, item, scale))
      .filter((c): c is FoundPart => c !== null)
      .sort((a, b) => b.score - a.score)[0];
    // A part the edge cuts is never clear: its centre would be off.
    if (!best) continue;
    const part = located(cut(item) ? { ...best, unclear: "atEdge" } : best, calibration);
    const kind = job.parts.find((p) => p.id === part.part);
    found.push(sorted(kind, kind && !part.unclear ? checked(kind, part, item, scale, calibration) : part, index));
  }
  // The pair that touches reads as one blob, twice as long as a part.
  const pair = items.filter((i) => i.touching);
  if (pair.length === 2) {
    const [a, b] = pair;
    const [u, v] = toPixel((a.x + b.x) / 2, (a.y + b.y) / 2);
    const size = sizePx(a);
    const claimed = job.parts.find(
      (p) => p.enabled && accepts(p.finder, a.color) && Math.abs(size.width - p.width * scale) / (p.width * scale) <= 0.6,
    );
    if (claimed && inRegion(u, v)) {
      const gap = Math.hypot(a.x - b.x, a.y - b.y) / SCENE.mmPerPx;
      found.push(
        located(
          {
            part: claimed.id,
            name: claimed.name,
            u,
            v,
            width: size.width,
            length: size.length + gap,
            angle: fold(angleOnScreen(0)),
            score: 0,
            unclear: "tooBig",
            x: null,
            y: null,
            widthMm: null,
            lengthMm: null,
            angleRobot: null,
          },
          calibration,
        ),
      );
    }
  }
  return [...found, ...codesFound(job, inRegion, calibration), ...textsFound(job, job.parts, inRegion, calibration)];
}

/**
 * A part found, given its kind when its part is sorted into trained kinds. The mock sees no
 * marks: it deals the kinds out by the item's place and the practice layout, and one part in
 * seven is not sure.
 */
function sorted(part: VisionPart | undefined, found: FoundPart, index: number): FoundPart {
  const kinds = part?.kinds;
  if (!kinds?.trained || found.unclear) return found;
  const deal = index + kindsLayout;
  if (deal % 7 === 6) return { ...found, unclear: "kind", kindScore: 0.5 };
  return { ...found, kind: kinds.names[deal % kinds.names.length], kindScore: 1 };
}

/** Checks the kinds of a part as the core does: names trimmed and once, examples of named kinds only. */
function checkKinds(part: VisionPart) {
  const kinds = part.kinds;
  if (!kinds) return;
  if (part.finder.kind === "code" || part.finder.kind === "text" || part.finder.kind === "top")
    fail("invalidArgument", `Part "${part.name}" is a code, a line of text or a part in a bin: it is not sorted into kinds.`);
  const names: string[] = [];
  for (const name of kinds.names.map((n) => n.trim())) if (name && !names.some((n) => n.toLowerCase() === name.toLowerCase())) names.push(name);
  if (names.length > MAX_KINDS) fail("invalidArgument", `A part is sorted into at most ${MAX_KINDS} kinds.`);
  const before = kinds.samples.length;
  kinds.samples = kinds.samples.flatMap((s) => {
    const name = names.find((n) => n.toLowerCase() === s.kind.trim().toLowerCase());
    return name ? [{ ...s, kind: name }] : [];
  });
  if (kinds.trained && (kinds.trained.samples !== kinds.samples.length || before !== kinds.samples.length)) kinds.trained = null;
  kinds.minAgree = Number.isFinite(kinds.minAgree) ? Math.min(1, Math.max(0.5, kinds.minAgree)) : 0.66;
  kinds.names = names;
  if (!names.length) part.kinds = null;
}

/** Trains a part's kinds: two kinds or more, two examples of each. The mock's are always told apart. */
function trainKinds(part: VisionPart): VisionPart {
  const kinds = part.kinds;
  if (!kinds) fail("invalidArgument", `Part "${part.name}" has no kinds: name them first.`);
  for (const name of kinds.names) {
    const n = kinds.samples.filter((s) => s.kind === name).length;
    if (n < 2) fail("invalidArgument", `Give at least two examples of “${name}” (it has ${n}).`);
  }
  if (kinds.names.length < 2) fail("invalidArgument", "Name two kinds or more to tell apart.");
  const trained = { mean: [], scale: [], usual: 0.1, error: 0, samples: kinds.samples.length, trainedMs: now() };
  return { ...part, kinds: { ...kinds, trained } };
}

/**
 * The look-alike practice: the practice table on its own camera, the red discs sorted into
 * the core's five kinds, examples named and trained.
 */
function practiceKinds(): VisionJob {
  const base = practiceJob(false);
  calibratePractice(SIM_KINDS_CAMERA);
  const existing = store().jobs.find((j) => j.name === KINDS_PRACTICE_JOB);
  const samples = Array.from({ length: 24 }, (_, n) => ({ kind: PRACTICE_KINDS[n % PRACTICE_KINDS.length], features: [] }));
  const parts = base.parts.map((p, n) =>
    n === 0 ? trainKinds({ ...p, kinds: { names: [...PRACTICE_KINDS], samples, trained: null, minAgree: 0.66 } }) : { ...p, enabled: false },
  );
  return putJob({ ...base, id: existing?.id ?? "", name: KINDS_PRACTICE_JOB, camera: SIM_KINDS_CAMERA, parts, output: { ...base.output, list: "Kinds" } });
}

/** Whether `part` reads `text`: its format fits and it knows every character. */
const reads = (part: VisionPart, text: string) =>
  part.finder.kind === "text" && formatFits(part.finder.format, text) && [...text].every((c) => c === " " || knownChars(part).includes(c));

/**
 * The lines the text practice camera shows, read by `parts`: each line by every text part
 * whose format fits it and that knows its characters, as the core does. A scratched line and
 * a line never printed are not read. The mock knows what it printed.
 */
function textsFound(
  job: VisionJob,
  parts: readonly VisionPart[],
  inRegion: (u: number, v: number) => boolean,
  calibration: Calibration | undefined,
): FoundPart[] {
  const readers = parts.filter((p) => p.enabled && p.finder.kind === "text");
  if (job.camera !== SIM_TEXT_CAMERA || !readers.length) return [];
  const found: FoundPart[] = [];
  for (const label of TEXT_LABELS) {
    label.lines.forEach((text, n) => {
      if (!text || (n === 1 && label.scratched)) return;
      const line = textLineOnScreen(label, n);
      if (!inRegion(line.u, line.v)) return;
      const a = (line.turn * Math.PI) / 180;
      const [along, across] = [line.length + 0.2 * line.height, 1.2 * line.height];
      const corner = (s: number, t: number): [number, number] => [
        round1(line.u + (s * Math.cos(a) * along) / 2 + (t * Math.sin(a) * across) / 2),
        round1(line.v - (s * Math.sin(a) * along) / 2 + (t * Math.cos(a) * across) / 2),
      ];
      for (const part of readers.filter((p) => reads(p, text))) {
        found.push(
          located(
            {
              part: part.id,
              name: part.name,
              u: round1(line.u),
              v: round1(line.v),
              width: across,
              length: along,
              angle: fold(line.turn, 360),
              anglePeriod: 360,
              score: 0.93,
              unclear: null,
              x: null,
              y: null,
              widthMm: null,
              lengthMm: null,
              angleRobot: null,
              text,
              code: null,
              corners: [corner(-1, -1), corner(1, -1), corner(1, 1), corner(-1, 1)],
            },
            calibration,
          ),
        );
      }
    });
  }
  return found;
}

/**
 * The labels the codes practice camera shows, read by the job's code parts: each label by the
 * first part of its kind, as the core does. The mock knows what it printed.
 */
function codesFound(
  job: VisionJob,
  inRegion: (u: number, v: number) => boolean,
  calibration: Calibration | undefined,
): FoundPart[] {
  const readers = job.parts.filter((p) => p.enabled && p.finder.kind === "code");
  if (job.camera !== SIM_CODES_CAMERA || !readers.length) return [];
  const found: FoundPart[] = [];
  for (const label of CODE_LABELS) {
    const part = readers.find((p) => p.finder.kind === "code" && p.finder.kinds.includes(label.kind));
    const [u, v] = toPixel(label.x, label.y);
    if (!part || !inRegion(u, v)) continue;
    const turn = angleOnScreen(label.angle);
    const a = (turn * Math.PI) / 180;
    const [along, across] = [label.along / SCENE.mmPerPx, label.across / SCENE.mmPerPx];
    // Along the way it reads, and down from its top (screen v grows downwards).
    const corner = (s: number, t: number): [number, number] => [
      round1(u + (s * Math.cos(a) * along) / 2 + (t * Math.sin(a) * across) / 2),
      round1(v - (s * Math.sin(a) * along) / 2 + (t * Math.cos(a) * across) / 2),
    ];
    found.push(
      located(
        {
          part: part.id,
          name: part.name,
          u,
          v,
          width: Math.min(along, across),
          length: Math.max(along, across),
          angle: fold(turn, 360),
          anglePeriod: 360,
          score: 1,
          unclear: null,
          x: null,
          y: null,
          widthMm: null,
          lengthMm: null,
          angleRobot: null,
          text: label.text,
          code: label.kind,
          corners: [corner(-1, -1), corner(1, -1), corner(1, 1), corner(-1, 1)],
        },
        calibration,
      ),
    );
  }
  return found;
}

export function checkFeederCamera(redirect: string | null) {
  const job = jobOf("Practice");
  if ((redirect && jobOf(redirect) !== job) || job.camera !== SIM_CAMERA || job.belt || job.detector || job.moreCameras?.length || practiceBoard) {
    fail("invalidArgument", "Use the built-in Practice table without a board or external detector.");
  }
}

/** Where the tool of a connected (simulated) robot is: the practice camera shows it. */
function tool(): [number, number] | null {
  for (const device of db.devices.values()) {
    const position = device.connection === "connected" ? device.state.robot?.position : null;
    if (device.config.kind === "robot" && position) return [position.x, position.y];
  }
  return null;
}

/**
 * What the mock's tracking would hold: the practice belt's parts for a belt job with a
 * camera, and the places of a camera-less belt job's list (put there with setVar) carried on
 * since. Every row in `robot`'s coordinates.
 */
function trackedLists(robot: string | null, at: number): TrackedList[] {
  const { setups, jobs } = store();
  const first = robotsOfProject()[0]?.id ?? null;
  const out: TrackedList[] = [];
  for (const job of jobs) {
    if (!job.belt) continue;
    const speed = Math.hypot(...job.belt.velocity);
    if (!(speed > 0)) continue;
    // The same planes the core takes each robot's parts through.
    let move: Plane | null = null;
    if (job.camera) {
      const own = setups.filter((s) => s.camera === job.camera);
      const mine = robot ? own.find((s) => s.calibration.robot === robot) : undefined;
      if (mine && own[0] && mine !== own[0]) move = planeBetween(own[0].calibration, mine.calibration);
    } else if (robot && first) {
      move = planeThroughCameras(setups, first, robot);
    }
    const to = (x: number, y: number): [number, number] => (move ? applyPlane(move, [x, y]) : [x, y]);
    const turn = move ? degreesOf(move) : 0;
    const way = [job.belt.velocity[0] / speed, job.belt.velocity[1] / speed] as [number, number];
    const turned = (v: [number, number]): [number, number] => (move ? turnPlane(move, v) : v);
    const objects: TrackedObject[] = [];
    if (job.camera === SIM_BELT_CAMERA) {
      beltPartsAt(at).forEach((item, n) => {
        const [x, y] = to(item.x, item.y);
        const [width, length] = item.shape.kind === "disc" ? [item.shape.diameter, item.shape.diameter] : [item.shape.width, item.shape.length];
        const kind = job.parts.findIndex((p) => p.name === item.name);
        objects.push({ uid: n + 1, kind: kind < 0 ? 0 : job.parts[kind].id, label: item.name, x, y, z: 0, width, length, angle: item.angle + turn, state: "CONFIRMED", owner: null });
      });
    } else if (!job.camera) {
      const entry = db.vars.get(job.output.list);
      const rows = entry?.value.type === "map" ? entry.value.value : {};
      const ride = (speed * (at - (entry?.updatedAt ?? at))) / 1000;
      for (const [key, row] of Object.entries(rows)) {
        if (!/^\d+$/.test(key) || row.type !== "map") continue;
        const value = (name: string) => (row.value[name]?.type === "number" ? (row.value[name].value as number) : 0);
        const [x, y] = to(value("X") + way[0] * ride, value("Y") + way[1] * ride);
        // A place is filled when its row says so, as the core's table keeps it.
        const said = row.value.State ?? row.value.TrackState;
        const state = said?.type === "text" && said.value ? said.value.toUpperCase() : "CONFIRMED";
        objects.push({ uid: 1000 + Number(key), kind: 0, label: "", x, y, z: value("Z"), width: value("W"), length: value("L"), angle: turn, state, owner: null });
      }
    } else continue;
    out.push({ job: job.name, list: job.output.list, camera: Boolean(job.camera), direction: unitOf(turned(way)), velocity: turned([job.belt.velocity[0], job.belt.velocity[1]]), objects });
  }
  return out;
}

const unitOf = (v: [number, number]): [number, number] => {
  const length = Math.hypot(v[0], v[1]);
  return length > 1e-9 ? [v[0] / length, v[1] / length] : [0, 0];
};

/** The project's robots in order, with how far each reaches (its model's workspace and its own, the smaller). */
function robotsOfProject(): { id: string; reach: number }[] {
  return [...db.devices.values()]
    .filter((d) => d.config.kind === "robot")
    .map((d) => {
      const profile = db.profiles.find((p) => p.id === d.config.profile);
      const radii = [profile?.workspace?.radius, d.config.options.workspace?.radius].filter((r): r is number => r != null && Number.isFinite(r) && r > 0);
      return { id: d.config.id, reach: radii.length > 0 ? Math.min(...radii) : USUAL_REACH };
    });
}

/** The mock's `cell_layout`: the cell in `robot`'s coordinates, as the core lays it out. */
function cellLayout(robot: string | null): CellLayout {
  const { setups, jobs } = store();
  return cellLayoutOf(robotsOfProject(), robot, setups, jobs, (name) => db.vars.get(name)?.value);
}

/** The pictures a mock folder camera holds, and the place of the one each folder shows. */
const FOLDER_PICTURES = ["part-01.jpg", "part-02.jpg", "part-03.jpg"];
const folderAt = new Map<string, number>();

function folderPlace(dir: string): FolderPlace {
  const at = folderAt.get(dir) ?? 0;
  return { at, count: FOLDER_PICTURES.length, name: FOLDER_PICTURES[at] };
}

function cameraOf(job: VisionJob): string {
  if (!job.camera) fail("invalidArgument", `Vision job "${job.name}" has no camera yet. Open Vision, step Image.`);
  return job.camera;
}

/** Belt lists: the parts given already, by job and list. */
const given = new Map<string, { part: number; x: number; y: number; at: number; misses: number }[]>();

/** Only the parts no earlier picture of a belt list gave (as the core does). */
function onlyNew(key: string, parts: FoundPart[], velocity: [number, number], t: number): FoundPart[] {
  const memory = given.get(key) ?? [];
  const matched = new Set<number>();
  const fresh: FoundPart[] = [];
  for (const part of parts) {
    const reach = Math.max(3, 0.5 * Math.min(part.widthMm ?? 10, part.lengthMm ?? 10));
    let best = -1;
    let bestDistance = Infinity;
    memory.forEach((seen, i) => {
      if (matched.has(i) || seen.part !== part.part) return;
      const ride = t - seen.at;
      const d = Math.hypot(seen.x + velocity[0] * ride - (part.x ?? 0), seen.y + velocity[1] * ride - (part.y ?? 0));
      if (d <= reach && d < bestDistance) [best, bestDistance] = [i, d];
    });
    if (best >= 0) {
      matched.add(best);
      Object.assign(memory[best], { x: part.x ?? 0, y: part.y ?? 0, at: t, misses: 0 });
    } else fresh.push(part);
  }
  memory.forEach((seen, i) => {
    if (!matched.has(i)) seen.misses++;
  });
  const kept = memory.filter((s) => s.misses <= 3 && t - s.at <= 120);
  for (const f of fresh) kept.push({ part: f.part, x: f.x ?? 0, y: f.y ?? 0, at: t, misses: 0 });
  given.set(key, kept);
  return fresh;
}

/** What a program's `detect` gets (also used by the mock program runner). */
export function mockDetect(name: string, list?: string | null): MockDetection {
  const job = jobOf(name);
  const camera = cameraOf(job);
  if (job.bin && !job.bin.fit)
    fail(
      "invalidArgument",
      `The depth camera of vision job "${job.name}" is not calibrated: touch three points or more with the tool in step Calibration.`,
    );
  if (!job.bin && !store().setups.find((s) => s.camera === camera)?.calibration.fit) {
    fail(
      "invalidArgument",
      `The camera of vision job "${job.name}" is not calibrated, so it cannot give robot positions. Open Vision, step Calibration.`,
    );
  }
  if (!job.imageSize) job.imageSize = [SCENE.width, SCENE.height];
  const at = now();
  const all = find(job, at);
  const velocity = job.belt && Math.hypot(...job.belt.velocity) > 0 ? job.belt.velocity : null;
  const key = (f: FoundPart) => {
    switch (job.output.order) {
      case "firstToLeave":
        return velocity ? -((f.x ?? 0) * velocity[0] + (f.y ?? 0) * velocity[1]) : Math.hypot(f.x ?? 0, f.y ?? 0);
      case "byX":
        return f.x ?? 0;
      case "byY":
        return f.y ?? 0;
      case "largest":
        return -(f.width * f.length);
      case "highest":
        return -(f.z ?? 0);
      default:
        return Math.hypot(f.x ?? 0, f.y ?? 0);
    }
  };
  let parts = all.filter((f) => !f.unclear).sort((a, b) => key(a) - key(b));
  const time = at / 1000;
  if (job.belt) parts = onlyNew(`${job.id}\u001f${(list ?? job.output.list).toLowerCase()}`, parts, job.belt.velocity, time);
  if (job.output.maxParts != null) parts = parts.slice(0, job.output.maxParts);
  return {
    job: job.id,
    list: job.output.list,
    frameId: ++frames,
    capturedMs: at,
    parts,
    unclear: all.filter((f) => f.unclear).length,
    time,
    belt: job.belt ? [...job.belt.velocity] : null,
  };
}

/** `http://host:port[/path]` written out in full, as the core keeps it. */
function normalizeDetectorUrl(text: string): string {
  if (/^https:\/\//i.test(text)) fail("invalidArgument", `The detector's address "${text}": https is not supported; a detector answers over plain http on this computer or the local network.`);
  const rest = text.replace(/^http:\/\//i, "");
  if (/^[a-z]+:\/\//i.test(rest)) fail("invalidArgument", `The detector's address "${text}" is not an http address.`);
  const m = /^([^/:\s]+)(?::(\d+))?(\/[^?#\s]*)?$/.exec(rest);
  const port = m?.[2] ? Number(m[2]) : 80;
  if (!m || port < 1 || port > 65535) fail("invalidArgument", `The detector's address "${text}" is not valid: write http://host:port.`);
  return `http://${m[1]}:${port}${(m[3] ?? "").replace(/\/+$/, "")}`;
}

function saveJob(input: VisionJob): VisionJob {
  const job = copy(input);
  job.name = job.name.trim();
  if (!job.name) fail("invalidArgument", "Give the job a name.");
  job.output.list = job.output.list.trim();
  if (!/^[A-Za-z0-9_]+$/.test(job.output.list)) {
    fail("invalidArgument", "The list name can only have letters, digits and _ (programs read it as #VisionLists.<name>).");
  }
  const pictures = job.belt?.pictures;
  if (pictures?.kind === "travel" && !(pictures.mm >= 1 && pictures.mm <= 10000))
    fail("invalidArgument", "Give the belt travel between two pictures, from 1 to 10000 mm.");
  if (pictures?.kind === "line") {
    if (pictures.line > 15 || (pictures.strobe ?? 0) > 15) fail("invalidArgument", "A camera's lines are numbered from 0 to 15 (Line0, Line1 …).");
    if (pictures.strobe === pictures.line) fail("invalidArgument", "The strobe needs an output line of its own, not the trigger's input line.");
    const camera = job.camera ?? "";
    if (camera && readCamera(camera).kind !== "industrial" && camera !== SIM_BELT_CAMERA)
      fail(
        "invalidArgument",
        'Only an industrial camera has an input line to take pictures on a trigger (the practice belt has a simulated sensor). Choose "When a program asks" or "Every … mm of belt" for this camera.',
      );
  }
  // Other cameras: each once, not its own, only for parts that stay put.
  const more = [...new Set((job.moreCameras ?? []).map((c) => c.trim()).filter((c) => c && c !== job.camera))];
  if (more.length > 3) fail("invalidArgument", "A job takes at most 3 more cameras.");
  if (more.length && job.belt) fail("invalidArgument", "A job on a belt follows the pictures of one camera: make one job for each camera. Give both the same encoder or belt speed: a part both cameras see is then handed out once.");
  if (more.length && (job.bin || more.some(isDepthCamera)))
    fail("invalidArgument", "Picking from a bin uses one depth camera: more cameras are for pictures.");
  if (more.length) job.moreCameras = more;
  else delete job.moreCameras;
  if (job.detector?.url != null) {
    const url = job.detector.url.trim();
    job.detector.url = url ? normalizeDetectorUrl(url) : null;
  }
  if (job.bin) {
    const bin = job.bin;
    if (job.camera && !isDepthCamera(job.camera))
      fail("invalidArgument", "Picking from a bin needs a depth camera: the practice bin, a depth picture file or a 3D camera (step Image).");
    if (job.camera?.startsWith("depth:") && !bin.lens)
      fail("invalidArgument", "A depth picture file needs the depth camera's lens: fx, fy, cx and cy (pixels) and the mm in one unit.");
    if (!(bin.width > 0 && bin.length > 0)) fail("invalidArgument", "Give the inside of the bin: its width and length, more than 0 mm.");
    if (!(bin.topZ > bin.floorZ)) fail("invalidArgument", "The top of the bin's walls is above its floor: give a higher Z for the top.");
    // The mock does not fit: three points or more give a calibration a little off.
    bin.fit = bin.points.length >= 3 ? { rotation: [[1, 0, 0], [0, -1, 0], [0, 0, -1]], translation: [0, 0, 60], rmsMm: 0.04 * bin.points.length } : null;
    for (const part of job.parts) {
      if (part.finder.kind !== "top") fail("invalidArgument", `Part "${part.name}": the parts of a bin job are found on top of the pile, by the size of their top.`);
      if (!part.sizeMm || !(part.sizeMm[0] > 0 && part.sizeMm[1] > 0))
        fail("invalidArgument", `Part "${part.name}" is found on top of a pile: give the size of its top in mm.`);
    }
  } else if (job.parts.some((p) => p.finder.kind === "top")) {
    fail("invalidArgument", "A part found on top of a pile needs a bin: choose a depth camera in step Image.");
  }
  const ids = new Set<number>();
  for (const part of job.parts) {
    if (part.id <= 0 || ids.has(part.id)) fail("invalidArgument", "Every part needs its own number above 0.");
    ids.add(part.id);
    const external = part.finder.kind === "external";
    if (external !== Boolean(job.detector))
      fail(
        "invalidArgument",
        external
          ? `Part "${part.name}" is found by an external detector, but the job has none. Choose "External detector" for the job, or find the part by colour or brightness.`
          : `Part "${part.name}" is found by colour or brightness, but the job's parts are found by its external detector. A job finds its parts one way: make a second job on the same camera for the other way.`,
      );
    if (part.finder.kind === "code") {
      if (!part.finder.kinds.length) fail("invalidArgument", `Part "${part.name}": choose at least one kind of code to read.`);
      if (part.checks?.length) fail("invalidArgument", `Part "${part.name}": a code is read, not checked.`);
      checkKinds(part);
      continue;
    }
    if (part.finder.kind === "text") {
      if (!part.font?.glyphs.length) fail("invalidArgument", `Part "${part.name}" reads text but no characters were taught: draw a box round a line of text in step Parts and type what it says.`);
      const missing = formatNeeds(part.finder.format).filter((c) => !knownChars(part).includes(c));
      if (missing.length)
        fail("invalidArgument", `Part "${part.name}": the format needs ${missing.map((c) => `"${c}"`).join(", ")}, not taught yet. Teach a sample that shows it, or change the format.`);
      if (!(part.finder.minScore >= 0.3 && part.finder.minScore <= 1)) fail("invalidArgument", `Part "${part.name}": how alike each character must be is 30 to 100 %.`);
      if (part.checks?.length) fail("invalidArgument", `Part "${part.name}": text is read, not checked.`);
      checkKinds(part);
      continue;
    }
    if (part.finder.kind === "external") {
      const type = part.finder.type;
      if (part.enabled && job.parts.some((p) => p !== part && p.enabled && p.finder.kind === "external" && p.finder.type === type))
        fail("invalidArgument", `Two parts use type ${type} of the external detector: give each part its own type.`);
      checkKinds(part);
      continue;
    }
    checkKinds(part);
    if (!(part.width > 0 && part.length > 0)) fail("invalidArgument", `Part "${part.name}" has no size.`);
    if (part.width > part.length) [part.width, part.length] = [part.length, part.width];
    part.tolerance = Math.min(0.95, Math.max(0.02, part.tolerance));
  }
  const jobs = store().jobs;
  if (jobs.some((j) => j.id !== job.id && j.name.toLowerCase() === job.name.toLowerCase())) {
    fail("conflict", `There is already a job named "${job.name}".`);
  }
  if (!job.id) {
    let n = 1;
    while (jobs.some((j) => j.id === `job-${n}`)) n++;
    job.id = `job-${n}`;
    job.revision = ++store().revision;
    jobs.push(job);
  } else {
    const index = jobs.findIndex((j) => j.id === job.id);
    if (index < 0) fail("notFound", `vision job ${job.id} not found`);
    const before = jobs[index];
    if (before.camera !== job.camera && JSON.stringify(before.imageSize) === JSON.stringify(job.imageSize)) job.imageSize = null;
    if ((before.revision ?? 0) !== (job.revision ?? 0)) stale(`vision job "${before.name}"`, before.revision ?? 0, job.revision ?? 0);
    if (sameValue(before, job)) return copy(before);
    const program = runningProgram();
    if (program) {
      if (!onlyTuned(before, job))
        fail(
          "cellAuto",
          `Stop “${program}” first: while a program runs, only how the parts of “${before.name}” are found and checked can be tuned; its camera, belt, names, outlines, kinds and pick points stay.`,
        );
      const text = `Vision job “${job.name}” was changed while this program runs: its next picture uses it.`;
      // Where a belt is drawn changes nothing for the program.
      const onlyDrawn = sameValue({ ...before, belt: before.belt && { ...before.belt, drawn: job.belt?.drawn } }, job);
      if (!onlyDrawn) for (const id of db.cell.running) emit({ kind: "workerOutput", output: { program: id, ts: now(), level: "info", line: null, text } });
    }
    job.revision = ++store().revision;
    jobs[index] = job;
  }
  changed();
  return copy(job);
}

/** A ready-made job over the one it replaces, whatever became of that. */
const putJob = (job: VisionJob) => saveJob({ ...job, revision: store().jobs.find((j) => j.id === job.id)?.revision });
/** A ready-made calibration over the camera's own. */
const putCalibration = (camera: string, calibration: Calibration) =>
  setCalibration(camera, { ...calibration, revision: store().setups.find((x) => x.camera === camera)?.calibration.revision });

function setCalibration(camera: string, input: Calibration): Calibration {
  const calibration = solved({
    ...copy(input),
    imageSize: input.imageSize ?? [SCENE.width, SCENE.height],
    updatedMs: now(),
  });
  const s = store();
  // One calibration per camera and robot, in place: the camera's first stays first.
  const same = (x: CameraSetup) =>
    x.camera === camera && (!x.calibration.robot || !calibration.robot || x.calibration.robot === calibration.robot);
  const at = s.setups.findIndex(same);
  const before = s.setups[at]?.calibration;
  if (before) {
    if ((before.revision ?? 0) !== (calibration.revision ?? 0)) stale(`the calibration of camera ${camera}`, before.revision ?? 0, calibration.revision ?? 0);
    if (sameValue(before, { ...calibration, updatedMs: before.updatedMs })) return copy(before);
  }
  s.setups = s.setups.filter((x) => !same(x));
  calibration.revision = calibration.points.length || calibration.board ? ++s.revision : 0;
  if (calibration.points.length || calibration.board) s.setups.splice(at < 0 ? s.setups.length : at, 0, { camera, calibration });
  changed();
  return copy(calibration);
}

const calibrated = (camera: string) => Boolean(store().setups.find((s) => s.camera === camera)?.calibration.fit);

/** How many times a part looks the same in one whole turn (0: always, it is round). */
function turnsOf(item: SceneItem): number {
  if (item.shape.kind === "disc") return 0;
  return item.shape.length === item.shape.width ? 4 : 2;
}

/** Points along the outline of `item`, frame pixels, less those in the areas left out. */
function outlineOf(item: SceneItem, ignore: readonly VisionRegion[]): [number, number][] {
  const [u, v] = toPixel(item.x, item.y);
  const size = sizePx(item);
  const a = (angleOnScreen(item.angle) * Math.PI) / 180;
  const [c, s] = [Math.cos(a), Math.sin(a)];
  const points: [number, number][] = [];
  if (item.shape.kind === "disc") {
    const r = size.length / 2;
    for (let k = 0; k < 64; k++) points.push([u + r * Math.cos((k * Math.PI) / 32), v + r * Math.sin((k * Math.PI) / 32)]);
  } else {
    const [hl, hw] = [size.length / 2, size.width / 2];
    const corners: [number, number][] = [
      [-hl, -hw],
      [hl, -hw],
      [hl, hw],
      [-hl, hw],
    ];
    corners.forEach(([x0, y0], k) => {
      const [x1, y1] = corners[(k + 1) % 4];
      for (let i = 0; i < 16; i++) {
        const [x, y] = [x0 + ((x1 - x0) * i) / 16, y0 + ((y1 - y0) * i) / 16];
        // Screen v grows downwards: a positive angle turns anticlockwise on the picture.
        points.push([u + x * c + y * s, v - x * s + y * c]);
      }
    });
  }
  const left = (p: [number, number]) => ignore.some((r) => p[0] >= r.x && p[0] <= r.x + r.width && p[1] >= r.y && p[1] <= r.y + r.height);
  return points.filter((p) => !left(p)).map(([x, y]) => [Math.round(x * 10) / 10, Math.round(y * 10) / 10]);
}

function teach(job: VisionJob, box: TeachBox): TeachProposal {
  if (box.by === "text") return teachText(job, box);
  if (box.width < 6 || box.height < 6) fail("invalidArgument", "Draw a box around one part: this box is too small.");
  const [cu, cv] = [box.x + box.width / 2, box.y + box.height / 2];
  const inside = itemsOf(job, now())
    .map((item) => ({ item, at: toPixel(item.x, item.y) }))
    .filter(({ at }) => at[0] >= box.x && at[0] <= box.x + box.width && at[1] >= box.y && at[1] <= box.y + box.height)
    .sort((a, b) => Math.hypot(a.at[0] - cu, a.at[1] - cv) - Math.hypot(b.at[0] - cu, b.at[1] - cv))[0];
  const id = Math.max(0, ...job.parts.map((p) => p.id)) + 1;
  const scale = job.imageSize ? SCENE.width / job.imageSize[0] : 1;
  const base = { id, name: `Part ${id}`, color: COLORS[(id - 1) % COLORS.length], tolerance: 0.25, enabled: true };
  if (!inside) {
    const part: VisionPart = {
      ...base,
      finder: { kind: "brightness", brighter: true, threshold: 0.5 },
      shape: "any",
      width: Math.min(box.width, box.height) / scale,
      length: Math.max(box.width, box.height) / scale,
      sizeMm: null,
      taughtAt: { u: cu / scale, v: cv / scale, angle: box.width >= box.height ? 0 : 90 },
    };
    return { part, found: 0, quality: "poor" };
  }
  if (box.by === "shape") return teachShape(job, box, inside.item, inside.at, base);
  const size = sizePx(inside.item);
  const part: VisionPart = {
    ...base,
    finder: finderFor(inside.item.color),
    shape: inside.item.shape.kind === "disc" ? "circle" : "any",
    width: size.width / scale,
    length: size.length / scale,
    // Calibrated: the size on the table too, as the core measures it.
    sizeMm: calibrated(cameraOf(job)) ? [size.width * SCENE.mmPerPx, size.length * SCENE.mmPerPx] : null,
    taughtAt: { u: inside.at[0] / scale, v: inside.at[1] / scale, angle: 0 },
  };
  const like = find({ ...job, parts: [part] });
  const found = like.filter((f) => !f.unclear).length;
  return { part, found, quality: found > 0 ? "good" : "poor", like };
}

/** The sample taught by its outline, as the core does it, with a grey picture of it where there is a canvas. */
function teachShape(
  job: VisionJob,
  box: TeachBox,
  item: SceneItem,
  at: [number, number],
  base: Pick<VisionPart, "id" | "name" | "color" | "tolerance" | "enabled">,
): TeachProposal {
  const scale = job.imageSize ? SCENE.width / job.imageSize[0] : 1;
  const ignore = box.ignore ?? [];
  const edges = outlineOf(item, ignore);
  if (edges.length < 20) fail("invalidArgument", "No outline was found in this box: draw it around one part, with its edges inside.");
  const size = sizePx(item);
  const turns = turnsOf(item);
  const angle = turns === 0 ? 0 : fold(angleOnScreen(item.angle));
  const model: ShapeModel = {
    sample: sampleOf(box),
    pixel: 1 / scale,
    area: { x: 0, y: 0, width: box.width, height: box.height },
    ignore: ignore.map((r) => ({ ...r, x: r.x - box.x, y: r.y - box.y })),
    contrast: 20,
    centre: [at[0] - box.x, at[1] - box.y],
    angle,
    turns,
  };
  const part: VisionPart = {
    ...base,
    finder: { kind: "shape", minScore: 0.7 },
    shape: turns === 0 ? "circle" : "any",
    width: size.width / scale,
    length: size.length / scale,
    sizeMm: calibrated(cameraOf(job)) ? [size.width * SCENE.mmPerPx, size.length * SCENE.mmPerPx] : null,
    taughtAt: { u: at[0] / scale, v: at[1] / scale, angle },
    model,
  };
  const like = find({ ...job, parts: [part] });
  const found = like.filter((f) => !f.unclear).length;
  return { part, found, quality: found === 0 ? "poor" : edges.length >= 60 ? "good" : "fair", edges, like };
}

function practice(belt: boolean): VisionJob {
  return putJob(practiceJob(belt));
}

/** The practice job, not saved yet. */
function practiceJob(belt: boolean): VisionJob {
  const name = belt ? BELT_PRACTICE_JOB : PRACTICE_JOB;
  const camera = belt ? SIM_BELT_CAMERA : SIM_CAMERA;
  const existing = store().jobs.find((j) => j.name === name);
  // Parts are taught on the table: the belt carries the same kinds.
  const job: VisionJob = {
    id: existing?.id ?? "",
    name,
    camera: SIM_CAMERA,
    imageSize: [SCENE.width, SCENE.height],
    region: null,
    parts: [],
    output: { list: "Parts", order: "nearestRobot", maxParts: null },
    belt: null,
  };
  const seen = new Set<string>();
  for (const item of SCENE_ITEMS.filter((i) => !i.touching)) {
    if (seen.has(item.name)) continue;
    seen.add(item.name);
    const [u, v] = toPixel(item.x, item.y);
    const half = sizePx(item).length / 2 + 12;
    const proposal = teach(job, { x: u - half, y: v - half, width: 2 * half, height: 2 * half });
    job.parts.push({ ...proposal.part, name: item.name });
  }
  calibratePractice(camera);
  if (belt) {
    job.camera = camera;
    job.belt = { velocity: [practiceBeltSpeed(), 0], encoder: null, encoderScale: 1 };
    job.output = { list: "BeltParts", order: "firstToLeave", maxParts: null };
  }
  return job;
}

/** Calibrates a practice camera on four marks of the table, as the core's practice does. */
function calibratePractice(camera: string) {
  const corners: [number, number][] = [
    [-60, -40],
    [60, -40],
    [60, 40],
    [-60, 40],
  ];
  putCalibration(camera, {
    points: corners.map((robot) => ({ image: toPixel(robot[0], robot[1]), robot, check: false })),
    mirrored: false,
    robot: null,
    imageSize: [SCENE.width, SCENE.height],
    board: null,
    fit: null,
    updatedMs: null,
  });
}

/**
 * The checking practice: the blue bar taught by its shape, its length, one end and its surface
 * checked. One of the three bars is scratched and fails its surface check.
 */
function practiceChecks(): VisionJob {
  calibratePractice(SIM_CAMERA);
  const existing = store().jobs.find((j) => j.name === CHECKS_PRACTICE_JOB);
  const job: VisionJob = {
    id: existing?.id ?? "",
    name: CHECKS_PRACTICE_JOB,
    camera: SIM_CAMERA,
    imageSize: [SCENE.width, SCENE.height],
    region: null,
    parts: [],
    output: { list: "Bars", order: "nearestRobot", maxParts: null },
    belt: null,
  };
  const item = SCENE_ITEMS.find((i) => i.name === "Blue bar" && !i.scratched)!;
  const [u, v] = toPixel(item.x, item.y);
  const half = sizePx(item).length / 2 + 12;
  const proposal = teach(job, { x: u - half, y: v - half, width: 2 * half, height: 2 * half, by: "shape" });
  const model = proposal.part.model!;
  const size = sizePx(item);
  // Sample pixels along the bar and across it.
  const a = (model.angle * Math.PI) / 180;
  const at = (along: number, across: number): [number, number] => [
    round1(model.centre[0] + along * Math.cos(a) + across * Math.sin(a)),
    round1(model.centre[1] - along * Math.sin(a) + across * Math.cos(a)),
  ];
  const end = at(size.length / 2 - 14, 0);
  const lengthMm = size.length * SCENE.mmPerPx;
  job.parts.push({
    ...proposal.part,
    name: "Blue bar",
    finder: { kind: "shape", minScore: 0.6 },
    checks: [
      { id: 1, name: "Length", kind: { type: "distance", from: at(-size.length / 2 - 12, 0), to: at(size.length / 2 + 12, 0) }, min: lengthMm - 0.5, max: lengthMm + 0.5, enabled: true },
      { id: 2, name: "End", kind: { type: "present", area: { x: end[0] - 10, y: end[1] - 10, width: 20, height: 20 } }, min: 70, max: null, enabled: true },
      { id: 3, name: "Surface", kind: { type: "compare", area: null, threshold: 40 }, min: null, max: 1, enabled: true },
    ],
  });
  return putJob(job);
}

/** A line of text taught from a box round it, as the core does: a new part reading its format, or more characters for `box.part`. */
function teachText(job: VisionJob, box: TeachBox): TeachProposal {
  const text = (box.text ?? "").trim();
  if (!text) fail("invalidArgument", "Type what the line in the box says.");
  if (box.width < 12 || box.height < 8) fail("invalidArgument", "Draw a box around one line of text: this box is too small.");
  const inBox = (u: number, v: number) => u >= box.x && u <= box.x + box.width && v >= box.y && v <= box.y + box.height;
  const lines =
    job.camera === SIM_TEXT_CAMERA
      ? TEXT_LABELS.flatMap((label) => label.lines.map((line, n) => ({ line, at: textLineOnScreen(label, n), scratched: n === 1 && label.scratched })))
          .filter((l) => l.line && inBox(l.at.u, l.at.v))
      : [];
  if (!lines.length) fail("invalidArgument", "No text in the box.");
  if (lines.length > 1) fail("invalidArgument", `${lines.length} lines were found in the box: draw it round one line, with nothing else in it.`);
  const [{ line, at, scratched }] = lines;
  if (scratched) fail("invalidArgument", "This line is too damaged to learn from: draw the box round a clean one.");
  const wanted = [...text].filter((c) => c !== " ");
  const has = [...line].filter((c) => c !== " ");
  if (wanted.join("") !== has.join(""))
    fail("invalidArgument", `${has.length} characters were found in the box, the text has ${wanted.length}: draw the box round one line, with nothing else in it, and type exactly what it says.`);
  const scale = job.imageSize ? SCENE.width / job.imageSize[0] : 1;
  const existing = box.part != null ? job.parts.find((p) => p.id === box.part && p.finder.kind === "text") : undefined;
  if (box.part != null && !existing) fail("invalidArgument", "That part does not read text.");
  const id = existing?.id ?? Math.max(0, ...job.parts.map((p) => p.id)) + 1;
  const glyphs = [...(existing?.font?.glyphs ?? [])];
  for (const ch of new Set(wanted)) if (!glyphs.some((g) => g.ch === ch)) glyphs.push({ ch, cells: "8".repeat(12 * 16) });
  const part: VisionPart = {
    ...(existing ?? {
      id,
      name: `Text ${id}`,
      color: COLORS[(id - 1) % COLORS.length],
      finder: { kind: "text", format: suggestFormat(text), minScore: 0.75 },
      shape: "any",
      tolerance: 0.25,
      sizeMm: null,
      enabled: true,
    }),
    width: at.height / scale,
    length: Math.max(box.width, box.height) / scale,
    font: { height: at.height / scale, dark: true, glyphs },
  };
  const found = textsFound(job, [part], () => true, undefined).length;
  return { part, found, quality: found > 0 ? "good" : "poor" };
}

/** The text practice: the labels camera, one part reading lot numbers and one reading dates, from one font. */
function practiceText(): VisionJob {
  calibratePractice(SIM_TEXT_CAMERA);
  const existing = store().jobs.find((j) => j.name === TEXT_PRACTICE_JOB);
  const height = (7 * 0.75) / SCENE.mmPerPx;
  const glyphs = [..."LOT4471-BEXP20273185629AC"]
    .filter((c, i, all) => all.indexOf(c) === i)
    .map((ch) => ({ ch, cells: "8".repeat(12 * 16) }));
  const reader = (id: number, name: string, color: string, format: string): VisionPart => ({
    id,
    name,
    color,
    finder: { kind: "text", format, minScore: 0.75 },
    shape: "any",
    width: height,
    length: 0,
    tolerance: 0.25,
    sizeMm: null,
    enabled: true,
    font: { height, dark: true, glyphs },
  });
  return putJob({
    id: existing?.id ?? "",
    name: TEXT_PRACTICE_JOB,
    camera: SIM_TEXT_CAMERA,
    imageSize: [SCENE.width, SCENE.height],
    region: null,
    parts: [reader(1, "Lot", "#22c55e", "LOT 9999-A"), reader(2, "Expiry", "#3b82f6", "EXP 9999-99-99")],
    output: { list: "Labels", order: "nearestRobot", maxParts: null },
    belt: null,
  });
}

/** The codes practice: the labels camera, one part for square codes and one for barcodes. */
function practiceCodes(): VisionJob {
  calibratePractice(SIM_CODES_CAMERA);
  const existing = store().jobs.find((j) => j.name === CODES_PRACTICE_JOB);
  const reader = (id: number, name: string, color: string, kinds: CodeKind[]): VisionPart => ({
    id,
    name,
    color,
    finder: { kind: "code", kinds },
    shape: "any",
    width: 0,
    length: 0,
    tolerance: 0.25,
    sizeMm: null,
    enabled: true,
  });
  return putJob({
    id: existing?.id ?? "",
    name: CODES_PRACTICE_JOB,
    camera: SIM_CODES_CAMERA,
    imageSize: [SCENE.width, SCENE.height],
    region: null,
    parts: [
      reader(1, "Square codes", "#22c55e", ["qr", "dataMatrix"]),
      reader(2, "Barcodes", "#3b82f6", ["code128", "ean13", "upcA", "code39"]),
    ],
    output: { list: "Codes", order: "nearestRobot", maxParts: null },
    belt: null,
  });
}

/** The boxes of the mock's practice bin: where they lie, their top, and why one may not be taken. */
const MOCK_PILE: { x: number; y: number; z: number; angle: number; tilt?: number; lean?: number; unclear?: Unclear }[] = [
  { x: -14, y: 41, z: -355, angle: -74 },
  { x: -63, y: -21, z: -355, angle: -25 },
  { x: -58.5, y: 15, z: -370, angle: -24 },
  { x: 57.5, y: -3, z: -370, angle: -7 },
  { x: 14, y: -13.5, z: -385, angle: 26 },
  { x: -22, y: -48, z: -385, angle: 64 },
  { x: 35, y: 53, z: -385, angle: -6 },
  { x: 79, y: -54, z: -385, angle: 55 },
  { x: -51, y: -28, z: -370, angle: 73, unclear: "covered" },
  { x: 60, y: 19, z: -385, angle: -8, unclear: "covered" },
  { x: 95, y: 30, z: -377, angle: 90, tilt: 34, lean: -90 },
];
const BIN_BOX = [40, 25];

/** The mock's practice bin as the depth camera shows it: higher boxes lighter. */
function binPicture(): SceneItem[] {
  const shade = (z: number): [number, number, number] => {
    const t = Math.min(1, Math.max(0, (z + 400) / 50));
    return [Math.round(30 + 200 * t), Math.round(90 + 140 * t), Math.round(140 - 40 * t)];
  };
  const wall = (x: number, y: number, l: number, w: number): SceneItem => ({
    name: "Wall",
    shape: { kind: "bar", length: l, width: w },
    x,
    y,
    angle: 0,
    color: [240, 236, 120],
    touching: false,
  });
  return [
    wall(0, 83, 232, 6),
    wall(0, -83, 232, 6),
    wall(113, 0, 6, 172),
    wall(-113, 0, 6, 172),
    ...[...MOCK_PILE]
      .sort((a, b) => a.z - b.z)
      .map((b) => ({
        name: "Box",
        shape: { kind: "bar" as const, length: BIN_BOX[0], width: BIN_BOX[1] },
        x: b.x,
        y: b.y,
        angle: b.angle,
        color: shade(b.z),
        touching: false,
      })),
  ];
}

/** The parts the mock's bin job finds: the boxes on top, highest first. */
function binFound(job: VisionJob): FoundPart[] {
  const part = job.parts.find((p) => p.enabled && p.finder.kind === "top");
  if (!part || !job.bin) return [];
  const calibrated = job.bin.fit !== null;
  return [...MOCK_PILE]
    .map((b) => {
      const tilt = b.tilt ?? 0;
      const steep = job.bin?.maxTilt != null && tilt > job.bin.maxTilt;
      return { ...b, tilt, unclear: b.unclear ?? (steep ? ("tilted" as const) : undefined) };
    })
    .sort((a, b) => Number(Boolean(a.unclear)) - Number(Boolean(b.unclear)) || b.z - a.z)
    .map((b) => {
      const [u, v] = toPixel(b.x, b.y);
      return {
        part: part.id,
        name: part.name,
        u,
        v,
        width: BIN_BOX[1] / SCENE.mmPerPx,
        length: BIN_BOX[0] / SCENE.mmPerPx,
        angle: fold(angleOnScreen(b.angle)),
        anglePeriod: 180,
        score: 0.97,
        unclear: b.unclear ?? null,
        x: calibrated ? b.x : null,
        y: calibrated ? b.y : null,
        z: calibrated ? b.z : null,
        tilt: b.tilt,
        lean: b.lean ?? 0,
        widthMm: calibrated ? BIN_BOX[1] : null,
        lengthMm: calibrated ? BIN_BOX[0] : null,
        angleRobot: calibrated ? b.angle : null,
      };
    });
}

/** The bin practice: the mock's bin, its boxes found by the size of their top, the depth camera calibrated. */
function practiceBin(): VisionJob {
  const existing = store().jobs.find((j) => j.name === BIN_PRACTICE_JOB);
  // Spots on the bin's floor near its corners, inside the mock's picture (the core touches the rim).
  const corner = (x: number, y: number): DepthPoint => ({
    pixel: toPixel(x, y),
    camera: [x, -y, 460],
    robot: [x, y, -400],
  });
  return putJob({
    id: existing?.id ?? "",
    name: BIN_PRACTICE_JOB,
    camera: SIM_BIN_CAMERA,
    imageSize: [SCENE.width, SCENE.height],
    region: null,
    parts: [{ ...topPart(1, "Box", "#f59e0b"), sizeMm: [25, 40] }],
    output: { list: "Bin", order: "highest", maxParts: null },
    belt: null,
    bin: { ...defaultBin(), width: 160, length: 220, maxTilt: 30, points: [corner(-90, -60), corner(90, -60), corner(90, 60), corner(-90, 60)] },
  });
}

/**
 * The shiny and clear practice: the practice parts with their glare left out, and on a
 * backlight. The mock draws its plain practice table for both; the core draws reflections
 * and clear parts. Gives back the glossy job.
 */
function practiceShiny(): VisionJob {
  const base = practiceJob(false);
  const make = (name: string, camera: string, list: string, light: { glare: boolean; backlight: boolean }) => {
    calibratePractice(camera);
    const existing = store().jobs.find((j) => j.name === name);
    return putJob({ ...base, id: existing?.id ?? "", name, camera, light, output: { ...base.output, list } });
  };
  const glossy = make(GLOSSY_PRACTICE_JOB, SIM_SHINY_CAMERA, "Glossy", { glare: true, backlight: false });
  make(CLEAR_PRACTICE_JOB, SIM_CLEAR_CAMERA, "Clear", { glare: false, backlight: true });
  return glossy;
}

/**
 * The wide table practice: a job on the camera on the arm (calibrated with the robot at
 * Z −340) and one on two cameras side by side. The mock draws its practice table on each
 * camera; the core draws the wide table and lists a part two cameras see once. Gives back
 * the arm job.
 */
function practiceWide(): VisionJob {
  const base = practiceJob(false);
  const make = (name: string, camera: string, list: string, more: string[]) => {
    const existing = store().jobs.find((j) => j.name === name);
    return putJob({ ...base, id: existing?.id ?? "", name, camera, moreCameras: more, output: { ...base.output, list } });
  };
  for (const camera of [SIM_ARM_CAMERA, SIM_LEFT_CAMERA, SIM_RIGHT_CAMERA]) calibratePractice(camera);
  const setup = store().setups.find((s) => s.camera === SIM_ARM_CAMERA);
  if (setup) setup.calibration.onArm = [...PRACTICE_ARM_AT];
  const arm = make(ARM_PRACTICE_JOB, SIM_ARM_CAMERA, "ArmParts", []);
  make(WIDE_PRACTICE_JOB, SIM_LEFT_CAMERA, "WideParts", [SIM_RIGHT_CAMERA]);
  return arm;
}

const round1 = (v: number) => Math.round(v * 10) / 10;

export const visionMock: VisionApi = {
  ...homeMock,
  visionState: async () => {
    const s = store();
    const cameras: CameraInfo[] = [...PRACTICE_CAMERAS.map(([id, name]) => ({ id, name, kind: "simulated" as const })), ...industrial];
    for (const id of s.jobs.flatMap((j) => [...(j.camera ? [j.camera] : []), ...(j.moreCameras ?? [])])) {
      if (cameras.some((c) => c.id === id)) continue;
      const { kind, rest } = readCamera(id);
      const name = kind === "file" || kind === "folder" ? rest.split(/[\\/]/).pop() || rest : rest;
      if (kind === "folder") cameras.push({ id, name, kind, folder: folderPlace(rest) });
      else if (kind === "file" || kind === "network") cameras.push({ id, name, kind });
      else cameras.push({ id, name, kind, missing: true });
    }
    return copy({
      cameras,
      setups: s.setups,
      jobs: s.jobs,
      practiceBoard,
      cameraSettings: s.cameraSettings,
      practiceParts: s.parts.map((p) => p.part),
    });
  },
  visionDetectors: async () => detectorState(),
  visionAllowDetector: async (job) => {
    atTheComputer();
    const { start } = runFor(job);
    approvals.add(startKey(start));
    return detectorState();
  },
  visionCreateDetector: async (job) => {
    atTheComputer();
    const found = jobOf(job);
    if (!found.detector) fail("invalidArgument", `Vision job "${found.name}" finds its parts itself: choose "External detector" first.`);
    const start: DetectorStart = { command: "python3", args: ["detector.py"], folder: "detectors", env: {} };
    const saved = saveJob({ ...found, detector: { ...found.detector, url: null, start } });
    approvals.add(startKey(start));
    return saved;
  },
  visionSaveDetectorSample: async (job) => {
    const found = jobOf(job);
    if (!found.detector) fail("invalidArgument", `Vision job "${found.name}" finds its parts itself: choose "External detector" first.`);
    cameraOf(found);
    const stem = found.name.trim().toLowerCase().replace(/[^\p{L}\p{N}]+/gu, "-").replace(/^-+|-+$/g, "").slice(0, 40) || "picture";
    const n = (samples.get(stem) ?? 0) + 1;
    samples.set(stem, n);
    return `detectors/samples/${stem}-${n}.jpg`;
  },
  visionRunDetector: async (job, on) => {
    const { job: found, start } = runFor(job);
    if (on && !approvals.has(startKey(start))) fail("invalidArgument", "This command is not allowed on this computer yet.");
    const key = `${found.id}\n${startKey(start)}`;
    if (on) held.delete(key);
    else held.add(key);
    return detectorState();
  },
  visionSaveJob: async (job) => saveJob(job),
  visionDeleteJob: async (id) => {
    noneRuns("deleting a vision job");
    const s = store();
    if (!s.jobs.some((j) => j.id === id)) fail("notFound", `vision job ${id} not found`);
    s.jobs = s.jobs.filter((j) => j.id !== id);
    changed();
  },
  visionSetCalibration: async (camera, calibration) => {
    noneRuns("changing a camera's calibration");
    return setCalibration(camera, calibration);
  },
  visionFrame: async (name, options) => {
    await delay(15);
    const own = jobOf(name);
    const camera = options?.camera ?? cameraOf(own);
    if (camera !== own.camera && !own.moreCameras?.includes(camera))
      fail("invalidArgument", `Vision job "${own.name}" does not use the camera ${camera}. Add it in step Image.`);
    // From one of its other cameras the whole picture counts, as in the core.
    const job = camera === own.camera ? own : { ...own, camera, region: null };
    const away = industrial.find((c) => c.id === camera && c.offNetwork);
    if (away)
      fail(
        "notConnected",
        `Camera ${away.name} has address ${away.address}, outside this computer's network ${away.offNetwork}. Give it an address in the camera list (Vision, step Image).`,
      );
    if (!own.imageSize) own.imageSize = [SCENE.width, SCENE.height];
    const calibrated = job.bin ? job.bin.fit !== null : Boolean(store().setups.find((s) => s.camera === camera)?.calibration.fit);
    const at = now();
    const board = practiceBoard && practiceCamera(camera);
    const picture =
      options?.image === false
        ? ""
        : board
          ? renderBoard(tool(), options?.maxWidth)
          : camera === SIM_BELT_CAMERA
          ? renderItems(beltPicture(beltPartsAt(at)), tool(), options?.maxWidth)
          : camera === SIM_CODES_CAMERA
          ? renderCodes(tool(), options?.maxWidth)
          : camera === SIM_TEXT_CAMERA
          ? renderTexts(tool(), options?.maxWidth)
          : camera === SIM_BIN_CAMERA
          ? renderItems(binPicture(), null, options?.maxWidth)
          : camera === SIM_CAMERA && currentBatch()
          ? renderItems(itemsOf(job, at), tool(), options?.maxWidth)
          : renderScene(tool(), options?.maxWidth);
    const looking = options?.detect !== false && !board;
    // The panel still shows the picture when the detector cannot answer.
    const sorted = !looking
      ? { found: [], ignored: [] }
      : job.detector
        ? detectorConnected(job)
          ? detected(job, at)
          : { found: [], ignored: [], problem: NO_DETECTOR(job) }
        : { found: find(job, at), ignored: [] };
    return {
      job: job.id,
      camera,
      frameId: ++frames,
      width: SCENE.width,
      height: SCENE.height,
      jpeg: picture,
      found: sorted.found,
      ignored: sorted.ignored,
      problem: "problem" in sorted ? sorted.problem : null,
      tookMs: 4,
      sharpness: 62,
      clipped: 0,
      calibrated,
      capturedMs: at,
      belt: beltRun(job, at),
    };
  },
  visionBeltPosition: async (name) => beltRun(jobOf(name), now()),
  trackedObjects: async (robot) => {
    await delay(5);
    return trackedLists(robot ?? null, now());
  },
  cellLayout: async (robot) => {
    await delay(5);
    return cellLayout(robot ?? null);
  },
  practiceWorld: async () => practiceWorld(),
  practiceWorldReset: async () => {
    clearBatch();
    return practiceWorld();
  },
  visionTeach: async (name, sample) => {
    await delay(30);
    if (jobOf(name).bin) fail("invalidArgument", "The parts of this job are in a bin: give the size of a part's top in step Parts instead of drawing a sample.");
    return teach(jobOf(name), sample);
  },
  visionLearnCheck: async (name, partId, checkId, at) => {
    await delay(30);
    const job = jobOf(name);
    const part = job.parts.find((p) => p.id === partId);
    if (!part) fail("notFound", `part ${partId} of vision job "${job.name}"`);
    const check = part.checks?.find((c) => c.id === checkId);
    if (part.finder.kind !== "shape" || !check || check.kind.type !== "learned")
      fail("invalidArgument", `Part "${part.name}" has no check learned from good parts with number ${checkId}.`);
    const kind = check.kind;
    const seen = find(job).filter((f) => f.part === partId && !f.unclear);
    const picked = at ? seen.filter((f) => Math.hypot(f.u - at[0], f.v - at[1]) <= Math.max(8, Math.hypot(f.width, f.length) / 2)).slice(0, 1) : seen;
    if (!picked.length)
      fail("invalidArgument", at ? `No "${part.name}" was found there: click the middle of a good one found whole on the picture.` : `No "${part.name}" was found whole on the picture: put a good one under the camera and take a picture.`);
    const look = { parts: (kind.look?.parts ?? 0) + picked.length, mean: kind.look?.mean ?? "", spread: kind.look?.spread ?? "" };
    const learned = { ...check, kind: { ...kind, look } };
    return saveJob({ ...job, parts: job.parts.map((p) => (p.id === partId ? { ...p, checks: p.checks?.map((c) => (c.id === checkId ? learned : c)) } : p)) });
  },
  visionDetect: async (name) => {
    await delay(30);
    const { time: _time, belt: _belt, ...detection } = mockDetect(name);
    return copy(detection);
  },
  visionAddKindExample: async (name, partId, kindName, at) => {
    noneRuns("changing the kinds of a part");
    await delay(30);
    const job = jobOf(name);
    const part = job.parts.find((p) => p.id === partId);
    if (!part) fail("notFound", `part ${partId} of vision job "${job.name}"`);
    const kind = kindName.trim();
    if (!kind) fail("invalidArgument", "Give the kind a name.");
    // Found as the part, whatever its kind.
    const plain = { ...job, parts: job.parts.map((p) => ({ ...p, kinds: null })) };
    const hit = find(plain).find((f) => f.part === partId && !f.unclear && Math.hypot(f.u - at[0], f.v - at[1]) <= Math.max(8, Math.hypot(f.width, f.length) / 2));
    if (!hit) fail("invalidArgument", `No "${part.name}" was found whole there: click the middle of one found on the picture.`);
    const kinds = part.kinds ?? { names: [], samples: [], trained: null, minAgree: 0.66 };
    const known = kinds.names.find((n) => n.toLowerCase() === kind.toLowerCase());
    const next = {
      ...kinds,
      names: known ? kinds.names : [...kinds.names, kind],
      samples: [...kinds.samples, { kind: known ?? kind, features: [] }],
      trained: null,
    };
    return saveJob({ ...job, parts: job.parts.map((p) => (p.id === partId ? { ...p, kinds: next } : p)) });
  },
  visionTrainKinds: async (name, partId) => {
    noneRuns("changing the kinds of a part");
    await delay(30);
    const job = jobOf(name);
    const part = job.parts.find((p) => p.id === partId);
    if (!part) fail("notFound", `part ${partId} of vision job "${job.name}"`);
    const trained = trainKinds(part);
    return saveJob({ ...job, parts: job.parts.map((p) => (p.id === partId ? trained : p)) });
  },
  visionPracticeLayout: async () => ++kindsLayout,
  visionPractice: async (belt, checks, codes, shiny, bin, text, wide, kinds) => {
    noneRuns("making a practice job");
    if (kinds) return practiceKinds();
    if (wide) return practiceWide();
    if (text) return practiceText();
    if (bin) return practiceBin();
    if (shiny) return practiceShiny();
    if (codes) return practiceCodes();
    if (checks) return practiceChecks();
    return practice(belt ?? false);
  },
  visionDepthPoint: async (name, pixel) => {
    const job = jobOf(name);
    if (!isDepthCamera(job.camera)) fail("invalidArgument", `Vision job "${job.name}" has no depth camera.`);
    // A camera 450 mm above the floor, 580 px focal length, looking straight down.
    const d = 450;
    return [((pixel[0] - 320) * d) / 580, ((pixel[1] - 240) * d) / 580, d];
  },
  visionFindBoard: async (camera, spec) => {
    await delay(40);
    // No corner count: the board's size is read from the picture, as the core does.
    const count = spec.cols === 0 && spec.rows === 0;
    if (!(spec.squareMm > 0)) fail("invalidArgument", "Give the board's square size.");
    if (!count && !(spec.cols >= 2 && spec.rows >= 2))
      fail("invalidArgument", "Give the board's inner corners (2 or more each way), or none to have them counted.");
    const shown = practiceBoard && practiceCamera(camera);
    if (!shown && count)
      fail("notFound", "no chessboard shows (0 corners seen): show the whole board, sharp, without glare, with 3 × 3 inner corners or more");
    if (!shown)
      fail("notFound", `only 0 of the ${spec.cols * spec.rows} chessboard corners were found: show the whole board, sharp, without glare`);
    if (!count && (spec.cols !== PRACTICE_BOARD.cols || spec.rows !== PRACTICE_BOARD.rows))
      fail("notFound", "the corners found do not form the chessboard given: check its number of corners");
    // The mock measures in the board's own squares: a wrong square size shows as a board scale far from 1.
    const found = boardCalibration(boardCorners(), { ...spec, cols: PRACTICE_BOARD.cols, rows: PRACTICE_BOARD.rows }, [SCENE.width, SCENE.height]);
    if (!found) fail("invalidArgument", "The corners found do not fit a flat board.");
    return found;
  },
  visionMeasureBelt: async (name, seconds) => {
    const job = jobOf(name);
    const camera = cameraOf(job);
    const s = Math.min(10, Math.max(0.5, seconds ?? 3));
    if (!job.parts.some((p) => p.enabled)) fail("invalidArgument", `Vision job "${job.name}" has no parts to follow yet. Open Vision, step Parts.`);
    if (!calibrated(camera))
      fail("invalidArgument", `The camera of vision job "${job.name}" is not calibrated: the belt speed is measured in robot mm. Open Vision, step Calibration.`);
    if (!practiceCamera(camera) || practiceBoard) fail("invalidArgument", "Too few pictures showed a part: put parts on the running belt, in the picture.");
    await delay(s * 1000);
    // The mock knows its belt; a real measurement differs a little from part to part.
    const moving = camera === SIM_BELT_CAMERA;
    const velocity: [number, number] = moving ? [practiceBeltSpeed() - 0.03, 0.01] : [0, 0];
    return {
      velocity,
      speed: Math.hypot(...velocity),
      spread: moving ? 0.04 : 0,
      tracks: moving ? 3 : 7,
      pictures: Math.round(s * 20),
      seconds: s,
    };
  },
  visionPracticeBoard: async (on) => {
    practiceBoard = on;
    changed();
    return visionMock.visionState();
  },
  visionFindCameras: async () => {
    await delay(800);
    return visionMock.visionState();
  },
  visionSetCameraSettings: async (settings) => {
    if (!settings.camera.trim()) fail("invalidArgument", "Say which camera the settings are for.");
    if (settings.exposureUs != null && !(Number.isFinite(settings.exposureUs) && settings.exposureUs > 0))
      fail("invalidArgument", "The exposure must be more than 0 µs.");
    if (settings.gain != null && !Number.isFinite(settings.gain)) fail("invalidArgument", "The gain must be a number.");
    if (settings.hdr && settings.exposureUs == null && !practiceCamera(settings.camera))
      fail("invalidArgument", "HDR takes three pictures around the exposure set: give the camera an exposure first.");
    const s = store();
    if (settings.simParts)
      checkPracticeLayout(
        settings.camera,
        settings.simParts,
        s.parts.map((p) => p.part),
      );
    if (settings.simSpeed != null) {
      if (settings.camera !== SIM_BELT_CAMERA) fail("invalidArgument", "Only the practice belt has a speed of its own.");
      if (!(settings.simSpeed >= 5 && settings.simSpeed <= 300)) fail("invalidArgument", "The practice belt runs at 5 to 300 mm/s.");
    }
    if (settings.simPlace && !practiceCamera(settings.camera))
      fail("invalidArgument", "Only a practice camera hangs in the practice hall: a real camera is where it is.");
    s.cameraSettings = s.cameraSettings.filter((c) => c.camera !== settings.camera);
    if (!emptySettings(settings))
      s.cameraSettings.push(copy(settings));
    changed();
    return visionMock.visionState();
  },
  visionAddPracticePart: async (name, glbBase64) => {
    const s = store();
    const trimmed = name.trim();
    if (!trimmed) fail("invalidArgument", "Give the part a name.");
    if (trimmed.length > 60) fail("invalidArgument", "A part's name may be at most 60 characters.");
    const read = await measureGlb(glbBase64);
    if (s.parts.some((p) => p.part.name.toLowerCase() === trimmed.toLowerCase()))
      fail("invalidArgument", `The project already has a practice part named "${trimmed}".`);
    await delay(300);
    const id = partId(
      trimmed,
      s.parts.map((p) => p.part),
    );
    s.parts.push({ part: { id, name: trimmed, ...read }, glb: glbBase64.trim() });
    changed();
    return visionMock.visionState();
  },
  visionRemovePracticePart: async (id) => {
    const s = store();
    if (!s.parts.some((p) => p.part.id === id)) fail("notFound", `There is no practice part "${id}". not found`);
    s.parts = s.parts.filter((p) => p.part.id !== id);
    for (const c of s.cameraSettings)
      if (c.simParts) {
        c.simParts.parts = c.simParts.parts.filter((p) => p.part !== id);
        if (!c.simParts.parts.length) c.simParts = null;
      }
    s.cameraSettings = s.cameraSettings.filter((c) => !emptySettings(c));
    changed();
    return visionMock.visionState();
  },
  visionPracticePartFile: async (id) => {
    const found = store().parts.find((p) => p.part.id === id);
    if (!found) fail("notFound", `There is no practice part "${id}". not found`);
    return found.glb;
  },
  visionPracticePartTop: async (id) => {
    const found = store().parts.find((p) => p.part.id === id);
    if (!found) fail("notFound", `There is no practice part "${id}". not found`);
    // The mock draws its outline only: the core draws the model from above.
    const [l, w] = found.part.size;
    const scale = 4;
    const canvas = document.createElement("canvas");
    canvas.width = Math.max(8, Math.round(l * scale));
    canvas.height = Math.max(8, Math.round(w * scale));
    const g = canvas.getContext("2d");
    if (g) {
      g.fillStyle = "#9aa4b2";
      g.fillRect(0, 0, canvas.width, canvas.height);
    }
    return canvas.toDataURL("image/png");
  },
  visionStepFolder: async (camera, by) => {
    if (!camera.startsWith("folder:")) fail("invalidArgument", `Camera "${camera}" is not a folder of pictures.`);
    const dir = camera.slice("folder:".length);
    const count = FOLDER_PICTURES.length;
    folderAt.set(dir, (((folderPlace(dir).at + by) % count) + count) % count);
    return visionMock.visionState();
  },
  visionCameraTakeAddress: async (camera) => {
    const found = industrial.find((c) => c.id === camera);
    if (!found) fail("notFound", `GigE camera "${camera}" not found (search for cameras again)`);
    await delay(600);
    found.address = "192.168.1.204";
    delete found.offNetwork;
    return visionMock.visionState();
  },
};
