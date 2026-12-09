// What is printed, as a form: its height and its outline at any height above the bed. A
// form is centred on 0 in X and Y; the machine places it. Three kinds: a vessel made from a
// few numbers (round, polygonal, star-shaped or square, straight or bellied, twisted), a
// mesh from an STL file, and the strokes of a drawing (SVG or DXF) stacked into walls.
// Pure.

import { clean, type Path, type Pt } from "./geom";
import { sliceMesh, type Mesh } from "./stl";

export interface Form {
  height: number;
  /** The outline at `z` mm above the bed (0 ≤ z ≤ height). */
  slice(z: number): Path[];
}

export type Section = "circle" | "polygon" | "star" | "square";

export interface Vessel {
  /** mm. */
  height: number;
  /** Radius at the bottom and at the top, mm. */
  bottom: number;
  top: number;
  /** mm added to the radius halfway up (negative: a waist). */
  belly: number;
  /** Where the belly is widest, 0 (bottom) to 1 (top). */
  bellyAt: number;
  section: Section;
  /** Corners of a polygon or points of a star. */
  sides: number;
  /** How deep the points of a star go in, 0 to 0.9 of the radius. */
  depth: number;
  /** How square a square is: 2 (a circle) to 20 (sharp). */
  squareness: number;
  /** Degrees the section turns from bottom to top. */
  twist: number;
}

export const VESSEL: Vessel = { height: 80, bottom: 35, top: 45, belly: 8, bellyAt: 0.4, section: "circle", sides: 6, depth: 0.25, squareness: 4, twist: 0 };

/** Radius of the vessel at `t` (0 bottom, 1 top), before its section. */
export function vesselRadius(v: Vessel, t: number): number {
  const at = Math.min(0.95, Math.max(0.05, v.bellyAt));
  // A smooth bump that is 1 at `at` and 0 at both ends.
  const u = t <= at ? t / at : (1 - t) / (1 - at);
  const bump = Math.sin((Math.PI / 2) * Math.max(0, Math.min(1, u)));
  return v.bottom + (v.top - v.bottom) * t + v.belly * bump;
}

/** How far out the section reaches in direction `a`, as a share of the radius. */
export function sectionScale(v: Vessel, a: number): number {
  switch (v.section) {
    case "circle":
      return 1;
    case "polygon": {
      const n = Math.max(3, Math.round(v.sides));
      const sector = (2 * Math.PI) / n;
      const local = ((((a + sector / 2) % sector) + sector) % sector) - sector / 2;
      return Math.cos(Math.PI / n) / Math.cos(local);
    }
    case "star": {
      const n = Math.max(2, Math.round(v.sides));
      const depth = Math.min(0.9, Math.max(0, v.depth));
      return 1 - depth * (0.5 - 0.5 * Math.cos(n * a));
    }
    case "square": {
      const p = Math.min(20, Math.max(2, v.squareness));
      const [c, s] = [Math.abs(Math.cos(a)), Math.abs(Math.sin(a))];
      return 1 / Math.pow(Math.pow(c, p) + Math.pow(s, p), 1 / p);
    }
  }
}

/** The vessel as a form, its outline drawn with points about `step` mm apart. */
export function vesselForm(v: Vessel, step = 1): Form {
  const height = Math.max(0.1, v.height);
  return {
    height,
    slice(z) {
      const t = Math.min(1, Math.max(0, z / height));
      const r = vesselRadius(v, t);
      if (!(r > 0.5)) return [];
      const turn = (v.twist * Math.PI * t) / 180;
      const count = Math.min(2000, Math.max(24, Math.ceil((2 * Math.PI * r * 1.2) / Math.max(0.2, step))));
      const points: Pt[] = [];
      for (let i = 0; i < count; i++) {
        const a = (2 * Math.PI * i) / count;
        const rr = r * sectionScale(v, a - turn);
        points.push([rr * Math.cos(a), rr * Math.sin(a)]);
      }
      return [{ points: clean(points, true, 1e-4), closed: true }];
    },
  };
}

/** A mesh, placed with its lowest point on the bed, centred, scaled and turned about Z. */
export function meshForm(mesh: Mesh, scale = 1, turn = 0): Form {
  const [min, max] = mesh.bounds;
  const cx = (min[0] + max[0]) / 2;
  const cy = (min[1] + max[1]) / 2;
  const [c, s] = [Math.cos((turn * Math.PI) / 180), Math.sin((turn * Math.PI) / 180)];
  const height = (max[2] - min[2]) * scale;
  return {
    height,
    slice(z) {
      // Halfway into the layer would be better, but the strategy passes the height it wants.
      const zMesh = min[2] + z / scale;
      return sliceMesh(mesh, zMesh).map((loop) => ({
        points: loop.map(([x, y]): Pt => {
          const [dx, dy] = [(x - cx) * scale, (y - cy) * scale];
          return [dx * c - dy * s, dx * s + dy * c];
        }),
        closed: true,
      }));
    },
  };
}

/**
 * Strokes of a drawing stacked into walls `height` mm high. A stroke that ends where it
 * starts is a closed loop; the others are walked as they are.
 */
export function drawingForm(strokes: Pt[][], height: number): Form {
  const paths: Path[] = strokes
    .filter((s) => s.length > 1)
    .map((s) => {
      const closed = s.length > 2 && Math.hypot(s[0][0] - s[s.length - 1][0], s[0][1] - s[s.length - 1][1]) < 0.05;
      return { points: clean(closed ? s.slice(0, -1) : s, closed, 1e-4), closed };
    })
    .filter((p) => p.points.length > 1);
  return { height: Math.max(0, height), slice: () => paths.map((p) => ({ points: p.points.slice(), closed: p.closed })) };
}

/** The form `k` times larger in every direction (a part that shrinks is printed larger). */
export function scaleForm(form: Form, k: number): Form {
  if (k === 1) return form;
  return {
    height: form.height * k,
    slice: (z) => form.slice(z / k).map((p) => ({ points: p.points.map(([x, y]): Pt => [x * k, y * k]), closed: p.closed })),
  };
}
