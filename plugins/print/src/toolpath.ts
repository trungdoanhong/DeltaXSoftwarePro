// From a form to the toolpath every machine and tool shares: layers of runs, a run being a
// stroke printed without stopping, each point with its height above the bed. Nothing here
// knows a robot or a material's chemistry: only bead width and layer height.
//
// Two strategies: `layers` (level layers: walls, then a zig-zag fill in the bottom layers,
// one stroke where the walls can be linked) and `spiral` (solid bottom layers, then one
// continuous stroke that rises as it goes round, the way clay, cream and mortar print
// best). Modifiers change the walls: a texture of waves, rounded corners. Pure.

import { TIE, dist, inside, length, normals, offsetLoop, orient, resample, roundCorners, signedArea, startAt, walk, type Path, type Pt } from "./geom";
import type { Form } from "./forms";

export type P3 = [number, number, number];

export type RunKind = "wall" | "fill" | "spiral";

export interface Run {
  kind: RunKind;
  points: P3[];
  /** Starts where the run before it ended: printed on without stopping. */
  joined: boolean;
}

export interface Layer {
  index: number;
  /** mm above the bed of the layer's top (the end of a spiral turn). */
  z: number;
  /** Share of the material's flow (the first layer may get more). */
  flow: number;
  runs: Run[];
}

export interface Toolpath {
  layers: Layer[];
  /** Walls that closed up and were left out, layers in which the form had no outline. */
  dropped: number;
  empty: number;
}

export interface Bead {
  /** mm. */
  width: number;
  layer: number;
  /** Height of the first layer, mm. */
  first: number;
  /** Share of the flow in the first layer. */
  firstFlow: number;
}

export type Strategy = {
  kind: "layers" | "spiral";
  /** Walls of each outline (layers); the spiral has one. */
  walls: number;
  /** Where the outer wall lies: centred on the outline, or inside it (exact outer size). */
  wallOn: "centre" | "inside";
  /** Walls from the inside out instead of the outside in. */
  innerFirst: boolean;
  /** Layers filled solid at the bottom. */
  bottom: number;
  /** Degrees of the fill lines; the next layer turns them 90°. */
  fillAngle: number;
  /** Degrees (0 = +X) where each outline starts, and how much that turns each layer. */
  seam: number;
  seamTurn: number;
  /** Walk every other layer the other way round. */
  alternate: boolean;
  /** Longest step between points, mm (finer for textures). */
  resolution: number;
};

export const STRATEGY: Strategy = { kind: "spiral", walls: 1, wallOn: "centre", innerFirst: false, bottom: 3, fillAngle: 45, seam: 0, seamTurn: 0, alternate: false, resolution: 1 };

export type Modifier =
  | {
      kind: "texture";
      /** mm out (and in) of the wall. */
      amplitude: number;
      /** Waves round a closed wall; along an open stroke, one wave every `period` mm. */
      waves: number;
      period: number;
      shape: "sine" | "triangle" | "square";
      /** Degrees the waves turn each layer (a twist), and a slow rise and fall up the wall. */
      turn: number;
      /** mm of height for the amplitude to swell and fade once; 0 = steady. */
      swell: number;
      /** Only between these heights above the bed, mm (a flat bottom, a plain rim). */
      from: number;
      to: number;
      enabled: boolean;
    }
  | { kind: "round"; radius: number; enabled: boolean };

export const TEXTURE: Modifier = { kind: "texture", amplitude: 1.5, waves: 24, period: 10, shape: "sine", turn: 2, swell: 0, from: 2, to: 1000, enabled: true };
export const ROUND: Modifier = { kind: "round", radius: 3, enabled: true };

function wave(shape: "sine" | "triangle" | "square", phase: number): number {
  const s = Math.sin(phase);
  if (shape === "sine") return s;
  if (shape === "square") return Math.tanh(4 * s);
  const u = (((phase / (2 * Math.PI)) % 1) + 1) % 1;
  return 4 * Math.abs(u - 0.5) - 1;
}

