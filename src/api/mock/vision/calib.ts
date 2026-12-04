// Camera → robot fit of the mock backend. The core fits a plane-to-plane mapping from four
// points; the mock stops at skew and scale (an affine fit by least squares), which is exact
// for its own camera, and reports the same numbers the core does. OWNER: ui-vision.
import type { BoardCalibration, BoardSpec, Calibration, CalibrationFit, CalibrationPoint } from "../../types";

type Matrix = number[][];

export function applyMatrix(m: Matrix, u: number, v: number): [number, number] {
  const w = m[2][0] * u + m[2][1] * v + m[2][2] || 1e-12;
  return [(m[0][0] * u + m[0][1] * v + m[0][2]) / w, (m[1][0] * u + m[1][1] * v + m[1][2]) / w];
}

/** Solve a 3 × 3 system; null when it has no single answer. */
function solve3(a: number[][], b: number[]): number[] | null {
  const m = a.map((row, i) => [...row, b[i]]);
  for (let col = 0; col < 3; col++) {
    let pivot = col;
    for (let row = col + 1; row < 3; row++) if (Math.abs(m[row][col]) > Math.abs(m[pivot][col])) pivot = row;
    if (Math.abs(m[pivot][col]) < 1e-9) return null;
    [m[col], m[pivot]] = [m[pivot], m[col]];
    for (let row = 0; row < 3; row++) {
      if (row === col) continue;
      const factor = m[row][col] / m[col][col];
      for (let k = col; k < 4; k++) m[row][k] -= factor * m[col][k];
    }
  }
  return [m[0][3] / m[0][0], m[1][3] / m[1][1], m[2][3] / m[2][2]];
}

function affine(points: CalibrationPoint[]): Matrix | null {
  const n = points.length;
  const cu = points.reduce((s, p) => s + p.image[0], 0) / n;
  const cv = points.reduce((s, p) => s + p.image[1], 0) / n;
  const ata = [
    [0, 0, 0],
    [0, 0, 0],
    [0, 0, 0],
  ];
  const bx = [0, 0, 0];
  const by = [0, 0, 0];
  for (const p of points) {
    // Centred pixels keep the sums small.
    const row = [(p.image[0] - cu) / 100, (p.image[1] - cv) / 100, 1];
    for (let i = 0; i < 3; i++) {
      for (let j = 0; j < 3; j++) ata[i][j] += row[i] * row[j];
      bx[i] += row[i] * p.robot[0];
      by[i] += row[i] * p.robot[1];
    }
  }
  const x = solve3(ata, bx);
  const y = solve3(ata, by);
  if (!x || !y) return null;
  const [a, b, d, e] = [x[0] / 100, x[1] / 100, y[0] / 100, y[1] / 100];
  if (Math.abs(a * e - b * d) < 1e-12) return null;
  return [
    [a, b, x[2] - a * cu - b * cv],
    [d, e, y[2] - d * cu - e * cv],
    [0, 0, 1],
  ];
}

/** Rotation, one scale, shift. Not mirrored: the camera looks down at the table. */
function similarity(points: CalibrationPoint[], mirrored: boolean): Matrix | null {
  const flip = mirrored ? 1 : -1;
  const n = points.length;
  let [zx, zy, wx, wy] = [0, 0, 0, 0];
  for (const p of points) {
    zx += p.image[0] / n;
    zy += (flip * p.image[1]) / n;
    wx += p.robot[0] / n;
    wy += p.robot[1] / n;
  }
  let [re, im, den] = [0, 0, 0];
  for (const p of points) {
    const [a, b] = [p.image[0] - zx, flip * p.image[1] - zy];
    const [c, d] = [p.robot[0] - wx, p.robot[1] - wy];
    re += c * a + d * b;
    im += d * a - c * b;
    den += a * a + b * b;
  }
  if (den < 1e-9) return null;
  const [a, b] = [re / den, im / den];
  if (Math.hypot(a, b) < 1e-9) return null;
  return [
    [a, -b * flip, wx - (a * zx - b * zy)],
    [b, a * flip, wy - (b * zx + a * zy)],
    [0, 0, 1],
  ];
}

export function fitCalibration(points: CalibrationPoint[], mirrored: boolean): CalibrationFit | null {
  const used = points.filter((p) => !p.check);
  if (used.length < 2) return null;
  const rich = used.length >= 3 ? affine(used) : null;
  const matrix = rich ?? similarity(used, mirrored);
  if (!matrix) return null;
  const kind = !rich ? "similarity" : used.length >= 4 ? "homography" : "affine";
  const error = (p: CalibrationPoint) => {
    const [x, y] = applyMatrix(matrix, p.image[0], p.image[1]);
    return Math.hypot(x - p.robot[0], y - p.robot[1]);
  };
  const fitErrors = used.map(error);
  const checks = points.filter((p) => p.check).map(error);
  return {
    kind,
    matrix,
    rmsMm: Math.sqrt(fitErrors.reduce((s, e) => s + e * e, 0) / fitErrors.length),
    maxMm: Math.max(...fitErrors),
    residualsMm: points.map(error),
    checkMaxMm: checks.length ? Math.max(...checks) : null,
    mmPerPx: Math.sqrt(Math.abs(matrix[0][0] * matrix[1][1] - matrix[0][1] * matrix[1][0])),
    lens: null,
    boardScale: null,
  };
}

