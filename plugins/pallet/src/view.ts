// The pictures of the pallet: from above (a layer, where boxes are moved by hand) and in 3D
// (the whole stack, turned by dragging). Plain canvas drawing; the page gives the colours.

import { footprint, layer, placeOrder, type Design, type Place } from "./pattern";

export interface Colors {
  bg: string;
  line: string;
  text: string;
  text3: string;
  accent: string;
  danger: string;
  success: string;
  wood: string;
  box: string;
}

/** How the top view maps the pallet's mm to the canvas' pixels. */
export interface TopMap {
  scale: number;
  /** Canvas pixel of the pallet's X 0, Y 0 (Y goes up on the screen). */
  ox: number;
  oy: number;
}

export function topMap(d: Design, w: number, h: number, extra: [number, number, number, number] = [0, 0, 0, 0]): TopMap {
  const o = d.pallet.overhang;
  const [x0, y0, x1, y1] = [Math.min(-o, extra[0]), Math.min(-o, extra[1]), Math.max(d.pallet.length + o, extra[2]), Math.max(d.pallet.width + o, extra[3])];
  const pad = 28;
  const scale = Math.max(0.01, Math.min((w - 2 * pad) / (x1 - x0 || 1), (h - 2 * pad) / (y1 - y0 || 1)));
  return { scale, ox: (w - (x1 - x0) * scale) / 2 - x0 * scale, oy: (h + (y1 - y0) * scale) / 2 + y0 * scale };
}

export const toScreen = (m: TopMap, x: number, y: number): [number, number] => [m.ox + x * m.scale, m.oy - y * m.scale];
export const fromScreen = (m: TopMap, sx: number, sy: number): [number, number] => [(sx - m.ox) / m.scale, (m.oy - sy) / m.scale];

/** The box of `places` under a pallet point, or -1. */
export function boxAt(d: Design, places: Place[], x: number, y: number): number {
  for (let i = places.length - 1; i >= 0; i--) {
    const p = places[i];
    const [fx, fy] = footprint(d.box, p.turned);
    if (Math.abs(x - p.x) <= fx / 2 && Math.abs(y - p.y) <= fy / 2) return i;
  }
  return -1;
}

export interface TopOptions {
  /** Which layer (from 0). */
  layer: number;
  /** The first layer laid by hand: its boxes in their own order, numbered by it. */
  editing: Place[] | null;
  selected: number;
  bad: Set<number>;
  /** Where the robot's base is, in pallet mm (an arrow toward it when it is off the picture). */
  robot: [number, number] | null;
  colors: Colors;
  words: { robot: string; start: string };
}