/** A wall with the modifiers applied, at height `z` (mm above the bed) of layer `index`. */
export function modify(path: Path, modifiers: Modifier[], z: number, index: number, resolution: number): Path {
  let p = path;
  for (const m of modifiers) {
    if (!m.enabled) continue;
    if (m.kind === "round") {
      p = roundCorners(p, m.radius);
      continue;
    }
    if (z < m.from || z > m.to || !(m.amplitude !== 0)) continue;
    const fine = resample(p, resolution);
    const n = normals(fine.points, fine.closed);
    const swell = m.swell > 0 ? 0.5 - 0.5 * Math.cos((2 * Math.PI * (z - m.from)) / m.swell) : 1;
    const turn = (m.turn * index * Math.PI) / 180;
    const c = fine.closed ? centroidOfForm : null;
    let s = 0;
    const points = fine.points.map((q, i): Pt => {
      if (i > 0) s += dist(fine.points[i - 1], q);
      const phase = c ? m.waves * Math.atan2(q[1] - c[1], q[0] - c[0]) + turn : (2 * Math.PI * s) / Math.max(0.5, m.period) + turn;
      const d = m.amplitude * swell * wave(m.shape, phase);
      // Out of the material: the normal points into it (left of a wall walked the right way).
      return [q[0] - n[i][0] * d, q[1] - n[i][1] * d];
    });
    p = { points, closed: fine.closed };
  }
  return p;
}

// Waves round a closed wall count their angle about the form's centre (0, 0), so they line
// up from one layer to the next whatever the outline.
const centroidOfForm: Pt = [0, 0];

/** Lines `spacing` apart at `angle` degrees across the region the loops enclose (even-odd). */
export function fillLines(loops: Pt[][], spacing: number, angle: number): [Pt, Pt][] {
  if (!loops.length || !(spacing > 0)) return [];
  const a = (angle * Math.PI) / 180;
  const [c, s] = [Math.cos(a), Math.sin(a)];
  // Turn the region so the lines run along X, cut, and turn the lines back.
  const turned = loops.map((l) => l.map(([x, y]): Pt => [x * c + y * s, -x * s + y * c]));
  let [y0, y1] = [Infinity, -Infinity];
  for (const l of turned) for (const p of l) [y0, y1] = [Math.min(y0, p[1]), Math.max(y1, p[1])];
  const lines: [Pt, Pt][] = [];
  for (let y = y0 + spacing / 2; y < y1; y += spacing) {
    const xs: number[] = [];
    for (const l of turned) {
      for (let i = 0, j = l.length - 1; i < l.length; j = i++) {
        const [p, q] = [l[j], l[i]];
        if (p[1] > y !== q[1] > y) xs.push(p[0] + ((y - p[1]) * (q[0] - p[0])) / (q[1] - p[1]));
      }
    }
    xs.sort((u, v) => u - v);
    for (let k = 0; k + 1 < xs.length; k += 2) {
      if (xs[k + 1] - xs[k] < spacing * 0.3) continue;
      lines.push([
        [xs[k] * c - y * s, xs[k] * s + y * c],
        [xs[k + 1] * c - y * s, xs[k + 1] * s + y * c],
      ]);
    }
  }
  return lines;
}

/** Fill lines walked back and forth; a line joins the one before when the hop between them is short and inside. */
export function zigzag(lines: [Pt, Pt][], spacing: number, region: Pt[][]): Pt[][] {
  const runs: Pt[][] = [];
  let run: Pt[] = [];
  let flip = false;
  for (const [a, b] of lines) {
    const [p, q] = flip ? [b, a] : [a, b];
    flip = !flip;
    const last = run[run.length - 1];
    if (last) {
      const mid: Pt = [(last[0] + p[0]) / 2, (last[1] + p[1]) / 2];
      const inRegion = region.reduce((n, l) => (inside(mid, l) ? n + 1 : n), 0) % 2 === 1;
      if (dist(last, p) <= spacing * 2.5 && inRegion) {
        run.push(p, q);
        continue;
      }
      runs.push(run);
      flip = true;
      run = [a, b];
      continue;
    }
    run = [p, q];
  }
  if (run.length) runs.push(run);
  return runs;
}

const at = (points: Pt[], z: number): P3[] => points.map(([x, y]) => [x, y, z]);

