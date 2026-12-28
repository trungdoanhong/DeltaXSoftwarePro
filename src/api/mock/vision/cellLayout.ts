// The mock's cell layout: what the core's `cell_layout` gives, worked out the same way (the
// same planes through the cameras, the same strips, belts side by side kept apart), so the
// views look in a plain browser as they do in the app. The views themselves work none of it
// out. OWNER: ui-vision.
import type { BeltDrawing, Calibration, CameraSetup, CellLayout, LayoutBelt, LayoutCamera, PlacedRobot, VarValue, VisionJob } from "../../types";

type Xy = [number, number];

/** A robot's reach when neither its model nor its settings give one, mm (as the core). */
export const USUAL_REACH = 200;
/** Room left on each side of what a belt without a set width carries, mm. */
const MARGIN = 40;
/** Rails and a gap between two belts side by side, mm: what the drawing keeps free. */
export const BELT_GAP = 2 * 18 + 12;
/** A belt is never drawn shorter than this, mm. */
const SHORTEST = 100;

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

/** The border of a rectangle of the picture, robot mm (curved by the lens). */
function borderOf(calibration: Calibration, frameWidth: number, x: number, y: number, width: number, height: number): Xy[] | null {
  const STEPS = 6;
  const out: Xy[] = [];
  const corners: Xy[] = [[x, y], [x + width, y], [x + width, y + height], [x, y + height]];
  for (let i = 0; i < 4; i++) {
    const [a, b] = [corners[i], corners[(i + 1) % 4]];
    for (let n = 0; n < STEPS; n++) {
      const k = n / STEPS;
      const at = pixelToRobot(calibration, frameWidth, [a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k]);
      if (!at) return null;
      out.push(at);
    }
  }
  return out;
}

// ── planes between two robots' coordinates ──

/** An affine map of the plane: rows [a, b, c] for X and Y. */
export type Plane = [[number, number, number], [number, number, number]];

export const applyPlane = (m: Plane, p: readonly [number, number]): Xy => [m[0][0] * p[0] + m[0][1] * p[1] + m[0][2], m[1][0] * p[0] + m[1][1] * p[1] + m[1][2]];
export const turnPlane = (m: Plane, v: readonly [number, number]): Xy => [m[0][0] * v[0] + m[0][1] * v[1], m[1][0] * v[0] + m[1][1] * v[1]];
/** How far the other frame is turned, degrees (the core's mean of where X and Y go). */
export const degreesOf = (m: Plane): number => (Math.atan2(m[1][0] - m[0][1], m[0][0] + m[1][1]) * 180) / Math.PI;

/**
 * The affine map that best takes `from`'s coordinates to `to`'s over the picture both were
 * made on (the core's `plane_between`). Null when either has no fit.
 */
export function planeBetween(from: Calibration, to: Calibration): Plane | null {
  const size = from.imageSize ?? to.imageSize;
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
  const row = (k: 0 | 1): [number, number, number] => {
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
  };
  return [row(0), row(1)];
}

/** The calibrations of every camera, the camera's first one first. */
function byCamera(setups: readonly CameraSetup[]): Map<string, Calibration[]> {
  const out = new Map<string, Calibration[]>();
  for (const s of setups) out.set(s.camera, [...(out.get(s.camera) ?? []), s.calibration]);
  return out;
}

const same = (a: string, b: string) => a.toLowerCase() === b.toLowerCase();

/** A camera's calibration made with `robot`: its own, or the camera's first one made before
 * robots were named when `robot` is the project's first. Only one with a fit. */
function own(all: readonly Calibration[], robot: string, first: string): Calibration | undefined {
  const found = all.find((c, n) => (c.robot != null ? same(c.robot, robot) : n === 0 && same(robot, first)));
  return found?.fit ? found : undefined;
}

/** From `first`'s coordinates to `robot`'s, through the first camera both are calibrated
 * with (the core's `plane_through_cameras`). Null for `first` itself or with none. */
export function planeThroughCameras(setups: readonly CameraSetup[], first: string, robot: string): Plane | null {
  if (same(robot, first)) return null;
  for (const all of byCamera(setups).values()) {
    const [a, b] = [own(all, first, first), own(all, robot, first)];
    if (!a || !b) continue;
    const plane = planeBetween(a, b);
    if (plane) return plane;
  }
  return null;
}

