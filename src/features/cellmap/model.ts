// The cell around the robot, in the robot's coordinates: what each calibrated camera sees,
// the belt and the way it runs, the window a program waits for parts in, the parts of the
// last picture and the part a program is going for. Pure: everything is worked out from
// what the app already knows (the vision jobs and calibrations, the variables `detect`
// writes, the open program's text). Nothing here asks a device anything. OWNER: ui-cellmap.
import type { Belt, Calibration, CameraSetup, VarEntry, VarValue, VisionJob } from "../../api/types";
import type { Extent } from "../../panels/workspace/geometry";
import { evaluate } from "../paths/programPath";

export type Xy = [number, number];

// ── pixels to robot millimetres ──

/** The ideal pixel of a seen pixel: the core's radial lens model, undone with Newton's method. */
function undistort(p: Xy, lens: [number, number], size: [number, number]): Xy {
  const [k1, k2] = lens;
  if (k1 === 0 && k2 === 0) return p;
  const cx = (size[0] - 1) / 2;
  const cy = (size[1] - 1) / 2;
  const half = Math.max(1, Math.hypot(size[0], size[1]) / 2);
  const dx = p[0] - cx;
  const dy = p[1] - cy;
  const seen = Math.hypot(dx, dy) / half;
  if (seen < 1e-12) return p;
  let r = seen;
  for (let n = 0; n < 60; n++) {
    const r2 = r * r;
    const miss = r * (1 + k1 * r2 + k2 * r2 * r2) - seen;
    const slope = Math.max(0.05, 1 + 3 * k1 * r2 + 5 * k2 * r2 * r2);
    const step = miss / slope;
    r = Math.max(0, r - step);
    if (Math.abs(step) < 1e-14) break;
  }
  const f = r / seen;
  return [cx + dx * f, cy + dy * f];
}

/**
 * Robot position (mm) of a pixel of a frame `frameWidth` wide, the way the core maps it:
 * the frame is scaled to the calibration picture, then the lens, then the matrix. Null
 * while the camera is not calibrated.
 */
export function pixelToRobot(calibration: Calibration, frameWidth: number | null, p: Xy): Xy | null {
  const fit = calibration.fit;
  if (!fit) return null;
  const size = calibration.board && fit.kind === "board" ? calibration.board.imageSize : (calibration.imageSize ?? [0, 0]);
  const scale = frameWidth && size[0] > 0 ? frameWidth / size[0] : 1;
  let q: Xy = [p[0] / scale, p[1] / scale];
  if (fit.lens && size[0] > 0 && size[1] > 0) q = undistort(q, fit.lens, size);
  const m = fit.matrix;
  let w = m[2][0] * q[0] + m[2][1] * q[1] + m[2][2];
  if (Math.abs(w) < 1e-12) w = 1e-12;
  const x = (m[0][0] * q[0] + m[0][1] * q[1] + m[0][2]) / w;
  const y = (m[1][0] * q[0] + m[1][1] * q[1] + m[1][2]) / w;
  return Number.isFinite(x) && Number.isFinite(y) ? [x, y] : null;
}

/** The border of a rectangle of the picture, as a polygon in robot mm (curved by the lens). */
function borderOf(calibration: Calibration, frameWidth: number, x: number, y: number, width: number, height: number): Xy[] | null {
  const STEPS = 6;
  const out: Xy[] = [];
  const sides: [Xy, Xy][] = [
    [[x, y], [x + width, y]],
    [[x + width, y], [x + width, y + height]],
    [[x + width, y + height], [x, y + height]],
    [[x, y + height], [x, y]],
  ];
  for (const [a, b] of sides) {
    for (let n = 0; n < STEPS; n++) {
      const k = n / STEPS;
      const at = pixelToRobot(calibration, frameWidth, [a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k]);
      if (!at) return null;
      out.push(at);
    }
  }
  return out;
}

// ── cameras and belts ──

export interface CellCamera {
  camera: string;
  /** The jobs that look through it, by name. */
  jobs: string[];
  /** The whole picture, robot mm. */
  outline: Xy[];
  /** The areas the jobs look for parts in, when smaller than the picture. */
  regions: Xy[][];
}