/** The walls of one level layer: each closed outline's walls, the open strokes as they are. */
function walls(paths: Path[], strategy: Strategy, bead: Bead, modifiers: Modifier[], z: number, index: number, counts: { dropped: number }): { runs: Path[]; inner: Pt[][] } {
  const loops = orient(paths.filter((p) => p.closed && p.points.length > 2).map((p) => p.points));
  const runs: Path[] = [];
  const inner: Pt[][] = [];
  const seam = ((strategy.seam + strategy.seamTurn * index) * Math.PI) / 180;
  const reverse = strategy.alternate && index % 2 === 1;
  const count = Math.max(0, Math.round(strategy.walls));
  for (const loop of loops) {
    const set: Pt[][] = [];
    const first = strategy.wallOn === "inside" ? bead.width / 2 : 0;
    let last: Pt[] | null = loop;
    for (let w = 0; w < count; w++) {
      const d = first + w * bead.width;
      const wall = d === 0 ? loop : offsetLoop(loop, d);
      if (!wall) {
        counts.dropped += count - w;
        last = null;
        break;
      }
      set.push(wall);
      last = wall;
    }
    // The fill goes inside the innermost wall, half a bead in.
    const edge = count === 0 ? offsetLoop(loop, strategy.wallOn === "inside" ? bead.width / 2 : 0) : last ? offsetLoop(last, bead.width) : null;
    if (edge) inner.push(edge);
    const ordered = strategy.innerFirst ? [...set].reverse() : set;
    for (const wall of ordered) {
      let points = startAt(wall, seam);
      if (reverse) points = [points[0], ...points.slice(1).reverse()];
      runs.push(modify({ points, closed: true }, modifiers, z, index, strategy.resolution));
    }
  }
  for (const p of paths) if (!p.closed && p.points.length > 1) runs.push(modify(reverse ? { points: [...p.points].reverse(), closed: false } : p, modifiers, z, index, strategy.resolution));
  return { runs, inner };
}

/** Runs of a level layer at `z`, with walls linked into one stroke where the gap is small. */
function levelLayer(form: Form, strategy: Strategy, bead: Bead, modifiers: Modifier[], z: number, index: number, counts: { dropped: number; empty: number }, solid: boolean): Run[] {
  const paths = form.slice(Math.max(0, z - bead.layer / 2));
  if (!paths.length) {
    counts.empty++;
    return [];
  }
  const { runs, inner } = walls(paths, strategy, bead, modifiers, z, index, counts);
  const out: Run[] = runs.map((p) => ({ kind: "wall", points: at(walk(p), z), joined: false }));
  if (solid && inner.length) {
    const angle = strategy.fillAngle + (index % 2) * 90;
    for (const r of zigzag(fillLines(orient(inner), bead.width, angle), bead.width, inner)) out.push({ kind: "fill", points: at(r, z), joined: false });
  }
  // Link a run to the one before when it starts close to where that one ended.
  for (let i = 1; i < out.length; i++) {
    const end = out[i - 1].points[out[i - 1].points.length - 1];
    const start = out[i].points[0];
    if (Math.hypot(end[0] - start[0], end[1] - start[1]) <= bead.width * 1.5) out[i].joined = true;
  }
  return out;
}

