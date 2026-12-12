// The pallet and its layers: which boxes go where on one layer, how the next layer is laid
// (turned so the stack locks together), in which order the robot puts them down, and what
// does not fit. Everything is in the pallet's own millimetres: X along its length from the
// corner the frame is taught at, Y along its width, Z up from its top boards.

export type PatternKind = "column" | "interlock" | "pinwheel";
/** How the layer above is laid from the one below. */
export type NextLayer = "same" | "turn180" | "mirrorX" | "mirrorY";
/** The corner of the pallet the robot starts each layer at (X min/max, Y min/max). */
export type Corner = "x0y0" | "x1y0" | "x0y1" | "x1y1";

export interface PalletSize {
  /** Along X and along Y, mm. */
  length: number;
  width: number;
  /** How far a box may stand over the pallet's edge, mm (0: none). */
  overhang: number;
}

export interface BoxSize {
  /** The box's longer and shorter side and its height, mm; mass in kg. */
  length: number;
  width: number;
  height: number;
  mass: number;
}

/** One box of a layer: its centre in pallet mm and whether its length lies along Y (turned 90°). */
export interface Place {
  x: number;
  y: number;
  turned: boolean;
}

export interface Design {
  pallet: PalletSize;
  box: BoxSize;
  /** Space between boxes, mm. */
  gap: number;
  kind: PatternKind;
  next: NextLayer;
  layers: number;
  /** A layer laid by hand: replaces the pattern's first layer. */
  custom: Place[] | null;
  start: Corner;
}

export const PALLETS: Record<string, { length: number; width: number }> = {
  euro: { length: 1200, width: 800 },
  iso: { length: 1200, width: 1000 },
  us: { length: 1219, width: 1016 },
  asia: { length: 1100, width: 1100 },
  half: { length: 800, width: 600 },
};

export const DESIGN: Design = {
  pallet: { length: 1200, width: 800, overhang: 0 },
  box: { length: 400, width: 300, height: 250, mass: 5 },
  gap: 0,
  kind: "interlock",
  next: "turn180",
  layers: 3,
  custom: null,
  start: "x1y1",
};

const EPS = 0.01;
const round = (v: number) => Math.round(v * 100) / 100 || 0;

/** A box's footprint on the pallet: along X and along Y. */
export function footprint(box: BoxSize, turned: boolean): [number, number] {
  return turned ? [box.width, box.length] : [box.length, box.width];
}

/** How many of `size` fit in `room` with `gap` between them. */
function fit(room: number, size: number, gap: number): number {
  return size > 0 ? Math.max(0, Math.floor((room + gap + EPS) / (size + gap))) : 0;
}

/** A block of `nx` × `ny` boxes, all turned alike, from (x0, y0) (its corner). */
function block(box: BoxSize, gap: number, turned: boolean, nx: number, ny: number, x0: number, y0: number): Place[] {
  const [fx, fy] = footprint(box, turned);
  const out: Place[] = [];
  for (let j = 0; j < ny; j++) for (let i = 0; i < nx; i++) out.push({ x: x0 + i * (fx + gap) + fx / 2, y: y0 + j * (fy + gap) + fy / 2, turned });
  return out;
}

/** The bounds of a set of places: [xMin, yMin, xMax, yMax]. */
export function bounds(places: Place[], box: BoxSize): [number, number, number, number] {
  if (places.length === 0) return [0, 0, 0, 0];
  let b: [number, number, number, number] = [Infinity, Infinity, -Infinity, -Infinity];
  for (const p of places) {
    const [fx, fy] = footprint(box, p.turned);
    b = [Math.min(b[0], p.x - fx / 2), Math.min(b[1], p.y - fy / 2), Math.max(b[2], p.x + fx / 2), Math.max(b[3], p.y + fy / 2)];
  }
  return b;
}

/** Move places so their bounds sit in the middle of the pallet. */
function centre(places: Place[], d: Design): Place[] {
  const [x0, y0, x1, y1] = bounds(places, d.box);
  const dx = (d.pallet.length - (x1 - x0)) / 2 - x0;
  const dy = (d.pallet.width - (y1 - y0)) / 2 - y0;
  return places.map((p) => ({ x: round(p.x + dx), y: round(p.y + dy), turned: p.turned }));
}

/** All boxes one way: the way that fits more. */
function column(d: Design, L: number, W: number): Place[] {
  const ways = [false, true].map((turned) => {
    const [fx, fy] = footprint(d.box, turned);
    return block(d.box, d.gap, turned, fit(L, fx, d.gap), fit(W, fy, d.gap), 0, 0);
  });
  return ways[1].length > ways[0].length ? ways[1] : ways[0];
}

/**
 * Two blocks, one turned: rows of boxes one way and a strip of boxes the other way in what is
 * left. The best split, preferring one with both blocks (then the next layer, turned, locks the
 * stack) when it holds as many boxes.
 */