const multiply = (a: Matrix, b: Matrix): Matrix => a.map((row) => [0, 1, 2].map((j) => row.reduce((s, v, k) => s + v * b[k][j], 0)));

/** The board found at `corners` (pixels, row by row): its pixel → board mm mapping. The mock camera has no lens. */
export function boardCalibration(corners: [number, number][], spec: BoardSpec, imageSize: [number, number]): BoardCalibration | null {
  const points = corners.map((image, i) => ({
    image,
    robot: [(i % spec.cols) * spec.squareMm, Math.floor(i / spec.cols) * spec.squareMm] as [number, number],
    check: false,
  }));
  const matrix = affine(points);
  if (!matrix) return null;
  const xs = corners.map((c) => c[0]);
  const ys = corners.map((c) => c[1]);
  const span = Math.hypot(Math.max(...xs) - Math.min(...xs), Math.max(...ys) - Math.min(...ys));
  return {
    spec,
    imageSize,
    corners,
    lens: [0, 0],
    matrix,
    rmsMm: 0.01,
    maxMm: 0.02,
    mmPerPx: Math.sqrt(Math.abs(matrix[0][0] * matrix[1][1] - matrix[0][1] * matrix[1][0])),
    coverage: span / Math.hypot(imageSize[0], imageSize[1]),
  };
}

/** The board maps pixels onto the table; the points (2 or more) place the table in robot mm. */
function fitOnBoard(board: BoardCalibration, points: CalibrationPoint[]): CalibrationFit | null {
  const onBoard = points.map((p) => ({ ...p, image: applyMatrix(board.matrix, p.image[0], p.image[1]) }));
  const used = onBoard.filter((p) => !p.check);
  if (used.length < 2) return null;
  // Board and robot are both right-handed seen from above: no mirror.
  const place = similarity(used, true);
  if (!place) return null;
  const matrix = multiply(place, board.matrix);
  const error = (p: CalibrationPoint) => {
    const [x, y] = applyMatrix(matrix, p.image[0], p.image[1]);
    return Math.hypot(x - p.robot[0], y - p.robot[1]);
  };
  const fitErrors = points.filter((p) => !p.check).map(error);
  const checks = points.filter((p) => p.check).map(error);
  return {
    kind: "board",
    matrix,
    rmsMm: Math.sqrt(fitErrors.reduce((s, e) => s + e * e, 0) / fitErrors.length),
    maxMm: Math.max(...fitErrors),
    residualsMm: points.map(error),
    checkMaxMm: checks.length ? Math.max(...checks) : null,
    mmPerPx: Math.sqrt(Math.abs(matrix[0][0] * matrix[1][1] - matrix[0][1] * matrix[1][0])),
    lens: board.lens,
    boardScale: Math.hypot(place[0][0], place[1][0]),
  };
}

export function solved(calibration: Calibration): Calibration {
  // Marks that rode the belt go back to where they were when the picture was taken.
  const rode = calibration.points.some((p) => p.beltImage != null && p.beltRobot != null);
  const way = rode ? beltWay(calibration) : null;
  if (rode && !way) return { ...calibration, fit: null };
  // A mark clicked but not touched yet waits: left out, its error shows as 0.
  const waiting = (p: CalibrationPoint) => p.beltImage != null && p.beltRobot == null;
  const points = calibration.points
    .filter((p) => !waiting(p))
    .map((p) =>
      way && p.beltImage != null && p.beltRobot != null
        ? { ...p, robot: [p.robot[0] - way[0] * (p.beltRobot - p.beltImage), p.robot[1] - way[1] * (p.beltRobot - p.beltImage)] as [number, number] }
        : p,
    );
  const fit = calibration.board ? fitOnBoard(calibration.board, points) : fitCalibration(points, calibration.mirrored);
  if (!fit) return { ...calibration, fit: null };
  let k = 0;
  const residualsMm = calibration.points.map((p) => (waiting(p) ? 0 : (fit.residualsMm[k++] ?? 0)));
  return { ...calibration, fit: { ...fit, residualsMm, belt: way } };
}

/** Shortest belt run between the two touches of one mark, mm. */
export const SHORTEST_TOUCH_RUN_MM = 20;

/** Shortest move of the tool between the two touches of one mark, mm: else it did not follow it. */
export const SHORTEST_TOUCH_MOVE_MM = 10;

/** Robot mm per belt mm, from the mark touched twice. */
export function beltWay(calibration: Calibration): [number, number] | null {
  const again = calibration.again;
  const first = again ? calibration.points[again.point] : undefined;
  if (!again || !first || first.beltRobot == null) return null;
  const run = again.belt - first.beltRobot;
  if (!Number.isFinite(run) || Math.abs(run) < SHORTEST_TOUCH_RUN_MM) return null;
  const moved = [again.robot[0] - first.robot[0], again.robot[1] - first.robot[1]] as const;
  if (!(Math.hypot(moved[0], moved[1]) >= SHORTEST_TOUCH_MOVE_MM)) return null;
  return [moved[0] / run, moved[1] / run];
}
