// The labels of Delta X Learn and the geometry of their boxes: pure, tested in `learn.test.ts`.
//
// A box is kept by its centre, its two sides and its angle, in pixels of its picture: `a` in
// degrees, clockwise on screen (x to the right, y down). A plain box has `a = 0`. Pictures
// marked `checked` with no box show no part: the model learns from them too.

export type Kind = "box" | "rotated";
export type Pt = [number, number];

export interface Box {
  /** Class number: an index into `Labels.classes`. */
  c: number;
  cx: number;
  cy: number;
  w: number;
  h: number;
  a: number;
}

/** A box someone or something proposed, not yet taken. */
export interface Proposal extends Box {
  from: "vision" | "model";
  confidence?: number;
}

export type Source = "camera" | "import" | "review";

export interface Shot {
  /** In the plugin's folder: `images/0001.jpg`. */
  file: string;
  width: number;
  height: number;
  job: string | null;
  at: number;
  source: Source;
  boxes: Box[];
  proposals?: Proposal[];
  /** A person looked at it: with no box, it shows no part. */
  checked?: boolean;
}

export interface Labels {
  format: "deltax-learn/1";
  kind: Kind;
  classes: string[];
  shots: Shot[];
}

export const FORMAT = "deltax-learn/1";
export const EMPTY: Labels = { format: FORMAT, kind: "box", classes: ["part"], shots: [] };
/** Smaller sides than this (pixels) are a slip of the mouse. */
export const MIN_SIDE = 4;
export const MAX_CLASSES = 64;

const finite = (v: unknown): v is number => typeof v === "number" && Number.isFinite(v);
const round = (v: number) => Math.round(v * 10) / 10;

/** Angle in (−90, 90]: a box turned half a turn is the same box. */
export function foldAngle(a: number): number {
  let x = ((a % 180) + 180) % 180;
  if (x > 90) x -= 180;
  return round(x) === -90 ? 90 : round(x);
}

function parseBox(v: unknown, classes: number): Box | null {
  const b = v as Partial<Box> | null;
  if (!b || !finite(b.c) || !finite(b.cx) || !finite(b.cy) || !finite(b.w) || !finite(b.h)) return null;
  if (b.c < 0 || b.c >= classes || b.w <= 0 || b.h <= 0) return null;
  return { c: Math.round(b.c), cx: b.cx, cy: b.cy, w: b.w, h: b.h, a: finite(b.a) ? foldAngle(b.a) : 0 };
}

export function parseLabels(value: unknown): Labels {
  const v = value as Partial<Labels> | null;
  if (!v || !Array.isArray(v.classes) || !Array.isArray(v.shots)) return structuredClone(EMPTY);
  const classes = v.classes
    .filter((c): c is string => typeof c === "string" && c.trim() !== "")
    .map((c) => c.trim())
    .slice(0, MAX_CLASSES);
  if (classes.length === 0) classes.push("part");
  const shots: Shot[] = [];
  for (const raw of v.shots as unknown[]) {
    const s = raw as Partial<Shot> | null;
    if (!s || typeof s.file !== "string" || !finite(s.width) || !finite(s.height) || s.width <= 0 || s.height <= 0) continue;
    const boxes = (Array.isArray(s.boxes) ? s.boxes : []).map((b) => parseBox(b, classes.length)).filter((b): b is Box => b !== null);
    const proposals = (Array.isArray(s.proposals) ? s.proposals : [])
      .map((p) => {
        const box = parseBox(p, classes.length);
        const from = (p as Proposal).from === "vision" ? "vision" : "model";
        const confidence = (p as Proposal).confidence;
        return box ? { ...box, from, ...(finite(confidence) ? { confidence } : {}) } : null;
      })
      .filter((p): p is Proposal => p !== null);
    shots.push({
      file: s.file,
      width: s.width,
      height: s.height,
      job: typeof s.job === "string" ? s.job : null,
      at: finite(s.at) ? s.at : 0,
      source: s.source === "import" || s.source === "review" ? s.source : "camera",
      boxes,
      ...(proposals.length ? { proposals } : {}),
      ...(s.checked ? { checked: true } : {}),
    });
  }
  return { format: FORMAT, kind: v.kind === "rotated" ? "rotated" : "box", classes, shots };
}

// ───────────────────────────── geometry ─────────────────────────────

/** The four corners, clockwise on screen from the top left of the unturned box. */
export function corners(b: Box): Pt[] {
  const r = (b.a * Math.PI) / 180;
  const [c, s] = [Math.cos(r), Math.sin(r)];
  return ([
    [-b.w / 2, -b.h / 2],
    [b.w / 2, -b.h / 2],
    [b.w / 2, b.h / 2],
    [-b.w / 2, b.h / 2],
  ] as Pt[]).map(([x, y]) => [b.cx + x * c - y * s, b.cy + x * s + y * c]);
}

/** The box with straight sides around it. */
export function aabb(b: Box): { x0: number; y0: number; x1: number; y1: number } {
  const p = corners(b);
  const xs = p.map((q) => q[0]);
  const ys = p.map((q) => q[1]);
  return { x0: Math.min(...xs), y0: Math.min(...ys), x1: Math.max(...xs), y1: Math.max(...ys) };
}