function interlock(d: Design, L: number, W: number): Place[] {
  const { box, gap } = d;
  let best: Place[] = [];
  let bestMixed = false;
  const consider = (places: Place[]) => {
    const mixed = places.some((p) => p.turned) && places.some((p) => !p.turned);
    if (places.length > best.length || (places.length === best.length && mixed && !bestMixed)) {
      best = places;
      bestMixed = mixed;
    }
  };
  for (const first of [false, true]) {
    const [fx, fy] = footprint(box, first);
    const [sx, sy] = footprint(box, !first);
    // Rows of the first kind from Y = 0, then the strip of the other kind above them.
    const rows = fit(W, fy, gap);
    for (let r = 0; r <= rows; r++) {
      const a = block(box, gap, first, fit(L, fx, gap), r, 0, 0);
      const used = r > 0 ? r * (fy + gap) : 0;
      const b = block(box, gap, !first, fit(L, sx, gap), fit(W - used, sy, gap), 0, used);
      consider([...a, ...b]);
    }
    // Columns of the first kind from X = 0, then the strip of the other kind beside them.
    const cols = fit(L, fx, gap);
    for (let c = 0; c <= cols; c++) {
      const a = block(box, gap, first, c, fit(W, fy, gap), 0, 0);
      const used = c > 0 ? c * (fx + gap) : 0;
      const b = block(box, gap, !first, fit(L - used, sx, gap), fit(W, sy, gap), used, 0);
      consider([...a, ...b]);
    }
  }
  return best;
}

/**
 * Four blocks around the middle, each turned a quarter from the last, like the blades of a
 * pinwheel: for square pallets and boxes much longer than wide.
 */
function pinwheel(d: Design, L: number, W: number): Place[] {
  const { box, gap } = d;
  const side = Math.min(L, W);
  let best: Place[] = [];
  // A blade is `m` boxes side by side: `box.length` one way, m widths the other.
  for (let m = 1; m <= 20; m++) {
    const deep = m * box.width + (m - 1) * gap;
    const span = box.length + gap + deep;
    if (span > side + EPS) break;
    if (deep > box.length + EPS) break;
    const places = [
      // Bottom: lengths along X from the left; right: along Y from the bottom; top: along X
      // ending at the right; left: along Y ending at the top.
      ...block(box, gap, false, 1, m, 0, 0),
      ...block(box, gap, true, m, 1, box.length + gap, 0),
      ...block(box, gap, false, 1, m, deep + gap, box.length + gap),
      ...block(box, gap, true, m, 1, 0, deep + gap),
    ];
    if (places.length > best.length) best = places;
  }
  return best;
}

/** The first layer as the pattern lays it, centred on the pallet. */
export function patternLayer(d: Design): Place[] {
  const L = d.pallet.length + 2 * d.pallet.overhang;
  const W = d.pallet.width + 2 * d.pallet.overhang;
  if (!(d.box.length > 0 && d.box.width > 0)) return [];
  const laid = d.kind === "column" ? column(d, L, W) : d.kind === "pinwheel" ? pinwheel(d, L, W) : interlock(d, L, W);
  return centre(laid, d);
}

/** The first layer: the one laid by hand, or the pattern's. */
export function firstLayer(d: Design): Place[] {
  return d.custom ?? patternLayer(d);
}

/** Layer `n` (from 0), laid from the first by `next` on every other layer. */
export function layer(d: Design, n: number): Place[] {
  const first = firstLayer(d);
  if (n % 2 === 0 || d.next === "same") return first;
  const { length: L, width: W } = d.pallet;
  return first.map((p) => {
    const x = d.next === "mirrorY" ? p.x : L - p.x;
    const y = d.next === "mirrorX" ? p.y : W - p.y;
    return { x: round(x), y: round(y), turned: p.turned };
  });
}

/** The corner's point on the pallet. */
export function cornerPoint(d: Design, corner: Corner): [number, number] {
  return [corner[1] === "1" ? d.pallet.length : 0, corner[3] === "1" ? d.pallet.width : 0];
}

/**
 * The order the robot puts a layer down: from the start corner outwards, so a box goes down
 * beside boxes already there and never between two of them. Row by row along the side the
 * corner is on, nearest first.
 */
export function placeOrder(d: Design, places: Place[]): Place[] {
  const [cx, cy] = cornerPoint(d, d.start);
  const rowOf = (p: Place) => Math.abs(p.y - cy);
  const along = (p: Place) => Math.abs(p.x - cx);
  // Distance first by rows of about a box's width, then along the row.
  const band = Math.max(1, d.box.width / 2);
  return [...places].sort((a, b) => Math.floor(rowOf(a) / band) - Math.floor(rowOf(b) / band) || along(a) - along(b) || rowOf(a) - rowOf(b));
}