/** The toolpath of a form. */
export function plan(form: Form, strategy: Strategy, bead: Bead, modifiers: Modifier[]): Toolpath {
  const counts = { dropped: 0, empty: 0 };
  const layers: Layer[] = [];
  const lh = Math.max(0.05, bead.layer);
  const first = Math.max(0.05, bead.first);
  const height = form.height;
  if (!(height > 0)) return { layers, ...counts };
  const bottom = Math.max(0, Math.round(strategy.bottom));
  const flowOf = (i: number) => (i === 0 ? bead.firstFlow : 1);

  if (strategy.kind === "layers") {
    for (let i = 0, z = first; z <= height + 1e-6; i++, z = first + i * lh) {
      layers.push({ index: i, z, flow: flowOf(i), runs: levelLayer(form, strategy, bead, modifiers, z, i, counts, i < bottom) });
    }
    return { layers, ...counts };
  }

  // Spiral: solid bottom layers (one wall and a fill), then one stroke rising a layer each turn.
  const one: Strategy = { ...strategy, walls: 1 };
  let z = first;
  let i = 0;
  for (; i < bottom && z <= height + 1e-6; i++, z = first + i * lh) {
    layers.push({ index: i, z, flow: flowOf(i), runs: levelLayer(form, one, bead, modifiers, z, i, counts, true) });
  }
  let base = i === 0 ? 0 : z - lh;
  if (i === 0) {
    // Without a bottom the first turn is level, on the bed.
    layers.push({ index: 0, z: first, flow: flowOf(0), runs: levelLayer(form, one, bead, modifiers, first, 0, counts, false) });
    base = first;
    i = 1;
  }
  let previous: P3 | null = null;
  for (; base + lh <= height + 1e-6; i++, base += lh) {
    const top = base + lh;
    const loops = form.slice(Math.max(0, base + lh / 2)).filter((p) => p.closed && p.points.length > 2);
    if (!loops.length) {
      counts.empty++;
      continue;
    }
    // The largest outline: a spiral has one wall.
    const loop = orient([loops.reduce((a, b) => (Math.abs(signedArea(b.points)) > Math.abs(signedArea(a.points)) ? b : a)).points])[0];
    const inset = strategy.wallOn === "inside" ? offsetLoop(loop, bead.width / 2) : loop;
    if (!inset) {
      counts.dropped++;
      continue;
    }
    const seam = ((strategy.seam + strategy.seamTurn * i) * Math.PI) / 180;
    const fine = modify(resample({ points: startAt(inset, seam), closed: true }, strategy.resolution), modifiers, top, i, strategy.resolution);
    const pts = walk(fine);
    const total = length({ points: pts, closed: false });
    let s = 0;
    const points: P3[] = pts.map((p, k) => {
      if (k > 0) s += dist(pts[k - 1], p);
      return [p[0], p[1], base + (lh * s) / Math.max(total, 1e-9)];
    });
    const joined = previous !== null && Math.hypot(previous[0] - points[0][0], previous[1] - points[0][1]) <= bead.width * 1.5;
    layers.push({ index: i, z: top, flow: flowOf(i), runs: [{ kind: "spiral", points, joined }] });
    previous = points[points.length - 1];
  }
  return { layers, ...counts };
}

/** The points of a run to keep so that none is more than `tolerance` mm off the path. */
export function simplifyRun(points: P3[], tolerance: number): P3[] {
  if (points.length < 3 || !(tolerance > 0)) return points;
  const keep = new Uint8Array(points.length);
  const off = (q: P3, a: P3, b: P3) => {
    const ab = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    const aq = [q[0] - a[0], q[1] - a[1], q[2] - a[2]];
    const l2 = ab[0] ** 2 + ab[1] ** 2 + ab[2] ** 2;
    const t = l2 < 1e-18 ? 0 : Math.max(0, Math.min(1, (aq[0] * ab[0] + aq[1] * ab[1] + aq[2] * ab[2]) / l2));
    return Math.hypot(aq[0] - t * ab[0], aq[1] - t * ab[1], aq[2] - t * ab[2]);
  };
  const stack: [number, number][] = [[0, points.length - 1]];
  keep[0] = keep[points.length - 1] = 1;
  while (stack.length) {
    const [i, j] = stack.pop()!;
    let far = -1;
    let at = -1;
    for (let k = i + 1; k < j; k++) {
      const d = off(points[k], points[i], points[j]);
      // Ties (a round wall is symmetric) go to the first point, whatever the last bit of the
      // platform's arithmetic says, so every system writes the same program.
      if (d > far + TIE) [far, at] = [d, k];
    }
    if (far > tolerance + TIE) {
      keep[at] = 1;
      stack.push([i, at], [at, j]);
    }
  }
  return points.filter((_, i) => keep[i]);
}

/** Fewer points where runs are nearly straight: `tolerance` mm off the true path at most. */
export function thin(toolpath: Toolpath, tolerance: number): Toolpath {
  if (!(tolerance > 0)) return toolpath;
  return { ...toolpath, layers: toolpath.layers.map((layer) => ({ ...layer, runs: layer.runs.map((run) => ({ ...run, points: simplifyRun(run.points, tolerance) })) })) };
}
