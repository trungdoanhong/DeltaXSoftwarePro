// Where a camera really hangs and which way it looks, worked out from its calibration: the
// corners of its picture on the table say both when it looks down at a slant, because the far
// side of the picture is then larger than the near one. Seen straight from above, a low camera
// with a wide lens and a high one with a narrow lens give the same picture: no answer then, and
// the view draws the camera upright as before. Pure. OWNER: ui-robot3d.
import * as THREE from "three";
import type { Xy } from "../cellmap/model";

export interface CameraPose {
  /** The lens, in the robot's XY; `height` is above the plane the camera was calibrated on. */
  x: number;
  y: number;
  height: number;
  /** Unit vectors in the robot's coordinates: right and down in the picture, and into it. */
  right: THREE.Vector3;
  down: THREE.Vector3;
  look: THREE.Vector3;
  /** How wide the lens sees, degrees across the picture. */
  fov: number;
}

/** Under this slant (degrees) small errors of the calibration move the camera far. */
const SLANT_MIN = 12;
/** Lenses a machine camera has, degrees across the picture. */
const FOV = [20, 130] as const;

/** A camera looking straight down at `centre` from `height`: what is drawn when no pose is found. */
export function uprightPose(centre: Xy, height: number): CameraPose {
  return { x: centre[0], y: centre[1], height, right: new THREE.Vector3(1, 0, 0), down: new THREE.Vector3(0, -1, 0), look: new THREE.Vector3(0, 0, -1), fov: 60 };
}

/** Solve a small linear system (partial pivoting); null when it has no single answer. */
function solve(a: number[][], b: number[]): number[] | null {
  const n = b.length;
  const m = a.map((row, i) => [...row, b[i]]);
  for (let c = 0; c < n; c++) {
    let p = c;
    for (let r = c + 1; r < n; r++) if (Math.abs(m[r][c]) > Math.abs(m[p][c])) p = r;
    if (!(Math.abs(m[p][c]) > 1e-12)) return null;
    [m[c], m[p]] = [m[p], m[c]];
    for (let r = 0; r < n; r++) {
      if (r === c) continue;
      const k = m[r][c] / m[c][c];
      for (let j = c; j <= n; j++) m[r][j] -= k * m[c][j];
    }
  }
  return m.map((row, i) => row[n] / row[i]);
}

/**
 * The pose of the camera whose whole picture has the border `outline` on the table (the core's
 * layout: from the top left corner clockwise in the picture, as many points on each side) and
 * is `size` pixels. The lens' axis is taken to be at the picture's middle.
 */
export function cameraPose(outline: readonly Xy[], size: readonly [number, number] | null | undefined): CameraPose | null {
  if (!size || !(size[0] > 0 && size[1] > 0) || outline.length < 4 || outline.length % 4 !== 0) return null;
  const table = [0, 1, 2, 3].map((i) => outline[(i * outline.length) / 4]);
  // Picture coordinates from its middle, in picture widths; table ones scaled to about 1.
  const h = size[1] / size[0] / 2;
  const picture: Xy[] = [[-0.5, -h], [0.5, -h], [0.5, h], [-0.5, h]];
  const mx = table.reduce((s, p) => s + p[0], 0) / 4;
  const my = table.reduce((s, p) => s + p[1], 0) / 4;
  const scale = Math.max(...table.map((p) => Math.hypot(p[0] - mx, p[1] - my)));
  if (!(scale > 0) || !Number.isFinite(scale)) return null;
  // The map from the table to the picture: 8 numbers from 4 corners.
  const [rows, right]: [number[][], number[]] = [[], []];
  table.forEach((p, i) => {
    const [x, y] = [(p[0] - mx) / scale, (p[1] - my) / scale];
    const [u, v] = picture[i];
    rows.push([x, y, 1, 0, 0, 0, -u * x, -u * y], [0, 0, 0, x, y, 1, -v * x, -v * y]);
    right.push(u, v);
  });
  const m = solve(rows, right);
  if (!m) return null;
  // Its first two columns are the table's X and Y as the camera sees them, once the lens is
  // taken out: at right angles and equally long. Both say what the lens is (least squares).
  const [ax, ay, az] = [m[0], m[3], m[6]];
  const [bx, by, bz] = [m[1], m[4], m[7]];
  const [k1, r1] = [az * bz, -(ax * bx + ay * by)];
  const [k2, r2] = [az * az - bz * bz, bx * bx + by * by - ax * ax - ay * ay];
  const weight = k1 * k1 + k2 * k2;
  const square = weight > 1e-12 ? (k1 * r1 + k2 * r2) / weight : -1;
  if (!(square > 0)) return null;
  const f = Math.sqrt(square);
  const fov = 2 * THREE.MathUtils.radToDeg(Math.atan(0.5 / f));
  if (fov < FOV[0] || fov > FOV[1]) return null;

  const a = new THREE.Vector3(ax / f, ay / f, az);
  const b = new THREE.Vector3(bx / f, by / f, bz);
  const t = new THREE.Vector3(m[2] / f, m[5] / f, 1);
  const length = (a.length() + b.length()) / 2;
  if (!(length > 0)) return null;
  t.divideScalar(length);
  // The nearest right-angled pair to what was measured, and the table's normal.
  const [an, bn] = [a.normalize(), b.normalize()];
  const [sum, difference] = [an.clone().add(bn).normalize(), an.clone().sub(bn).normalize()];
  const ex = sum.clone().add(difference).normalize();
  const ey = sum.clone().sub(difference).normalize();
  const ez = ex.clone().cross(ey);
  // The camera is above the table, whichever way round the picture is.
  let height = -ez.dot(t);
  if (height < 0) {
    height = -height;
    ez.negate();
  }
  const axis = (i: "x" | "y" | "z") => new THREE.Vector3(ex[i], ey[i], ez[i]);
  const look = axis("z");
  const slant = THREE.MathUtils.radToDeg(Math.acos(Math.min(1, Math.abs(look.z))));
  if (look.z >= 0 || slant < SLANT_MIN) return null;
  return { x: mx - ex.dot(t) * scale, y: my - ey.dot(t) * scale, height: height * scale, right: axis("x"), down: axis("y"), look, fov };
}