// ── belts ──

const unit = (v: readonly [number, number]): Xy | null => {
  const length = Math.hypot(v[0], v[1]);
  return length > 1e-9 ? [v[0] / length, v[1] / length] : null;
};
const along = (u: Xy, p: Xy) => p[0] * u[0] + p[1] * u[1];
const across = (u: Xy, p: Xy) => -p[0] * u[1] + p[1] * u[0];
const at = (u: Xy, a: number, c: number): Xy => [a * u[0] - c * u[1], a * u[1] + c * u[0]];

function band(u: Xy, outline: readonly Xy[], seen: readonly Xy[], width: number | null, k: number, stands: readonly [Xy, number][], drawn: BeltDrawing | null, origin: Xy): Xy[] {
  const cross = outline.map((p) => across(u, p));
  let [low, high] = [Math.min(...cross), Math.max(...cross)];
  if (width != null && Number.isFinite(width) && width > 0) {
    const middle = (low + high) / 2;
    [low, high] = [middle - width / 2, middle + width / 2];
  }
  let [from, to] = [Infinity, -Infinity];
  for (const p of seen) {
    from = Math.min(from, along(u, p));
    to = Math.max(to, along(u, p));
  }
  for (const [p, r] of stands) {
    from = Math.min(from, along(u, p) - k * r);
    to = Math.max(to, along(u, p) + k * r);
  }
  if (drawn) {
    low += drawn.shift;
    high += drawn.shift;
    const zero = along(u, origin);
    if (drawn.from != null) from = zero + drawn.from;
    if (drawn.to != null) to = zero + drawn.to;
    if (to - from < SHORTEST) {
      if (drawn.from == null) from = to - SHORTEST;
      else to = from + SHORTEST;
    }
  }
  return [at(u, from, low), at(u, to, low), at(u, to, high), at(u, from, high)];
}

function keepApart(belts: LayoutBelt[]) {
  for (let i = 0; i < belts.length; i++) {
    for (let j = i + 1; j < belts.length; j++) {
      const u = belts[i].direction;
      if (Math.abs(u[0] * belts[j].direction[0] + u[1] * belts[j].direction[1]) < 0.99) continue;
      const span = (b: LayoutBelt) => {
        const a = b.band.map((p) => along(u, p));
        const c = b.band.map((p) => across(u, p));
        return [Math.min(...a), Math.max(...a), Math.min(...c), Math.max(...c)];
      };
      const [af, at_, al0, ah0] = span(belts[i]);
      const [bf, bt, bl0, bh0] = span(belts[j]);
      if (Math.max(af, bf) >= Math.min(at_, bt)) continue;
      const aLower = al0 + ah0 <= bl0 + bh0;
      const short = BELT_GAP - (aLower ? bl0 - ah0 : al0 - bh0);
      if (short <= 0) continue;
      const [wa, wb] = [ah0 - al0, bh0 - bl0];
      const [setA, setB] = [belts[i].widthSet, belts[j].widthSet];
      if (setA && setB) continue;
      const [fa, fb] = setA ? [0, 1] : setB ? [1, 0] : [wa / (wa + wb), wb / (wa + wb)];
      const [ga, gb] = [short * fa, short * fb];
      const [al, ah] = aLower ? [al0, ah0 - ga] : [al0 + ga, ah0];
      const [bl, bh] = aLower ? [bl0 + gb, bh0] : [bl0, bh0 - gb];
      belts[i] = { ...belts[i], band: [at(u, af, al), at(u, at_, al), at(u, at_, ah), at(u, af, ah)] };
      belts[j] = { ...belts[j], band: [at(u, bf, bl), at(u, bt, bl), at(u, bt, bh), at(u, bf, bh)] };
    }
  }
}

const num = (v: VarValue | undefined): number | null => (v?.type === "number" && Number.isFinite(v.value) ? v.value : null);

/**
 * The cell in `robot`'s coordinates (null: the project's first robot's), the core's
 * `cell_layout`. `robots` in the project's order with their reach; `list` gives the value of a
 * list by name (the places of the jobs without a camera).
 */