export interface CellBelt {
  job: string;
  /** The way the parts ride, unit vector in robot coordinates. */
  direction: Xy;
  /** mm/s; null with an encoder (the belt then runs as fast as it runs). */
  speed: number | null;
  /** The strip the belt carries what the camera sees along, robot mm. */
  band: Xy[];
}

/**
 * The calibration of `camera` made with `robot`: its own, or (for the robot whose coordinates
 * the camera's parts are listed in, `first` of the camera) the camera's first one when that
 * one was made before robots were named. Undefined when there is none with a fit.
 */
function ownCalibration(setups: readonly CameraSetup[], camera: string, robot: string, first: string | null): Calibration | undefined {
  const all = setups.filter((s) => s.camera === camera).map((s) => s.calibration);
  const own = all.find((c) => c.robot === robot) ?? (all[0] && all[0].robot == null && (first === null || first === robot) ? all[0] : undefined);
  return own?.fit ? own : undefined;
}

/** The camera → robot mapping a job uses for this robot; undefined when it has none. */
function calibrationOf(job: VisionJob, setups: readonly CameraSetup[], robot: string): Calibration | undefined {
  return job.camera ? ownCalibration(setups, job.camera, robot, null) : undefined;
}

const unit = (v: Xy): Xy | null => {
  const length = Math.hypot(v[0], v[1]);
  return length > 1e-9 ? [v[0] / length, v[1] / length] : null;
};

/**
 * The strip a belt carries the camera's picture along: as wide as the picture across the
 * belt, from the picture (or the robot's reach, whichever comes first) to past the reach,
 * and past the reach of the other robots of the cell (`others`: where they stand).
 */
export function beltBand(direction: Xy, outline: readonly Xy[], reach: number, limit: number, others: readonly Xy[] = []): Xy[] {
  const [ux, uy] = direction;
  const across = outline.map((p) => -p[0] * uy + p[1] * ux);
  const along = outline.map((p) => p[0] * ux + p[1] * uy);
  const stands = others.map((p) => p[0] * ux + p[1] * uy);
  const low = Math.min(...across);
  const high = Math.max(...across);
  const from = Math.max(-limit, Math.min(...along, -reach, ...stands.map((a) => a - reach)));
  const to = Math.min(limit, Math.max(...along, reach, ...stands.map((a) => a + reach)));
  const at = (a: number, c: number): Xy => [a * ux - c * uy, a * uy + c * ux];
  return [at(from, low), at(to, low), at(to, high), at(from, high)];
}

/** Jobs of this robot that have a camera without a calibration: they cannot be drawn. */
export function uncalibrated(jobs: readonly VisionJob[], setups: readonly CameraSetup[]): string[] {
  return jobs.filter((job) => job.camera && !setups.find((s) => s.camera === job.camera)?.calibration.fit).map((job) => job.name);
}

export function camerasAndBelts(
  jobs: readonly VisionJob[],
  setups: readonly CameraSetup[],
  robot: string,
  reach: number,
  limit: number,
  others: readonly Xy[] = [],
): { cameras: CellCamera[]; belts: CellBelt[] } {
  const cameras: CellCamera[] = [];
  const belts: CellBelt[] = [];
  for (const job of jobs) {
    if (!job.camera) continue;
    const calibration = calibrationOf(job, setups, robot);
    if (!calibration) continue;
    const size = job.imageSize ?? calibration.imageSize;
    if (!size || size[0] <= 0 || size[1] <= 0) continue;
    const outline = borderOf(calibration, size[0], 0, 0, size[0], size[1]);
    if (!outline) continue;
    let camera = cameras.find((c) => c.camera === job.camera);
    if (!camera) {
      camera = { camera: job.camera, jobs: [], outline, regions: [] };
      cameras.push(camera);
    }
    camera.jobs.push(job.name);
    const r = job.region;
    if (r && (r.x > 0 || r.y > 0 || r.width < size[0] || r.height < size[1])) {
      const region = borderOf(calibration, size[0], r.x, r.y, r.width, r.height);
      if (region) camera.regions.push(region);
    }
    // The belt's velocity is in the coordinates of the camera's first calibration: turned
    // into this robot's when it has a calibration of its own.
    const listed = setups.find((s) => s.camera === job.camera)?.calibration;
    const turn = listed && listed !== calibration && listed.fit ? affineBetween(listed, calibration) : null;
    const velocity: Xy | null = job.belt ? (turn ? turnBy(turn.turn, job.belt.velocity) : job.belt.velocity) : null;
    const direction = velocity ? unit(velocity) : null;
    if (job.belt && direction) {
      belts.push({
        job: job.name,
        direction,
        speed: job.belt.encoder ? null : Math.hypot(job.belt.velocity[0], job.belt.velocity[1]),
        band: beltBand(direction, outline, reach, limit, others),
      });
    }
  }
  return { cameras, belts };
}