/** `b` with straight sides (what a plain YOLO model learns). */
export function straight(b: Box): Box {
  if (b.a === 0) return b;
  const r = aabb(b);
  return { c: b.c, cx: round((r.x0 + r.x1) / 2), cy: round((r.y0 + r.y1) / 2), w: round(r.x1 - r.x0), h: round(r.y1 - r.y0), a: 0 };
}

/** `p` in the box's own frame: x along w, y along h, from its centre. */
function local(b: Box, p: Pt): Pt {
  const r = (-b.a * Math.PI) / 180;
  const [dx, dy] = [p[0] - b.cx, p[1] - b.cy];
  return [dx * Math.cos(r) - dy * Math.sin(r), dx * Math.sin(r) + dy * Math.cos(r)];
}

export function inside(b: Box, p: Pt): boolean {
  const [x, y] = local(b, p);
  return Math.abs(x) <= b.w / 2 && Math.abs(y) <= b.h / 2;
}

/** The smallest box under `p`, as an index; −1 when none. */
export function boxAt(boxes: readonly Box[], p: Pt): number {
  let best = -1;
  boxes.forEach((b, i) => {
    if (inside(b, p) && (best < 0 || b.w * b.h < boxes[best].w * boxes[best].h)) best = i;
  });
  return best;
}

/** Where the turning handle of a box is drawn: above its top side, `gap` pixels out. */
export function turnHandle(b: Box, gap: number): Pt {
  const r = (b.a * Math.PI) / 180;
  const d = b.h / 2 + gap;
  return [b.cx + d * Math.sin(r), b.cy - d * Math.cos(r)];
}

/** Which corner of `b` is within `reach` of `p` (0–3), or −1. */
export function cornerAt(b: Box, p: Pt, reach: number): number {
  return corners(b).findIndex((q) => Math.hypot(q[0] - p[0], q[1] - p[1]) <= reach);
}

/** Keep the box's centre in the picture and its sides at least MIN_SIDE. */
export function clampBox(b: Box, width: number, height: number): Box {
  return {
    c: b.c,
    cx: round(Math.min(Math.max(b.cx, 0), width)),
    cy: round(Math.min(Math.max(b.cy, 0), height)),
    w: round(Math.max(MIN_SIDE, Math.min(b.w, width * 2))),
    h: round(Math.max(MIN_SIDE, Math.min(b.h, height * 2))),
    a: foldAngle(b.a),
  };
}

/** A new straight box from two corners a drag gave, cut to the picture; null when too small. */
export function boxFromDrag(from: Pt, to: Pt, c: number, width: number, height: number): Box | null {
  const clamp = (v: number, max: number) => Math.min(Math.max(v, 0), max);
  const x0 = clamp(Math.min(from[0], to[0]), width);
  const y0 = clamp(Math.min(from[1], to[1]), height);
  const x1 = clamp(Math.max(from[0], to[0]), width);
  const y1 = clamp(Math.max(from[1], to[1]), height);
  if (x1 - x0 < MIN_SIDE || y1 - y0 < MIN_SIDE) return null;
  return { c, cx: round((x0 + x1) / 2), cy: round((y0 + y1) / 2), w: round(x1 - x0), h: round(y1 - y0), a: 0 };
}

export function moveBox(b: Box, dx: number, dy: number, width: number, height: number): Box {
  return clampBox({ ...b, cx: b.cx + dx, cy: b.cy + dy }, width, height);
}

export function turnBox(b: Box, degrees: number, width: number, height: number): Box {
  return clampBox({ ...b, a: b.a + degrees }, width, height);
}

/** The angle that points the handle of `b` at `p` (dragging the handle). */
export function angleTowards(b: Box, p: Pt): number {
  return foldAngle((Math.atan2(p[0] - b.cx, -(p[1] - b.cy)) * 180) / Math.PI);
}

/** Corner `i` of `b` dragged to `p`: the opposite corner stays where it is. */
export function dragCorner(b: Box, i: number, p: Pt, width: number, height: number): Box {
  const opposite = corners(b)[(i + 2) % 4];
  const [ox, oy] = local(b, opposite);
  const [px, py] = local(b, p);
  const w = Math.abs(px - ox);
  const h = Math.abs(py - oy);
  if (w < MIN_SIDE || h < MIN_SIDE) return b;
  // The new centre, back in picture pixels.
  const [mx, my] = [(px + ox) / 2, (py + oy) / 2];
  const r = (b.a * Math.PI) / 180;
  const cx = b.cx + mx * Math.cos(r) - my * Math.sin(r);
  const cy = b.cy + mx * Math.sin(r) + my * Math.cos(r);
  return clampBox({ ...b, cx, cy, w, h }, width, height);
}

// ───────────────────────────── the labels ─────────────────────────────

export const labelled = (s: Shot) => s.boxes.length > 0 || s.checked === true;