export function drawTop(ctx: CanvasRenderingContext2D, w: number, h: number, d: Design, o: TopOptions) {
  const c = o.colors;
  ctx.clearRect(0, 0, w, h);
  const m = topMap(d, w, h);
  const rect = (x0: number, y0: number, x1: number, y1: number) => {
    const [a, b] = toScreen(m, x0, y1);
    ctx.rect(a, b, (x1 - x0) * m.scale, (y1 - y0) * m.scale);
  };
  // The pallet, its boards and its overhang.
  ctx.fillStyle = c.wood;
  ctx.globalAlpha = 0.35;
  ctx.beginPath();
  rect(0, 0, d.pallet.length, d.pallet.width);
  ctx.fill();
  ctx.globalAlpha = 1;
  ctx.strokeStyle = c.wood;
  ctx.lineWidth = 1;
  for (let i = 0; i < 7; i++) {
    const y = (d.pallet.width * (i + 0.5)) / 7;
    const [a, b] = toScreen(m, 0, y);
    ctx.beginPath();
    ctx.moveTo(a, b);
    ctx.lineTo(a + d.pallet.length * m.scale, b);
    ctx.globalAlpha = 0.25;
    ctx.stroke();
    ctx.globalAlpha = 1;
  }
  if (d.pallet.overhang > 0) {
    ctx.setLineDash([4, 4]);
    ctx.strokeStyle = c.text3;
    ctx.beginPath();
    rect(-d.pallet.overhang, -d.pallet.overhang, d.pallet.length + d.pallet.overhang, d.pallet.width + d.pallet.overhang);
    ctx.stroke();
    ctx.setLineDash([]);
  }
  // The boxes, numbered in the order they go down.
  const places = o.editing ?? layer(d, o.layer);
  // Numbered in the order the robot puts them down, also on a layer laid by hand.
  const order = placeOrder(d, places);
  const number = (p: Place) => order.indexOf(p) + 1;
  places.forEach((p, i) => {
    const [fx, fy] = footprint(d.box, p.turned);
    const bad = o.bad.has(i) && (o.editing || o.layer === 0);
    ctx.beginPath();
    rect(p.x - fx / 2, p.y - fy / 2, p.x + fx / 2, p.y + fy / 2);
    ctx.fillStyle = bad ? c.danger : c.box;
    ctx.globalAlpha = bad ? 0.45 : 0.9;
    ctx.fill();
    ctx.globalAlpha = 1;
    ctx.lineWidth = i === o.selected ? 3 : 1;
    ctx.strokeStyle = i === o.selected ? c.accent : c.line;
    ctx.stroke();
    // A strip along the box's length shows which way it lies.
    const [sx, sy] = toScreen(m, p.x, p.y);
    ctx.strokeStyle = c.text3;
    ctx.lineWidth = 1;
    ctx.beginPath();
    const half = (Math.max(fx, fy) / 2 - 12) * m.scale;
    if (p.turned) {
      ctx.moveTo(sx, sy - half);
      ctx.lineTo(sx, sy + half);
    } else {
      ctx.moveTo(sx - half, sy);
      ctx.lineTo(sx + half, sy);
    }
    ctx.globalAlpha = 0.35;
    ctx.stroke();
    ctx.globalAlpha = 1;
    ctx.fillStyle = c.text;
    ctx.font = "600 12px sans-serif";
    ctx.textAlign = "center";
    ctx.textBaseline = "middle";
    ctx.fillText(String(number(p)), sx, sy);
    ctx.textAlign = "start";
    ctx.textBaseline = "alphabetic";
  });

  // The frame's origin and axes.
  const [ox, oy] = toScreen(m, 0, 0);
  ctx.lineWidth = 2;
  ctx.strokeStyle = "#dc2626";
  ctx.beginPath();
  ctx.moveTo(ox, oy);
  ctx.lineTo(ox + 36, oy);
  ctx.stroke();
  ctx.strokeStyle = "#16a34a";
  ctx.beginPath();
  ctx.moveTo(ox, oy);
  ctx.lineTo(ox, oy - 36);
  ctx.stroke();
  ctx.font = "11px sans-serif";
  ctx.fillStyle = c.text3;
  ctx.fillText("X", ox + 38, oy + 4);
  ctx.fillText("Y", ox - 4, oy - 40);

  // Where the start corner is.
  const corner: [number, number] = [d.start[1] === "1" ? d.pallet.length : 0, d.start[3] === "1" ? d.pallet.width : 0];
  const [cx, cy] = toScreen(m, ...corner);
  ctx.fillStyle = c.accent;
  ctx.beginPath();
  ctx.arc(cx, cy, 5, 0, Math.PI * 2);
  ctx.fill();

  // The robot: a mark, or an arrow on the edge toward it.
  if (o.robot) {
    let [rx, ry] = toScreen(m, ...o.robot);
    const inside = rx > 8 && ry > 8 && rx < w - 8 && ry < h - 8;
    if (!inside) {
      const [mx, my] = [w / 2, h / 2];
      const k = Math.min((w / 2 - 14) / Math.abs(rx - mx || 1), (h / 2 - 14) / Math.abs(ry - my || 1));
      [rx, ry] = [mx + (rx - mx) * k, my + (ry - my) * k];
    }
    ctx.fillStyle = c.success;
    ctx.beginPath();
    ctx.arc(rx, ry, 7, 0, Math.PI * 2);
    ctx.fill();
    ctx.fillStyle = c.text;
    ctx.font = "11px sans-serif";
    ctx.fillText(o.words.robot + (inside ? "" : " →"), Math.min(rx + 10, w - 60), Math.max(ry - 8, 12));
  }
}

export interface View3D {
  yaw: number;
  pitch: number;
}

export interface Stack3DOptions {
  view: View3D;
  /** Layers shown, from the bottom. */
  layers: number;
  /** Boxes already on the pallet (drawn plain), the next one marked; null: all plain. */
  done: number | null;
  colors: Colors;
  robot: [number, number] | null;
  words: { robot: string };
}

type P3 = [number, number, number];

