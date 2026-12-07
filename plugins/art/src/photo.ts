// A photo turned into lines a pen can draw. The picture is grey levels, 0 black to 1
// white; dark parts get more ink. Strokes are in millimetres on the paper, centred on 0,
// Y up, inside `width` × `height` (the picture keeps its proportions). Pure.

import type { Art, Pt } from "./patterns";

export interface Gray {
  width: number;
  height: number;
  /** Row by row from the top, 0 (black) to 1 (white). */
  data: Float32Array;
}

export type PhotoStyle = "spiral" | "squiggle" | "hatch";
export const PHOTO_STYLES: readonly PhotoStyle[] = ["spiral", "squiggle", "hatch"];

export interface PhotoSettings {
  style: PhotoStyle;
  /** 1 (few lines) to 10 (many). */
  detail: number;
  /** -1 to 1. */
  contrast: number;
  width: number;
  height: number;
}

/** The picture's own aspect inside the box: its size on paper. */
export function photoSize(gray: Gray, width: number, height: number): { w: number; h: number } {
  const scale = Math.min(width / gray.width, height / gray.height);
  return { w: gray.width * scale, h: gray.height * scale };
}

/** RGBA pixels to grey levels (the eye's weights). */
export function toGray(rgba: Uint8ClampedArray, width: number, height: number): Gray {
  const data = new Float32Array(width * height);
  for (let i = 0; i < data.length; i++) {
    const r = rgba[i * 4], g = rgba[i * 4 + 1], b = rgba[i * 4 + 2], a = rgba[i * 4 + 3] / 255;
    data[i] = ((0.2126 * r + 0.7152 * g + 0.0722 * b) / 255) * a + (1 - a);
  }
  return { width, height, data };
}

/** How dark the picture is at a point of the paper (0 white … 1 black), with the contrast applied. */
function darkness(gray: Gray, size: { w: number; h: number }, contrast: number): (x: number, y: number) => number {
  const k = Math.exp(contrast * 1.5);
  return (x, y) => {
    const u = ((x + size.w / 2) / size.w) * (gray.width - 1);
    const v = ((size.h / 2 - y) / size.h) * (gray.height - 1);
    if (u < 0 || v < 0 || u > gray.width - 1 || v > gray.height - 1) return 0;
    const i = Math.floor(u), j = Math.floor(v);
    const fu = u - i, fv = v - j;
    const at = (a: number, b: number) => gray.data[Math.min(b, gray.height - 1) * gray.width + Math.min(a, gray.width - 1)];
    const value = (at(i, j) * (1 - fu) + at(i + 1, j) * fu) * (1 - fv) + (at(i, j + 1) * (1 - fu) + at(i + 1, j + 1) * fu) * fv;
    const d = 1 - value;
    return Math.min(1, Math.max(0, (d - 0.5) * k + 0.5));
  };
}

/** One spiral from the middle out, wiggling more where the picture is darker. */
function spiral(dark: (x: number, y: number) => number, size: { w: number; h: number }, detail: number): Pt[][] {
  const turns = 12 + detail * 6;
  const radius = Math.hypot(size.w, size.h) / 2;
  const gap = radius / turns;
  const strokes: Pt[][] = [];
  let stroke: Pt[] = [];
  let a = 0;
  for (;;) {
    const r = (a / (Math.PI * 2)) * gap;
    if (r > radius) break;
    const x = r * Math.cos(a);
    const y = r * Math.sin(a);
    const inside = Math.abs(x) <= size.w / 2 && Math.abs(y) <= size.h / 2;
    if (inside) {
      const d = dark(x, y);
      const wiggle = d * gap * 0.45 * Math.sin(a * (40 + detail * 6));
      stroke.push([x + wiggle * Math.cos(a), y + wiggle * Math.sin(a)]);
    } else if (stroke.length > 1) {
      strokes.push(stroke);
      stroke = [];
    } else stroke = [];
    // About 0.4 mm along the line per step.
    a += Math.min(0.2, 0.4 / Math.max(r, 1));
  }
  if (stroke.length > 1) strokes.push(stroke);
  return strokes;
}