/** How many boxes of each class. */
export function counts(labels: Labels): number[] {
  const n = labels.classes.map(() => 0);
  for (const shot of labels.shots) for (const b of shot.boxes) n[b.c] = (n[b.c] ?? 0) + 1;
  return n;
}

/** Remove class `c`: its boxes go, the classes after it move down one. */
export function removeClass(labels: Labels, c: number): Labels {
  const shift = <T extends Box>(boxes: T[]) => boxes.filter((b) => b.c !== c).map((b) => (b.c > c ? { ...b, c: b.c - 1 } : b));
  return {
    ...labels,
    classes: labels.classes.filter((_, i) => i !== c),
    shots: labels.shots.map((s) => ({ ...s, boxes: shift(s.boxes), ...(s.proposals ? { proposals: shift(s.proposals) } : {}) })),
  };
}

/** The labels with every box straight: going back from turned boxes to plain ones. */
export function allStraight(labels: Labels): Labels {
  return {
    ...labels,
    kind: "box",
    shots: labels.shots.map((s) => ({ ...s, boxes: s.boxes.map(straight), ...(s.proposals ? { proposals: s.proposals.map((p) => ({ ...p, ...straight(p) })) } : {}) })),
  };
}

/** The next free picture name: `images/0001.jpg`, `images/0002.jpg`… */
export function nextFile(labels: Labels): string {
  const used = new Set(labels.shots.map((s) => s.file));
  for (let n = labels.shots.length + 1; ; n++) {
    const file = `images/${String(n).padStart(4, "0")}.jpg`;
    if (!used.has(file)) return file;
  }
}

/** Overlap of two boxes as a share of their union (0–1), turned or not. */
export function iou(a: Box, b: Box): number {
  return polygonIou(corners(a), corners(b));
}

function area(p: Pt[]): number {
  let s = 0;
  for (let i = 0; i < p.length; i++) {
    const [x0, y0] = p[i];
    const [x1, y1] = p[(i + 1) % p.length];
    s += x0 * y1 - x1 * y0;
  }
  return Math.abs(s) / 2;
}

/** Make the polygon go clockwise on screen (positive signed area with y down). */
function clockwise(p: Pt[]): Pt[] {
  let s = 0;
  for (let i = 0; i < p.length; i++) s += p[i][0] * p[(i + 1) % p.length][1] - p[(i + 1) % p.length][0] * p[i][1];
  return s < 0 ? [...p].reverse() : p;
}

/** The part of convex polygon `subject` inside convex polygon `clip` (Sutherland–Hodgman). */
function clipPolygon(subject: Pt[], clip: Pt[]): Pt[] {
  let out = clockwise(subject);
  const c = clockwise(clip);
  for (let i = 0; i < c.length && out.length; i++) {
    const [a, b] = [c[i], c[(i + 1) % c.length]];
    const side = (p: Pt) => (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0]);
    const input = out;
    out = [];
    for (let j = 0; j < input.length; j++) {
      const [p, q] = [input[j], input[(j + 1) % input.length]];
      const [sp, sq] = [side(p), side(q)];
      if (sp >= 0) out.push(p);
      if ((sp >= 0) !== (sq >= 0)) {
        const t = sp / (sp - sq);
        out.push([p[0] + t * (q[0] - p[0]), p[1] + t * (q[1] - p[1])]);
      }
    }
  }
  return out;
}

export function polygonIou(a: Pt[], b: Pt[]): number {
  const both = area(clipPolygon(a, b));
  const union = area(a) + area(b) - both;
  return union > 0 ? both / union : 0;
}

/** A box from four corners (a model's turned box): the first side gives the angle. */
export function fromCorners(c: number, p: Pt[]): Box {
  const cx = p.reduce((s, q) => s + q[0], 0) / 4;
  const cy = p.reduce((s, q) => s + q[1], 0) / 4;
  const w = Math.hypot(p[1][0] - p[0][0], p[1][1] - p[0][1]);
  const h = Math.hypot(p[2][0] - p[1][0], p[2][1] - p[1][1]);
  const a = (Math.atan2(p[1][1] - p[0][1], p[1][0] - p[0][0]) * 180) / Math.PI;
  // Keep the angle in (−90, 90]: a box half a turn round is the same box.
  return { c, cx: round(cx), cy: round(cy), w: round(w), h: round(h), a: foldAngle(a) };
}

/** A part the app's own finder saw (`app.visionFound`) as a box: its angle is counter-clockwise. */
export function fromFound(
  c: number,
  part: { cx: number; cy: number; length: number; width: number; angle: number | null },
  kind: Kind,
): Box {
  const round_ = part.angle === null;
  const box: Box = {
    c,
    cx: round(part.cx),
    cy: round(part.cy),
    w: round(part.length),
    h: round(round_ ? part.length : part.width),
    a: round_ ? 0 : foldAngle(-part.angle!),
  };
  return kind === "rotated" ? box : straight(box);
}

/** Proposals not already covered by a box of the picture. */
export function newProposals(boxes: readonly Box[], proposals: readonly Proposal[]): Proposal[] {
  return proposals.filter((p) => !boxes.some((b) => iou(b, p) > 0.5));
}
