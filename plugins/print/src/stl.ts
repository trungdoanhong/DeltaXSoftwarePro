// STL meshes: read a file (binary or text) into shared corners and triangles, and cut it
// with a level plane into closed outlines. Pure.

import { clean, type Pt } from "./geom";

export type V3 = [number, number, number];

export interface Mesh {
  /** Corners, three numbers each. */
  vertices: Float64Array;
  /** Triangles, three corner indices each. */
  triangles: Uint32Array;
  bounds: [V3, V3];
}

/** Corners closer than this are one corner, mm. */
const WELD = 1e-5;

function weld(raw: number[]): Mesh {
  const index = new Map<string, number>();
  const vertices: number[] = [];
  const triangles: number[] = [];
  const min: V3 = [Infinity, Infinity, Infinity];
  const max: V3 = [-Infinity, -Infinity, -Infinity];
  const corner = (x: number, y: number, z: number) => {
    const key = `${Math.round(x / WELD)},${Math.round(y / WELD)},${Math.round(z / WELD)}`;
    let i = index.get(key);
    if (i === undefined) {
      i = vertices.length / 3;
      index.set(key, i);
      vertices.push(x, y, z);
      for (const [k, v] of [x, y, z].entries()) {
        if (v < min[k]) min[k] = v;
        if (v > max[k]) max[k] = v;
      }
    }
    return i;
  };
  for (let t = 0; t + 8 < raw.length; t += 9) {
    const a = corner(raw[t], raw[t + 1], raw[t + 2]);
    const b = corner(raw[t + 3], raw[t + 4], raw[t + 5]);
    const c = corner(raw[t + 6], raw[t + 7], raw[t + 8]);
    if (a !== b && b !== c && a !== c) triangles.push(a, b, c);
  }
  if (!triangles.length) throw new Error("no triangles");
  return { vertices: Float64Array.from(vertices), triangles: Uint32Array.from(triangles), bounds: [min, max] };
}

/** An STL file's mesh. Throws when the file is not an STL or holds no triangles. */
export function readStl(data: ArrayBuffer): Mesh {
  const bytes = new Uint8Array(data);
  if (bytes.length >= 84) {
    const view = new DataView(data);
    const count = view.getUint32(80, true);
    if (84 + count * 50 === bytes.length) {
      const raw: number[] = [];
      for (let t = 0; t < count; t++) {
        const at = 84 + t * 50 + 12;
        for (let k = 0; k < 9; k++) raw.push(view.getFloat32(at + k * 4, true));
      }
      return weld(raw);
    }
  }
  const text = new TextDecoder().decode(bytes);
  if (!/^\s*solid/i.test(text) || !/facet/i.test(text)) throw new Error("not an STL file");
  const raw: number[] = [];
  const vertex = /vertex\s+(\S+)\s+(\S+)\s+(\S+)/gi;
  for (let m = vertex.exec(text); m; m = vertex.exec(text)) raw.push(Number(m[1]), Number(m[2]), Number(m[3]));
  if (raw.some((v) => !Number.isFinite(v))) throw new Error("a corner is not a number");
  return weld(raw);
}

/**
 * The mesh cut at height `z`: closed outlines, in no particular direction (`orient` gives
 * them one). A corner exactly at `z` counts as below. Openings (a mesh that is not closed)
 * are dropped.
 */
export function sliceMesh(mesh: Mesh, z: number): Pt[][] {
  const v = mesh.vertices;
  const tri = mesh.triangles;
  const above = (i: number) => v[i * 3 + 2] > z;
  // Where the plane crosses the edge a–b; the edge's key is its two corners.
  const cut = (a: number, b: number): Pt => {
    const za = v[a * 3 + 2];
    const zb = v[b * 3 + 2];
    const t = (z - za) / (zb - za);
    return [v[a * 3] + (v[b * 3] - v[a * 3]) * t, v[a * 3 + 1] + (v[b * 3 + 1] - v[a * 3 + 1]) * t];
  };
  const key = (a: number, b: number) => (a < b ? a * 4294967296 + b : b * 4294967296 + a);
  const segs: { k: [number, number]; p: [Pt, Pt] }[] = [];
  for (let t = 0; t < tri.length; t += 3) {
    const c = [tri[t], tri[t + 1], tri[t + 2]];
    const up = c.map(above);
    if (up[0] === up[1] && up[1] === up[2]) continue;
    const edges: [number, number][] = [];
    for (let e = 0; e < 3; e++) {
      const [a, b] = [c[e], c[(e + 1) % 3]];
      if (up[e] !== up[(e + 1) % 3]) edges.push([a, b]);
    }
    if (edges.length !== 2) continue;
    segs.push({ k: [key(...edges[0]), key(...edges[1])], p: [cut(...edges[0]), cut(...edges[1])] });
  }
  const byKey = new Map<number, number[]>();
  segs.forEach((s, i) => {
    for (const k of s.k) {
      const list = byKey.get(k);
      if (list) list.push(i);
      else byKey.set(k, [i]);
    }
  });
  const used = new Uint8Array(segs.length);
  const loops: Pt[][] = [];
  for (let i = 0; i < segs.length; i++) {
    if (used[i]) continue;
    used[i] = 1;
    const first = segs[i].k[0];
    const points: Pt[] = [segs[i].p[0], segs[i].p[1]];
    let at = segs[i].k[1];
    let closed = false;
    for (let guard = 0; guard < segs.length; guard++) {
      if (at === first) {
        closed = true;
        break;
      }
      const next = (byKey.get(at) ?? []).find((j) => !used[j]);
      if (next === undefined) break;
      used[next] = 1;
      const s = segs[next];
      const forward = s.k[0] === at;
      points.push(forward ? s.p[1] : s.p[0]);
      at = forward ? s.k[1] : s.k[0];
    }
    if (!closed) continue;
    points.pop();
    const loop = clean(points, true, 1e-4);
    if (loop.length >= 3) loops.push(loop);
  }
  return loops;
}