/** Rows of lines that wave faster and wider where the picture is darker. */
function squiggle(dark: (x: number, y: number) => number, size: { w: number; h: number }, detail: number): Pt[][] {
  const rows = 20 + detail * 8;
  const gap = size.h / rows;
  const strokes: Pt[][] = [];
  for (let r = 0; r < rows; r++) {
    const y0 = size.h / 2 - gap * (r + 0.5);
    const forward = r % 2 === 0;
    const stroke: Pt[] = [];
    let phase = 0;
    const step = 0.4;
    for (let s = 0; s <= size.w; s += step) {
      const x = forward ? -size.w / 2 + s : size.w / 2 - s;
      const d = dark(x, y0);
      phase += step * (0.3 + d * 2.2);
      stroke.push([x, y0 + Math.sin(phase) * d * gap * 0.48]);
    }
    strokes.push(stroke);
  }
  return strokes;
}

/** Straight lines at an angle, cut to where the picture is darker than `level`. */
function hatchLines(dark: (x: number, y: number) => number, size: { w: number; h: number }, spacing: number, angle: number, level: number): Pt[][] {
  const [c, s] = [Math.cos(angle), Math.sin(angle)];
  const reach = Math.hypot(size.w, size.h) / 2;
  const strokes: Pt[][] = [];
  let n = 0;
  for (let off = -reach; off <= reach; off += spacing, n++) {
    let stroke: Pt[] = [];
    const flip = n % 2 === 1;
    for (let t0 = -reach; t0 <= reach; t0 += 0.5) {
      const t = flip ? -t0 : t0;
      const x = c * t - s * off;
      const y = s * t + c * off;
      const ink = Math.abs(x) <= size.w / 2 && Math.abs(y) <= size.h / 2 && dark(x, y) > level;
      if (ink) stroke.push([x, y]);
      else {
        if (stroke.length > 1) strokes.push(stroke);
        stroke = [];
      }
    }
    if (stroke.length > 1) strokes.push(stroke);
  }
  return strokes;
}

/** Hatching in up to four directions, the darker tones getting more of them. */
function hatch(dark: (x: number, y: number) => number, size: { w: number; h: number }, detail: number): Pt[][] {
  const spacing = Math.max(size.w, size.h) / (25 + detail * 10);
  return [
    ...hatchLines(dark, size, spacing, Math.PI / 4, 0.2),
    ...hatchLines(dark, size, spacing, -Math.PI / 4, 0.45),
    ...hatchLines(dark, size, spacing, 0, 0.65),
    ...hatchLines(dark, size, spacing * 0.7, Math.PI / 2, 0.82),
  ];
}

/** Only points that move: a pen does not need every 0.1 mm of a straight run. */
export function thin(stroke: Pt[], tolerance = 0.08): Pt[] {
  if (stroke.length < 3) return stroke;
  const out: Pt[] = [stroke[0]];
  for (let i = 1; i < stroke.length - 1; i++) {
    const a = out[out.length - 1];
    const b = stroke[i + 1];
    const p = stroke[i];
    const len = Math.hypot(b[0] - a[0], b[1] - a[1]) || 1;
    const off = Math.abs((b[0] - a[0]) * (a[1] - p[1]) - (a[0] - p[0]) * (b[1] - a[1])) / len;
    if (off > tolerance) out.push(p);
  }
  out.push(stroke[stroke.length - 1]);
  return out;
}

export function photo(gray: Gray, settings: PhotoSettings): Art {
  const size = photoSize(gray, settings.width, settings.height);
  const detail = Math.max(1, Math.min(10, Math.round(settings.detail)));
  const dark = darkness(gray, size, settings.contrast);
  const make = { spiral, squiggle, hatch }[settings.style];
  return [make(dark, size, detail).map((s) => thin(s)).filter((s) => s.length > 1)];
}