// ── where the other robots stand ──

/**
 * Where something with coordinates of its own (another robot) lies in this robot's: the
 * point its origin is at, and how far its X axis is turned from this robot's, degrees.
 */
export interface Placement {
  x: number;
  y: number;
  turn: number;
}

const turnBy = (degrees: number, v: readonly [number, number]): Xy => {
  const a = (degrees * Math.PI) / 180;
  return [Math.cos(a) * v[0] - Math.sin(a) * v[1], Math.sin(a) * v[0] + Math.cos(a) * v[1]];
};

/** A point of the placed thing, in this robot's coordinates. */
export function placed(place: Placement, p: readonly [number, number]): Xy {
  const [x, y] = turnBy(place.turn, p);
  return [x + place.x, y + place.y];
}

/**
 * Where `from`'s coordinates lie in `to`'s, two calibrations of one camera made with two
 * robots: fitted over the picture (two robots' frames on one plane differ by a turn and a
 * shift). Null when either has no fit or they disagree too much to be one plane.
 */
export function affineBetween(from: Calibration, to: Calibration): Placement | null {
  const size = to.imageSize ?? from.imageSize ?? to.board?.imageSize ?? from.board?.imageSize;
  if (!size || size[0] < 2 || size[1] < 2) return null;
  const pairs: [Xy, Xy][] = [];
  for (let i = 0; i < 7; i++) {
    for (let j = 0; j < 7; j++) {
      const pixel: Xy = [size[0] * (0.1 + (0.8 * i) / 6), size[1] * (0.1 + (0.8 * j) / 6)];
      const p = pixelToRobot(from, size[0], pixel);
      const q = pixelToRobot(to, size[0], pixel);
      if (p && q) pairs.push([p, q]);
    }
  }
  if (pairs.length < 3) return null;
  const n = pairs.length;
  const mean: Xy = [pairs.reduce((a, [p]) => a + p[0], 0) / n, pairs.reduce((a, [p]) => a + p[1], 0) / n];
  let [sxx, sxy, syy] = [0, 0, 0];
  for (const [p] of pairs) {
    const [x, y] = [p[0] - mean[0], p[1] - mean[1]];
    sxx += x * x;
    sxy += x * y;
    syy += y * y;
  }
  const det = sxx * syy - sxy * sxy;
  if (Math.abs(det) < 1e-9) return null;
  const rows = [0, 1].map((k) => {
    let [sxt, syt, st] = [0, 0, 0];
    for (const [p, q] of pairs) {
      const [x, y] = [p[0] - mean[0], p[1] - mean[1]];
      sxt += x * q[k];
      syt += y * q[k];
      st += q[k];
    }
    const a = (sxt * syy - syt * sxy) / det;
    const b = (syt * sxx - sxt * sxy) / det;
    return [a, b, st / n - a * mean[0] - b * mean[1]];
  });
  // A turn, not a mirror: the frames of two robots looking down at one table.
  if (rows[0][0] * rows[1][1] - rows[0][1] * rows[1][0] <= 0) return null;
  return { x: rows[0][2], y: rows[1][2], turn: (Math.atan2(rows[1][0], rows[0][0]) * 180) / Math.PI };
}

/**
 * Where each other robot stands in `robot`'s coordinates, worked out from a camera both are
 * calibrated with. `robots` in the project's order: the first one's coordinates are those of
 * a camera's first calibration made before robots were named. Robots without a camera in
 * common with `robot` are left out.
 */