/** The stack in 3D, boxes drawn far to near. */
export function drawStack(ctx: CanvasRenderingContext2D, w: number, h: number, d: Design, o: Stack3DOptions) {
  const c = o.colors;
  ctx.clearRect(0, 0, w, h);
  const yaw = (o.view.yaw * Math.PI) / 180;
  const pitch = (o.view.pitch * Math.PI) / 180;
  const [cx, cy] = [d.pallet.length / 2, d.pallet.width / 2];
  const rot = (p: P3): P3 => {
    const x = p[0] - cx;
    const y = p[1] - cy;
    const xr = x * Math.cos(yaw) - y * Math.sin(yaw);
    const yr = x * Math.sin(yaw) + y * Math.cos(yaw);
    // Screen: X right, up is Z tilted by pitch; depth along the view.
    return [xr, yr * Math.sin(pitch) + p[2] * Math.cos(pitch), yr * Math.cos(pitch) - p[2] * Math.sin(pitch)];
  };
  const top = d.layers * d.box.height + 150;
  const span = Math.hypot(d.pallet.length, d.pallet.width) + 2 * d.pallet.overhang;
  const scale = Math.min(w / (span * 1.1), h / ((span * Math.sin(pitch) + top * Math.cos(pitch)) * 1.15));
  const base = h / 2 + ((top * Math.cos(pitch)) / 2) * scale;
  const screen = (p: P3): [number, number] => {
    const r = rot(p);
    return [w / 2 + r[0] * scale, base - r[1] * scale];
  };
  const depth = (p: P3) => rot(p)[2];

  // A cuboid as its faces, far to near within it.
  const cuboid = (x0: number, y0: number, z0: number, x1: number, y1: number, z1: number, fill: string, alpha: number, stroke: string) => {
    const v: P3[] = [
      [x0, y0, z0], [x1, y0, z0], [x1, y1, z0], [x0, y1, z0],
      [x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1],
    ];
    const faces: [number[], number][] = [
      [[4, 5, 6, 7], 1],
      [[0, 1, 5, 4], 0.8],
      [[1, 2, 6, 5], 0.7],
      [[2, 3, 7, 6], 0.8],
      [[3, 0, 4, 7], 0.7],
    ];
    faces
      .map(([f, shade]) => ({ f, shade, z: f.reduce((s, i) => s + depth(v[i]), 0) / 4 }))
      .sort((a, b) => b.z - a.z)
      .forEach(({ f, shade }) => {
        ctx.beginPath();
        f.forEach((i, k) => {
          const [sx, sy] = screen(v[i]);
          if (k === 0) ctx.moveTo(sx, sy);
          else ctx.lineTo(sx, sy);
        });
        ctx.closePath();
        ctx.fillStyle = fill;
        ctx.globalAlpha = alpha;
        ctx.fill();
        // Shade the sides darker than the top.
        ctx.fillStyle = "#000";
        ctx.globalAlpha = alpha * (1 - shade) * 0.9;
        ctx.fill();
        ctx.globalAlpha = 1;
        ctx.strokeStyle = stroke;
        ctx.lineWidth = 0.8;
        ctx.stroke();
      });
  };

  const items: { z: number; draw: () => void }[] = [];
  // The pallet: boards on blocks.
  items.push({ z: Infinity, draw: () => cuboid(0, 0, -140, d.pallet.length, d.pallet.width, 0, c.wood, 1, c.line) });
  let n = 0;
  for (let L = 0; L < Math.min(o.layers, d.layers); L++) {
    for (const p of placeOrder(d, layer(d, L))) {
      const [fx, fy] = footprint(d.box, p.turned);
      const g = 6;
      const box: P3[] = [[p.x - fx / 2 + g / 2, p.y - fy / 2 + g / 2, L * d.box.height], [p.x + fx / 2 - g / 2, p.y + fy / 2 - g / 2, (L + 1) * d.box.height - 2]];
      const index = n++;
      const next = o.done !== null && index === o.done;
      const missing = o.done !== null && index > o.done;
      const centre: P3 = [p.x, p.y, (L + 0.5) * d.box.height];
      items.push({
        z: depth(centre),
        draw: () => cuboid(box[0][0], box[0][1], box[0][2], box[1][0], box[1][1], box[1][2], next ? c.accent : c.box, missing ? 0.12 : 1, next ? c.accent : c.line),
      });
    }
  }
  items.sort((a, b) => b.z - a.z).forEach((i) => i.draw());

  // The robot's base, on the floor, if it is near.
  if (o.robot) {
    const [rx, ry] = screen([o.robot[0], o.robot[1], 0]);
    if (rx > 0 && ry > 0 && rx < w && ry < h) {
      ctx.fillStyle = c.success;
      ctx.beginPath();
      ctx.arc(rx, ry, 7, 0, Math.PI * 2);
      ctx.fill();
      ctx.fillStyle = c.text;
      ctx.font = "11px sans-serif";
      ctx.fillText(o.words.robot, rx + 10, ry - 6);
    }
  }
}
