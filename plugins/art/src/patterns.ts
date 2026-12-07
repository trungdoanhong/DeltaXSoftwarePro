// Patterns drawn from numbers: every one gives its strokes in millimetres on the paper,
// centred on 0, Y up, inside a `width` × `height` box, split into one group per pen.
// Pure and repeatable: the same settings and seed always give the same drawing.

export type Pt = [number, number];
/** One list of strokes per pen. */
export type Art = Pt[][][];

export type PatternKind = "spirograph" | "harmonograph" | "flow" | "truchet" | "rings";
export const PATTERNS: readonly PatternKind[] = ["spirograph", "harmonograph", "flow", "truchet", "rings"];

export interface PatternSettings {
  kind: PatternKind;
  seed: number;
  /** 1 (sparse, quick) to 10 (dense, slow). */
  detail: number;
  /** 1 to 3. */
  pens: number;
  width: number;
  height: number;
}

/** A small, fast, repeatable random source (mulberry32). */
export function random(seed: number): () => number {
  let a = (Math.floor(seed) >>> 0) + 0x6d2b79f5;
  return () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = a;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

const TAU = Math.PI * 2;

function emptyArt(pens: number): Art {
  return Array.from({ length: Math.max(1, Math.min(3, Math.round(pens))) }, () => []);
}

/** Scale and centre everything so it fills the box without bending its proportions. */
export function fit(art: Art, width: number, height: number): Art {
  let minX = Infinity, minY = Infinity, maxX = -Infinity, maxY = -Infinity;
  for (const pen of art) for (const s of pen) for (const [x, y] of s) {
    minX = Math.min(minX, x); maxX = Math.max(maxX, x);
    minY = Math.min(minY, y); maxY = Math.max(maxY, y);
  }
  if (!Number.isFinite(minX)) return art;
  const scale = Math.min(width / (maxX - minX || 1), height / (maxY - minY || 1));
  const cx = (minX + maxX) / 2;
  const cy = (minY + maxY) / 2;
  return art.map((pen) => pen.map((s) => s.map(([x, y]): Pt => [(x - cx) * scale, (y - cy) * scale])));
}

/** Hypotrochoids: a small wheel rolling inside a ring, several rings turned against each other. */
function spirograph(s: PatternSettings, rnd: () => number): Art {
  const art = emptyArt(s.pens);
  const rings = 2 + Math.round(s.detail / 2);
  const R = 100;
  const ratios = [[3, 7], [5, 13], [4, 11], [7, 17], [6, 19], [9, 23]];
  const [p, q] = ratios[Math.floor(rnd() * ratios.length)];
  const r = (R * p) / q;
  for (let k = 0; k < rings; k++) {
    const d = r * (0.45 + 0.5 * rnd());
    const turn = (k / rings) * (TAU / q) + rnd() * 0.05;
    const scale = 1 - k * (0.5 / rings);
    const steps = 160 * q;
    const stroke: Pt[] = [];
    for (let i = 0; i <= steps; i++) {
      const t = (i / steps) * TAU * p;
      const x = (R - r) * Math.cos(t) + d * Math.cos(((R - r) / r) * t);
      const y = (R - r) * Math.sin(t) - d * Math.sin(((R - r) / r) * t);
      const [c, sn] = [Math.cos(turn), Math.sin(turn)];
      stroke.push([(x * c - y * sn) * scale, (x * sn + y * c) * scale]);
    }
    art[k % art.length].push(stroke);
  }
  return art;
}

/** A harmonograph: two damped pendulums per axis, one long line per pen. */
function harmonograph(s: PatternSettings, rnd: () => number): Art {
  const art = emptyArt(s.pens);
  const steps = 2000 + s.detail * 1000;
  for (let pen = 0; pen < art.length; pen++) {
    const f = [2 + Math.round(rnd() * 2), 2 + Math.round(rnd() * 2), 2 + Math.round(rnd() * 2), 2 + Math.round(rnd() * 2)].map((v) => v + (rnd() - 0.5) * 0.02);
    const ph = [0, 1, 2, 3].map(() => rnd() * TAU);
    const damp = 0.0008 + rnd() * 0.0006;
    const stroke: Pt[] = [];
    for (let i = 0; i < steps; i++) {
      const t = i * 0.05;
      const e = Math.exp(-damp * i);
      const x = e * (Math.sin(f[0] * t + ph[0]) + Math.sin(f[1] * t + ph[1]));
      const y = e * (Math.sin(f[2] * t + ph[2]) + Math.sin(f[3] * t + ph[3]));
      stroke.push([x * 50 * (1 - pen * 0.12), y * 50 * (1 - pen * 0.12)]);
    }
    art[pen].push(stroke);
  }
  return art;
}

/** Smooth noise on a grid (value noise), for the flow field. */
function noise(rnd: () => number, size = 16): (x: number, y: number) => number {
  const grid = Array.from({ length: (size + 1) * (size + 1) }, () => rnd());
  const at = (i: number, j: number) => grid[((j % size) + size) % size * (size + 1) + (((i % size) + size) % size)];
  const smooth = (t: number) => t * t * (3 - 2 * t);
  return (x, y) => {
    const i = Math.floor(x), j = Math.floor(y);
    const u = smooth(x - i), v = smooth(y - j);
    const a = at(i, j), b = at(i + 1, j), c = at(i, j + 1), d = at(i + 1, j + 1);
    return a + (b - a) * u + (c - a) * v + (a - b - c + d) * u * v;
  };
}

/** Lines that follow a field of directions, like hair or wind. */
function flow(s: PatternSettings, rnd: () => number): Art {
  const art = emptyArt(s.pens);
  const field = noise(rnd);
  const [w, h] = [s.width, s.height];
  const lines = 60 + s.detail * 45;
  const step = Math.max(w, h) / 220;
  const zoom = 3 / Math.max(w, h);
  for (let n = 0; n < lines; n++) {
    let x = (rnd() - 0.5) * w;
    let y = (rnd() - 0.5) * h;
    const stroke: Pt[] = [[x, y]];
    const length = 30 + Math.floor(rnd() * 60);
    for (let i = 0; i < length; i++) {
      const angle = field(x * zoom + 8, y * zoom + 8) * TAU * 2;
      x += Math.cos(angle) * step;
      y += Math.sin(angle) * step;
      if (Math.abs(x) > w / 2 || Math.abs(y) > h / 2) break;
      stroke.push([x, y]);
    }
    if (stroke.length > 2) art[Math.floor(rnd() * art.length)].push(stroke);
  }
  return art;
}

function arc(cx: number, cy: number, r: number, from: number, to: number, steps = 10): Pt[] {
  const out: Pt[] = [];
  for (let i = 0; i <= steps; i++) {
    const a = from + ((to - from) * i) / steps;
    out.push([cx + r * Math.cos(a), cy + r * Math.sin(a)]);
  }
  return out;
}

/** Truchet tiles: two quarter circles per square, each square turned at random. */
function truchet(s: PatternSettings, rnd: () => number): Art {
  const art = emptyArt(s.pens);
  const columns = 4 + s.detail * 2;
  const size = s.width / columns;
  const rows = Math.max(1, Math.round(s.height / size));
  for (let j = 0; j < rows; j++) {
    for (let i = 0; i < columns; i++) {
      const x = (i - columns / 2) * size;
      const y = (j - rows / 2) * size;
      const pen = art[(i + j) % art.length];
      if (rnd() < 0.5) {
        pen.push(arc(x, y, size / 2, 0, Math.PI / 2));
        pen.push(arc(x + size, y + size, size / 2, Math.PI, Math.PI * 1.5));
      } else {
        pen.push(arc(x + size, y, size / 2, Math.PI / 2, Math.PI));
        pen.push(arc(x, y + size, size / 2, -Math.PI / 2, 0));
      }
    }
  }
  return art;
}

/** Wobbling rings around a few centres, which overlap into moiré. */
function rings(s: PatternSettings, rnd: () => number): Art {
  const art = emptyArt(s.pens);
  const count = 10 + s.detail * 5;
  art.forEach((pen, k) => {
    const cx = (rnd() - 0.5) * 30;
    const cy = (rnd() - 0.5) * 30;
    const wobble = 1 + Math.floor(rnd() * 5);
    const phase = rnd() * TAU;
    for (let n = 1; n <= count; n++) {
      const r = (n / count) * 50;
      const stroke: Pt[] = [];
      for (let i = 0; i <= 180; i++) {
        const a = (i / 180) * TAU;
        const rr = r * (1 + 0.06 * Math.sin(wobble * a + phase + n * 0.2 * (k + 1)));
        stroke.push([cx + rr * Math.cos(a), cy + rr * Math.sin(a)]);
      }
      pen.push(stroke);
    }
  });
  return art;
}

export function pattern(settings: PatternSettings): Art {
  const s = { ...settings, detail: Math.max(1, Math.min(10, Math.round(settings.detail))) };
  const rnd = random(s.seed);
  const made = { spirograph, harmonograph, flow, truchet, rings }[s.kind](s, rnd);
  return fit(made, s.width, s.height);
}
