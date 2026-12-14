// What a try played in the 3D view has around it and carries: the scene a plugin gave with it
// (a pallet's boards, a machine, parts standing) and the parts the tool picks up, carries and
// leaves. Where each part is at a time of the run comes from where the tool switched on and
// off on the run's path: the view draws what the program did, not what the plugin meant.
// Pure: the view hands it the tool's pose at each switch.
// OWNER: ui-dryview.
import type { DryRunPoint } from "../../api/types";
import { multiply, rigidInverse, rotation, translation, type Mat4 } from "../robot3d/rig";

/** How a box of the scene is drawn. */
export type SceneLook = "board" | "part" | "machine";

/** A box of the scene: the middle of its bottom face (robot mm), its size along its own X, Y and up, its turn about the vertical (degrees, counter-clockwise from above). */
export interface SceneBox {
  x: number;
  y: number;
  z: number;
  size: [number, number, number];
  turn: number;
  look: SceneLook;
}

export interface WeldPass {
  start: [number, number, number];
  end: [number, number, number];
  torchLength: number;
  sourceId?: string;
  process?: { pre:number; current:number; crater:number; post:number; seam:number }[];
  /** Ordered contact polylines. Travel between them is always cold. */
  runs?: [number, number, number][][];
}

export interface DryScene {
  /** One or more simulated passes. A visual effect only, independent of all outputs. */
  weld?: WeldPass;
  /** What stands still: a pallet's boards, a machine. */
  boxes: SceneBox[];
  /** Parts standing at the start, which the tool may pick up. */
  parts: SceneBox[];
  /** A part that lies at the tool's tip (its top there) whenever the tool comes on where no part stands. */
  carried: { size: [number, number, number]; turn: number; look: SceneLook } | null;
}

/** The most boxes and parts a scene has, and the most parts carried in. */
export const SCENE_LIMIT = 500;
/** The largest side of a box, mm. */
const SIDE_MAX = 10_000;

const LOOKS: readonly SceneLook[] = ["board", "part", "machine"];

function finite(v: unknown, what: string): number {
  if (typeof v !== "number" || !Number.isFinite(v)) throw new Error(`${what} must be a number`);
  return v;
}

function size(v: unknown, what: string): [number, number, number] {
  if (!Array.isArray(v) || v.length !== 3) throw new Error(`${what}.size must be [length, width, height]`);
  return v.map((n, i) => {
    const mm = finite(n, `${what}.size[${i}]`);
    if (mm <= 0 || mm > SIDE_MAX) throw new Error(`${what}.size: each side is more than 0 and at most ${SIDE_MAX} mm`);
    return mm;
  }) as [number, number, number];
}

function look(v: unknown, fallback: SceneLook, what: string): SceneLook {
  if (v == null) return fallback;
  if (!LOOKS.includes(v as SceneLook)) throw new Error(`${what}.look is one of ${LOOKS.join(", ")}`);
  return v as SceneLook;
}

function box(v: unknown, fallback: SceneLook, what: string): SceneBox {
  if (!v || typeof v !== "object") throw new Error(`${what} must be { x, y, z, size }`);
  const o = v as Record<string, unknown>;
  return {
    x: finite(o.x, `${what}.x`),
    y: finite(o.y, `${what}.y`),
    z: finite(o.z, `${what}.z`),
    size: size(o.size, what),
    turn: o.turn == null ? 0 : finite(o.turn, `${what}.turn`),
    look: look(o.look, fallback, what),
  };
}

function boxes(v: unknown, fallback: SceneLook, what: string): SceneBox[] {
  if (v == null) return [];
  if (!Array.isArray(v)) throw new Error(`${what} must be a list`);
  return v.map((b, i) => box(b, fallback, `${what}[${i}]`));
}