export function placementsOf(setups: readonly CameraSetup[], robots: readonly string[], robot: string): Record<string, Placement> {
  const out: Record<string, Placement> = {};
  const first = robots[0] ?? null;
  const cameras = [...new Set(setups.map((s) => s.camera))];
  for (const other of robots) {
    if (other === robot) continue;
    for (const camera of cameras) {
      const here = ownCalibration(setups, camera, robot, first);
      const there = ownCalibration(setups, camera, other, first);
      if (!here || !there || here === there) continue;
      const place = affineBetween(there, here);
      if (place) {
        out[other] = place;
        break;
      }
    }
  }
  return out;
}

/**
 * The belts of jobs without a camera (places a sensor's program puts on the list): drawn
 * where their places are, across the belt as wide as they lie, along it through the cell
 * (twice the reach each way).
 * Their places are in the coordinates of the project's first robot: `first` is where those
 * lie in this robot's (null: this robot is the first one). A belt with no place on its list
 * yet is not drawn: nothing says where it runs.
 */
export function beltsWithoutCamera(
  jobs: readonly VisionJob[],
  vars: Record<string, VarEntry>,
  first: Placement | null,
  reach: number,
  limit: number,
  others: readonly Xy[] = [],
): CellBelt[] {
  const MARGIN = 40;
  const belts: CellBelt[] = [];
  for (const job of jobs) {
    if (job.camera || !job.belt) continue;
    const velocity: Xy = first ? turnBy(first.turn, job.belt.velocity) : [job.belt.velocity[0], job.belt.velocity[1]];
    const direction = unit(velocity);
    if (!direction) continue;
    const list = Object.values(vars).find((v) => v.name.toLowerCase() === job.output.list.toLowerCase())?.value;
    if (list?.type !== "map") continue;
    const outline: Xy[] = [];
    for (const [key, row] of Object.entries(list.value)) {
      if (!/^\d+$/.test(key) || row.type !== "map") continue;
      const [x, y] = [num(row.value.X), num(row.value.Y)];
      if (x === null || y === null) continue;
      const half = Math.max(num(row.value.W) ?? 0, num(row.value.L) ?? 0) / 2 + MARGIN;
      const at = first ? placed(first, [x, y]) : ([x, y] as Xy);
      // Only how wide the places lie across the belt counts: along it the band runs through
      // the cell wherever the places have got to, so it stays put while they ride.
      const across = -at[0] * direction[1] + at[1] * direction[0];
      for (const c of [across - half, across + half]) outline.push([-direction[1] * c, direction[0] * c]);
    }
    if (outline.length === 0) continue;
    belts.push({
      job: job.name,
      direction,
      speed: job.belt.encoder ? null : Math.hypot(velocity[0], velocity[1]),
      band: beltBand(direction, outline, 2 * reach, limit, others),
    });
  }
  return belts;
}

// ── the pick window of the open program ──

export interface PickWindow {
  axis: "X" | "Y";
  from: number;
  to: number;
}

const WAIT = /waitForPart\s*\(\s*"[^"]*"\s*,\s*"([XY])"\s*,([^,]+),([^)]+)\)/i;
const ASSIGN = /^#([A-Za-z_][\w.]*)\s*=(?!=)(.*)$/;

/** A line without its comment (a `;` inside a text is not one). */
function code(line: string): string {
  let quoted = false;
  for (let n = 0; n < line.length; n++) {
    if (line[n] === '"') quoted = !quoted;
    else if (line[n] === ";" && !quoted) return line.slice(0, n);
  }
  return line;
}

/**
 * The windows a program waits for belt parts in: its `waitForPart` lines, their two ends
 * written as numbers or with variables the text sets before (or the project holds: `numbers`).
 * A window whose ends are only known while the program runs is left out.
 */
export function pickWindows(source: string, numbers: ReadonlyMap<string, number> = new Map()): PickWindow[] {
  const out: PickWindow[] = [];
  const env = new Map(numbers);
  for (const line of source.split("\n")) {
    const text = code(line).trim();
    const m = WAIT.exec(text);
    if (m) {
      const [from, to] = [evaluate(m[2].trim(), env), evaluate(m[3].trim(), env)];
      const window: PickWindow | null = from === null || to === null ? null : { axis: m[1].toUpperCase() as "X" | "Y", from, to };
      if (window && !out.some((w) => w.axis === window.axis && w.from === window.from && w.to === window.to)) out.push(window);
    }
    const assign = ASSIGN.exec(text);
    if (assign) {
      const value = evaluate(assign[2].trim(), env);
      if (value === null) env.delete(assign[1]);
      else env.set(assign[1], value);
    }
  }
  return out;
}