/** Every box of the pallet in the order it is put down, with its layer. */
export interface Placed extends Place {
  layer: number;
  /** Robot-independent: Z of the box's top, from the pallet's boards. */
  top: number;
}

export function stack(d: Design): Placed[] {
  const out: Placed[] = [];
  for (let n = 0; n < d.layers; n++) {
    for (const p of placeOrder(d, layer(d, n))) out.push({ ...p, layer: n, top: round((n + 1) * d.box.height) });
  }
  return out;
}

export type ProblemKey = "box.size" | "pallet.size" | "layers" | "empty" | "overlap" | "outside";

export interface Problem {
  key: ProblemKey;
  /** The boxes of the first layer it is about (index in `firstLayer`). */
  boxes: number[];
}

/** Two boxes overlap by more than a hair. */
export function overlaps(box: BoxSize, a: Place, b: Place): boolean {
  const [ax, ay] = footprint(box, a.turned);
  const [bx, by] = footprint(box, b.turned);
  return Math.abs(a.x - b.x) < (ax + bx) / 2 - 0.5 && Math.abs(a.y - b.y) < (ay + by) / 2 - 0.5;
}

/** What is wrong with a design: no program is written while there is a problem. */
export function problems(d: Design): Problem[] {
  const out: Problem[] = [];
  const { box, pallet } = d;
  if (![box.length, box.width, box.height].every((v) => v > 0 && v <= 3000)) out.push({ key: "box.size", boxes: [] });
  if (![pallet.length, pallet.width].every((v) => v > 0 && v <= 5000) || pallet.overhang < 0) out.push({ key: "pallet.size", boxes: [] });
  if (!(Number.isInteger(d.layers) && d.layers >= 1 && d.layers <= 50)) out.push({ key: "layers", boxes: [] });
  if (out.length) return out;
  const first = firstLayer(d);
  if (first.length === 0) return [{ key: "empty", boxes: [] }];
  const over: number[] = [];
  first.forEach((a, i) => first.forEach((b, j) => j > i && overlaps(box, a, b) && over.push(i, j)));
  if (over.length) out.push({ key: "overlap", boxes: [...new Set(over)] });
  const o = pallet.overhang + 0.5;
  const outside = first.flatMap((p, i) => {
    const [fx, fy] = footprint(box, p.turned);
    return p.x - fx / 2 < -o || p.y - fy / 2 < -o || p.x + fx / 2 > pallet.length + o || p.y + fy / 2 > pallet.width + o ? [i] : [];
  });
  if (outside.length) out.push({ key: "outside", boxes: outside });
  return out;
}

export interface Stats {
  perLayer: number;
  boxes: number;
  /** Height of the full stack above the pallet's boards, mm. */
  height: number;
  /** kg on the pallet when full. */
  mass: number;
  /** How much of the pallet's top a layer covers, %. */
  cover: number;
}

export function stats(d: Design): Stats {
  const perLayer = firstLayer(d).length;
  const area = d.pallet.length * d.pallet.width;
  return {
    perLayer,
    boxes: perLayer * d.layers,
    height: round(d.layers * d.box.height),
    mass: round(perLayer * d.layers * d.box.mass),
    cover: area > 0 ? Math.round((100 * perLayer * d.box.length * d.box.width) / area) : 0,
  };
}

/** Snap a hand-moved box to `step` mm and keep it on the pallet (with its overhang). */
export function snap(d: Design, p: Place, step = 5): Place {
  const [fx, fy] = footprint(d.box, p.turned);
  const o = d.pallet.overhang;
  const clamp = (v: number, lo: number, hi: number) => Math.min(Math.max(v, lo), Math.max(lo, hi));
  const s = (v: number) => Math.round(v / step) * step;
  return {
    x: round(clamp(s(p.x), fx / 2 - o, d.pallet.length + o - fx / 2)),
    y: round(clamp(s(p.y), fy / 2 - o, d.pallet.width + o - fy / 2)),
    turned: p.turned,
  };
}

/**
 * Where a new box goes on a layer laid by hand: the first free spot from the start corner on
 * a grid of 10 mm, or null when none is left.
 */
export function freeSpot(d: Design, places: Place[], turned: boolean): Place | null {
  const [fx, fy] = footprint(d.box, turned);
  const o = d.pallet.overhang;
  for (let y = fy / 2 - o; y <= d.pallet.width + o - fy / 2 + EPS; y += 10) {
    for (let x = fx / 2 - o; x <= d.pallet.length + o - fx / 2 + EPS; x += 10) {
      const p = { x: round(x), y: round(y), turned };
      if (!places.some((q) => overlaps(d.box, p, q))) return p;
    }
  }
  return null;
}