/** A plugin's scene, checked; null when it gave none. Throws an Error saying what is wrong. */
export function readScene(value: unknown): DryScene | null {
  if (value == null) return null;
  if (typeof value !== "object" || Array.isArray(value)) throw new Error("scene must be { boxes?, parts?, carried? }");
  const o = value as Record<string, unknown>;
  const scene: DryScene = {
    boxes: boxes(o.boxes, "machine", "scene.boxes"),
    parts: boxes(o.parts, "part", "scene.parts"),
    carried: null,
  };
  if (scene.boxes.length + scene.parts.length > SCENE_LIMIT) throw new Error(`a scene has at most ${SCENE_LIMIT} boxes and parts`);
  if (o.weld != null) {
    const point = (p: unknown): WeldPass["start"] => {
      if (!Array.isArray(p) || p.length !== 3 || !p.every(n => Number.isFinite(n) && Math.abs(n) <= SIDE_MAX)) {
        throw new Error("A weld endpoint must be three coordinates within ±10000 mm");
      }
      return [p[0], p[1], p[2]];
    };
    const w = o.weld as Record<string, unknown>;
    const start = point(w.start);
    const end = point(w.end);
    const torchLength = finite(w.torchLength, "scene.weld.torchLength");
    if (torchLength < 50 || torchLength > 1000 || Math.hypot(...end.map((v, i) => v - start[i])) < 0.01) {
      throw new Error("A weld needs a 50–1000 mm torch and two distinct endpoints");
    }
    scene.weld = { start, end, torchLength };
    if (w.sourceId != null) {
      if (typeof w.sourceId !== "string" || !/^[A-Za-z_]\w{0,63}$/.test(w.sourceId)) throw new Error("Invalid source ID");
      scene.weld.sourceId = w.sourceId;
    }
    if (w.process != null) {
      if (!Array.isArray(w.process) || w.process.length > 120 ||
        w.process.length !== (Array.isArray(w.runs) ? w.runs.length : 1)) throw new Error("Expected one process per weld run");
      scene.weld.process = w.process.map(({pre,current,crater,post,seam}) => {
        if (![pre,current,crater,post,seam].every(v => Number.isInteger(v) && v >= 0 && v <= 5000)
          || current > 500 || seam < 1 || seam > 50) throw new Error("Invalid simulated weld process");
        return {pre,current,crater,post,seam};
      });
    }
    if (w.runs != null) {
      if (!Array.isArray(w.runs) || !w.runs.length || w.runs.length > 120) throw new Error("Expected 1–120 weld runs");
      let remaining = 2400;
      scene.weld.runs = w.runs.map(run => {
        if (!Array.isArray(run) || run.length < 2 || (remaining -= run.length) < 0) throw new Error("Invalid weld path size");
        const points = run.map(point);
        if (points.some((p,i) => i && p.every((v,k) => v === points[i-1][k]))) throw new Error("Duplicate weld point");
        return points;
      });
      const first = scene.weld.runs[0];
      if (start.some((v,i) => v !== first[0][i]) || end.some((v,i) => v !== first[first.length-1][i])) {
        throw new Error("Expected the first weld run's endpoints");
      }
    }
  }
  if (o.carried != null) {
    if (typeof o.carried !== "object") throw new Error("scene.carried must be { size, turn?, look? }");
    const c = o.carried as Record<string, unknown>;
    scene.carried = {
      size: size(c.size, "scene.carried"),
      turn: c.turn == null ? 0 : finite(c.turn, "scene.carried.turn"),
      look: look(c.look, "part", "scene.carried"),
    };
  }
  return scene;
}

/** Where a box stands: its bottom's middle, turned about the vertical. The box is drawn from there up. */
export function standing(b: Pick<SceneBox, "x" | "y" | "z" | "turn">): Mat4 {
  return multiply(translation([b.x, b.y, b.z]), rotation([0, 0, 1], (b.turn * Math.PI) / 180));
}

/** A time the tool switched on or off, and where the path was then. */
export interface Switch {
  tMs: number;
  on: boolean;
  at: DryRunPoint;
}