/** Cut a polygon to `min ≤ coordinate ≤ max` along one axis (0 = X, 1 = Y). */
function clip(polygon: readonly Xy[], axis: 0 | 1, min: number, max: number): Xy[] {
  const half = (points: readonly Xy[], keep: (v: number) => boolean, edge: number): Xy[] => {
    const out: Xy[] = [];
    points.forEach((p, n) => {
      const q = points[(n + 1) % points.length];
      const [pin, qin] = [keep(p[axis]), keep(q[axis])];
      if (pin) out.push(p);
      if (pin !== qin) {
        const k = (edge - p[axis]) / (q[axis] - p[axis]);
        out.push([p[0] + (q[0] - p[0]) * k, p[1] + (q[1] - p[1]) * k]);
      }
    });
    return out;
  };
  return half(half(polygon, (v) => v >= min, min), (v) => v <= max, max);
}

/** Where a window lies: the part of each belt inside it, or a strip across the reach without a belt. */
export function windowAreas(window: PickWindow, belts: readonly CellBelt[], reach: number): Xy[][] {
  const axis = window.axis === "X" ? 0 : 1;
  const [min, max] = [Math.min(window.from, window.to), Math.max(window.from, window.to)];
  if (belts.length === 0) {
    const strip: Xy[] = axis === 0 ? [[min, -reach], [max, -reach], [max, reach], [min, reach]] : [[-reach, min], [reach, min], [reach, max], [-reach, max]];
    return [strip];
  }
  return belts.map((belt) => clip(belt.band, axis, min, max)).filter((area) => area.length >= 3);
}

// ── the parts of the last pictures ──

const num = (v: VarValue | undefined): number | null => (v?.type === "number" && Number.isFinite(v.value) ? v.value : null);
const str = (v: VarValue | undefined): string | null => (v?.type === "text" ? v.value : null);
const xyOf = (v: VarValue | undefined): Xy | null => (v?.type === "point3" || v?.type === "point2" ? [v.value.x, v.value.y] : null);

/** A picture of parts that lie still is "now" for this long; after it they are drawn faint: ms. */
export const FRESH_MS = 60_000;

export interface CellPart {
  key: string;
  label: string;
  x: number;
  y: number;
  /** Direction of the long side, degrees counter-clockwise in robot coordinates; null when not known. */
  angle: number | null;
  /** Sides in mm; 0 when not known. */
  width: number;
  length: number;
  /** The outline colour of its kind in the job; null when the job is not known. */
  color: string | null;
  /** Carried by a belt: drawn where it should be now, not where it was seen. */
  moving: boolean;
  /** Seen lying still a while ago: it may not be there any more. */
  old: boolean;
}

export interface CellList {
  list: string;
  /** Parts drawn (those a belt carried out of the drawing are left out). */
  shown: number;
  count: number;
  /** When the picture was taken, ms of the core's clock; null when the list does not say. */
  capturedMs: number | null;
  moving: boolean;
}

export interface Clock {
  /** Now, on the core's clock, ms. */
  now: number;
  /** Encoder positions by device id, as last reported; missing or null when not known. */
  encoders: Record<string, number | null | undefined>;
}

/** Where a part pictured at `at` is now: carried by the belt since the picture. */
function carried(at: Xy, row: Record<string, VarValue>, job: VisionJob | undefined, capturedMs: number | null, clock: Clock): Xy {
  const velocity = xyOf(row.Belt);
  const direction = velocity ? unit(velocity) : null;
  if (!velocity || !direction) return at;
  const belt: Belt | null = job?.belt ?? null;
  const travel = num(row.Travel);
  const encoder = belt?.encoder ? clock.encoders[belt.encoder] : null;
  if (belt && encoder != null && travel !== null) {
    const ridden = encoder * belt.encoderScale - travel;
    return [at[0] + direction[0] * ridden, at[1] + direction[1] * ridden];
  }
  if (capturedMs === null) return at;
  const seconds = Math.max(0, clock.now - capturedMs + (belt?.pictureDelayMs ?? 0)) / 1000;
  return [at[0] + velocity[0] * seconds, at[1] + velocity[1] * seconds];
}