export function cellLayoutOf(
  robots: readonly { id: string; reach: number }[],
  robot: string | null,
  setups: readonly CameraSetup[],
  jobs: readonly VisionJob[],
  list: (name: string) => VarValue | undefined,
): CellLayout {
  const first = robots[0];
  if (!first) return { robot: null, robots: [], cameras: [], belts: [] };
  const me = (robot ? robots.find((r) => same(r.id, robot)) : undefined) ?? first;
  const cameras = byCamera(setups);

  const placed: [PlacedRobot, number][] = [];
  for (const other of robots) {
    if (other.id === me.id) continue;
    for (const all of cameras.values()) {
      const [theirs, mine] = [own(all, other.id, first.id), own(all, me.id, first.id)];
      const plane = theirs && mine ? planeBetween(theirs, mine) : null;
      if (!plane) continue;
      const [x, y] = applyPlane(plane, [0, 0]);
      placed.push([{ id: other.id, x, y, turn: degreesOf(plane) }, other.reach]);
      break;
    }
  }
  const stands: [Xy, number][] = [[[0, 0], me.reach], ...placed.map(([p, r]): [Xy, number] => [[p.x, p.y], r])];

  const outCameras: LayoutCamera[] = [];
  const belts: LayoutBelt[] = [];
  const fromFirst = planeThroughCameras(setups, first.id, me.id);
  for (const job of jobs) {
    const width = job.belt?.width ?? null;
    const drawn = job.belt?.drawn ?? null;
    if (job.camera) {
      const all = cameras.get(job.camera);
      const mine = all ? own(all, me.id, first.id) : undefined;
      if (!all || !mine) continue;
      const size = job.imageSize ?? mine.imageSize;
      if (!size || size[0] <= 0 || size[1] <= 0) continue;
      const outline = borderOf(mine, size[0], 0, 0, size[0], size[1]);
      if (!outline) continue;
      let camera = outCameras.find((c) => c.camera === job.camera);
      if (!camera) {
        camera = { camera: job.camera, jobs: [], outline, regions: [] };
        outCameras.push(camera);
      }
      camera.jobs.push(job.name);
      let carried: Xy[] | null = null;
      const r = job.region;
      if (r && (r.x > 0 || r.y > 0 || r.width < size[0] || r.height < size[1])) {
        const region = borderOf(mine, size[0], r.x, r.y, r.width, r.height);
        if (region) camera.regions.push((carried = region));
      }
      if (!job.belt) continue;
      const listed = all[0];
      const turned = listed !== mine ? planeBetween(listed, mine) : null;
      const velocity = turned ? turnPlane(turned, job.belt.velocity) : job.belt.velocity;
      const u = unit(velocity);
      if (!u) continue;
      const origin: Xy = turned ? applyPlane(turned, [0, 0]) : [0, 0];
      belts.push({
        job: job.name,
        list: job.output.list,
        camera: true,
        direction: u,
        speed: job.belt.encoder ? null : Math.hypot(velocity[0], velocity[1]),
        band: band(u, carried ?? outline, outline, width, 1, stands, drawn, origin),
        widthSet: width != null,
        drawn,
        origin,
      });
    } else if (job.belt) {
      const into = (p: Xy): Xy => (fromFirst ? applyPlane(fromFirst, p) : p);
      const velocity = fromFirst ? turnPlane(fromFirst, job.belt.velocity) : job.belt.velocity;
      const u = unit(velocity);
      const value = list(job.output.list);
      if (!u || value?.type !== "map") continue;
      const outline: Xy[] = [];
      for (const [key, row] of Object.entries(value.value)) {
        if (!/^\d+$/.test(key) || row.type !== "map") continue;
        const [x, y] = [num(row.value.X), num(row.value.Y)];
        if (x === null || y === null) continue;
        const half = Math.max(num(row.value.W) ?? 0, num(row.value.L) ?? 0) / 2 + (width != null ? 0 : MARGIN);
        const c = across(u, into([x, y]));
        outline.push(at(u, 0, c - half), at(u, 0, c + half));
      }
      if (outline.length === 0) continue;
      const origin = into([0, 0]);
      belts.push({
        job: job.name,
        list: job.output.list,
        camera: false,
        direction: u,
        speed: job.belt.encoder ? null : Math.hypot(velocity[0], velocity[1]),
        band: band(u, outline, outline, width, 2, stands, drawn, origin),
        widthSet: width != null,
        drawn,
        origin,
      });
    }
  }
  keepApart(belts);
  return { robot: me.id, robots: placed.map(([p]) => p), cameras: outCameras, belts };
}