/** The tool's switches along a path (a path that starts with the tool on switches it on at its start). */
export function switches(points: readonly DryRunPoint[]): Switch[] {
  const out: Switch[] = [];
  let tool = false;
  for (const p of points) {
    const now = p.tool ?? false;
    if (now !== tool) out.push({ tMs: p.tMs ?? 0, on: now, at: p });
    tool = now;
  }
  return out;
}

/** A stretch of a part's time: standing at a pose, or held at a pose in the tool's frame. */
export type Segment = { from: number; to: number; stand: Mat4 } | { from: number; to: number; grip: Mat4 };

export interface PartTrack {
  size: [number, number, number];
  look: SceneLook;
  segments: Segment[];
}

/** How far above a part's top, or down into it, the tool's tip may be and still take it, mm. */
const TAKE_ABOVE = 30;

/** The standing part whose top the tip is at, or -1. */
function partAt(tracks: PartTrack[], tip: [number, number, number]): number {
  let best = -1;
  let bestGap = Infinity;
  tracks.forEach((track, i) => {
    const last = track.segments[track.segments.length - 1];
    if (!last || !("stand" in last) || last.to !== Infinity) return;
    const back = rigidInverse(last.stand);
    const [lx, ly, lz] = [0, 1, 2].map((r) => back[r] * tip[0] + back[4 + r] * tip[1] + back[8 + r] * tip[2] + back[12 + r]);
    const [l, w, h] = track.size;
    if (Math.abs(lx) > l / 2 + 5 || Math.abs(ly) > w / 2 + 5) return;
    if (lz < h / 2 || lz > h + TAKE_ABOVE) return;
    const gap = Math.abs(lz - h);
    if (gap < bestGap) {
      best = i;
      bestGap = gap;
    }
  });
  return best;
}

/**
 * Every part over the run. At each switch on, the tool takes the standing part whose top it is
 * at, or else a new part of `scene.carried` that lay there since the tool last let one go;
 * the part then keeps its place in the tool's frame until the tool lets it go, and stands
 * there. `tools`: the tool's pose (robot mm) at each switch, in the order of `events`.
 */
export function partTracks(scene: DryScene, events: readonly Switch[], tools: readonly Mat4[]): PartTrack[] {
  const tracks: PartTrack[] = scene.parts.map((p) => ({ size: p.size, look: p.look, segments: [{ from: 0, to: Infinity, stand: standing(p) }] }));
  let held = -1;
  let lastOff = 0;
  events.forEach((e, k) => {
    const tool = tools[k];
    if (!tool) return;
    if (e.on && held < 0) {
      const tip: [number, number, number] = [tool[12], tool[13], tool[14]];
      let i = partAt(tracks, tip);
      let stand: Mat4;
      if (i >= 0) {
        const seg = tracks[i].segments[tracks[i].segments.length - 1] as { from: number; to: number; stand: Mat4 };
        seg.to = e.tMs;
        stand = seg.stand;
      } else {
        const c = scene.carried;
        if (!c || tracks.length >= SCENE_LIMIT) return;
        stand = standing({ x: tip[0], y: tip[1], z: tip[2] - c.size[2], turn: c.turn });
        tracks.push({ size: c.size, look: c.look, segments: [{ from: lastOff, to: e.tMs, stand }] });
        i = tracks.length - 1;
      }
      tracks[i].segments.push({ from: e.tMs, to: Infinity, grip: multiply(rigidInverse(tool), stand) });
      held = i;
    } else if (!e.on && held >= 0) {
      const seg = tracks[held].segments[tracks[held].segments.length - 1] as { from: number; to: number; grip: Mat4 };
      seg.to = e.tMs;
      tracks[held].segments.push({ from: e.tMs, to: Infinity, stand: multiply(tool, seg.grip) });
      held = -1;
      lastOff = e.tMs;
    }
  });
  return tracks;
}

/** A part at tMs: standing at a pose, held at a pose in the tool's frame, or not there yet (null). */
export function partAtTime(track: PartTrack, tMs: number): Segment | null {
  for (const seg of track.segments) if (tMs >= seg.from && tMs < seg.to) return seg;
  return null;
}