/**
 * The parts of every list `detect` wrote (`#VisionLists.<list>`), where they are now. Parts
 * a belt carried further than `limit` mm from the robot are left out.
 */
export function partsOf(
  vars: Record<string, VarEntry>,
  jobs: readonly VisionJob[],
  clock: Clock,
  limit: number,
  taken: ReadonlySet<string> = new Set(),
): { parts: CellPart[]; lists: CellList[] } {
  const parts: CellPart[] = [];
  const lists: CellList[] = [];
  for (const entry of Object.values(vars)) {
    if (!entry.name.startsWith("VisionLists.") || entry.value.type !== "map") continue;
    const list = entry.name.slice("VisionLists.".length);
    const map = entry.value.value;
    if (str(map.Status) !== "OK") continue;
    const count = num(map.Count) ?? 0;
    const captureNs = num(map.CaptureNs);
    const capturedMs = captureNs !== null && captureNs > 0 ? captureNs / 1e6 : null;
    const info: CellList = { list, shown: 0, count, capturedMs, moving: false };
    for (let n = 0; n < count; n++) {
      const row = map[String(n)];
      if (row?.type !== "map") continue;
      const fields = row.value;
      const [x, y] = [num(fields.X), num(fields.Y)];
      if (x === null || y === null) continue;
      const label = str(fields.Label) ?? "";
      const jobName = str(fields.Job);
      const job = jobs.find((j) => (jobName ? j.name === jobName : j.output.list.toLowerCase() === list.toLowerCase()));
      const moving = unit(xyOf(fields.Belt) ?? [0, 0]) !== null;
      if (moving) info.moving = true;
      const [nx, ny] = carried([x, y], fields, job, capturedMs, clock);
      if (Math.abs(nx) > limit || Math.abs(ny) > limit) continue;
      // The robot went for it: it rides the belt no more (or the program thinks so).
      if (taken.has(`${list}.${n}`)) continue;
      info.shown++;
      parts.push({
        key: `${list}.${n}`,
        label,
        x: nx,
        y: ny,
        angle: num(fields.AngleKnown) === 0 ? null : num(fields.A),
        width: num(fields.W) ?? 0,
        length: num(fields.L) ?? 0,
        color: job?.parts.find((p) => p.name === label)?.color ?? null,
        moving,
        old: !moving && capturedMs !== null && clock.now - capturedMs > FRESH_MS,
      });
    }
    lists.push(info);
  }
  return { parts, lists };
}

export interface CellTarget {
  item: string;
  x: number;
  y: number;
  /** The belt carried it past the window before the robot could go. */
  missed: boolean;
  /** It rides a belt: the mark is carried on from where `waitForPart` saw it. */
  moving: boolean;
}

/**
 * The parts programs are going for (`#VisionItems.<item>`, read with `readDetection`). A part
 * on a belt counts once `waitForPart` has said where it is; it is then carried on from there.
 * `since` is when the programs running now started, on the core's clock (0 when not known).
 */
export function targetsOf(vars: Record<string, VarEntry>, clock: Clock, limit: number, since = 0): CellTarget[] {
  const out: CellTarget[] = [];
  for (const entry of Object.values(vars)) {
    if (!entry.name.startsWith("VisionItems.") || entry.value.type !== "map") continue;
    // Left over from an earlier run: no program is going for it now.
    if (entry.updatedAt < since) continue;
    const fields = entry.value.value;
    if (num(fields.Found) !== 1) continue;
    const [x, y] = [num(fields.X), num(fields.Y)];
    if (x === null || y === null) continue;
    const velocity = xyOf(fields.Belt);
    const moving = velocity !== null && unit(velocity) !== null;
    const missed = num(fields.Missed);
    // Read from the list but not waited for yet: the list already shows where it rides.
    if (moving && missed === null) continue;
    let at: Xy = [x, y];
    if (moving && velocity) {
      const seconds = Math.max(0, clock.now - entry.updatedAt) / 1000;
      at = [x + velocity[0] * seconds, y + velocity[1] * seconds];
    }
    if (Math.abs(at[0]) > limit || Math.abs(at[1]) > limit) continue;
    out.push({ item: entry.name.slice("VisionItems.".length), x: at[0], y: at[1], missed: missed === 1, moving });
  }
  return out;
}

/**
 * The rows of belt lists a program has gone for: `waitForPart` said the part rode into the
 * window in time, so the robot picks it and it is no longer a part riding the belt. Keys as
 * in `CellPart.key`. An item does not say which list it was read from: its row is the one
 * with its number that still looks like it.
 */
export function takenBy(vars: Record<string, VarEntry>): string[] {
  const out: string[] = [];
  const same = (a: VarValue | undefined, b: VarValue | undefined) => num(a) === num(b) && str(a) === str(b);
  for (const item of Object.values(vars)) {
    if (!item.name.startsWith("VisionItems.") || item.value.type !== "map") continue;
    const fields = item.value.value;
    const index = num(fields.Index);
    if (num(fields.Found) !== 1 || num(fields.Missed) !== 0 || index === null) continue;
    for (const entry of Object.values(vars)) {
      if (!entry.name.startsWith("VisionLists.") || entry.value.type !== "map") continue;
      const row = entry.value.value[String(index)];
      if (row?.type !== "map") continue;
      if (["Job", "Type", "Label", "W", "L"].every((field) => same(row.value[field], fields[field]))) {
        out.push(`${entry.name.slice("VisionLists.".length)}.${index}`);
      }
    }
  }
  return out;
}

// ── trays ──

/** A list of places (a tray, a pallet), as the outline around its places. */
export interface CellTray {
  name: string;
  /** The hull of the places, counter-clockwise; one or two points for a list that short. */
  outline: Xy[];
}

/** The convex hull of some points, counter-clockwise (Andrew's monotone chain). */
export function hullOf(points: readonly Xy[]): Xy[] {
  const sorted = [...points].sort((a, b) => a[0] - b[0] || a[1] - b[1]).filter((p, i, all) => i === 0 || p[0] !== all[i - 1][0] || p[1] !== all[i - 1][1]);
  if (sorted.length < 3) return sorted;
  const cross = (o: Xy, a: Xy, b: Xy) => (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0]);
  const half = (list: Xy[]) => {
    const out: Xy[] = [];
    for (const p of list) {
      while (out.length >= 2 && cross(out[out.length - 2], out[out.length - 1], p) <= 0) out.pop();
      out.push(p);
    }
    out.pop();
    return out;
  };
  return [...half(sorted), ...half(sorted.reverse())];
}

/** The lists of places within `limit` mm of the robot, by name. */
export function traysOf(lists: readonly (readonly [string, readonly { x: number; y: number }[]])[], limit: number): CellTray[] {
  const trays: CellTray[] = [];
  for (const [name, places] of lists) {
    const near = places.filter((p) => Math.abs(p.x) <= limit && Math.abs(p.y) <= limit).map((p): Xy => [p.x, p.y]);
    if (near.length > 0) trays.push({ name, outline: hullOf(near) });
  }
  return trays.sort((a, b) => a.name.localeCompare(b.name));
}

// ── what the drawing must show ──

/**
 * The part of the cell the top view shows: the robot's reach, widened to what lies around
 * it, but never further than `limit` mm from the robot (the reach must stay readable).
 */
export function extentOf(reach: number, shapes: readonly (readonly Xy[])[], limit: number): { extent: Extent; cut: boolean } {
  const extent: Extent = { minX: -reach, maxX: reach, minY: -reach, maxY: reach };
  let cut = false;
  const MARGIN = 12;
  for (const shape of shapes) {
    for (const [x, y] of shape) {
      if (Math.abs(x) > limit || Math.abs(y) > limit) cut = true;
      extent.minX = Math.min(extent.minX, Math.max(-limit, x - MARGIN));
      extent.maxX = Math.max(extent.maxX, Math.min(limit, x + MARGIN));
      extent.minY = Math.min(extent.minY, Math.max(-limit, y - MARGIN));
      extent.maxY = Math.max(extent.maxY, Math.min(limit, y + MARGIN));
    }
  }
  return { extent, cut };
}

/** "12 s" or "3 min": how long ago, for the note under the drawing. */
export function ageOf(ms: number): { unit: "s" | "min"; n: number } {
  const seconds = Math.max(0, Math.round(ms / 1000));
  return seconds < 90 ? { unit: "s", n: seconds } : { unit: "min", n: Math.round(seconds / 60) };
}
