// The picture beside the controls: the face and its passes, or the drawing's strokes, seen in
// the work frame (its X to the right, its Y up), with the frame's axes at its origin.

import type { Pt } from "./glue";
import type { Face, Pass } from "./spray";

export interface Colors {
  bg: string;
  line: string;
  text: string;
  text3: string;
  accent: string;
  part: string;
  spray: string;
  x: string;
  y: string;
}

interface Map2 {
  at: (p: Pt) => Pt;
  scale: number;
}

/** Fit the box [x0, y0]–[x1, y1] (with the origin) into w × h, Y up. */
function fit(points: Pt[], w: number, h: number, origin = true): Map2 {
  const xs = [...(origin ? [0] : []), ...points.map((p) => p[0])];
  const ys = [...(origin ? [0] : []), ...points.map((p) => p[1])];
  const [x0, x1, y0, y1] = [Math.min(...xs), Math.max(...xs), Math.min(...ys), Math.max(...ys)];
  const pad = 36;
  const scale = Math.min((w - 2 * pad) / Math.max(1, x1 - x0), (h - 2 * pad) / Math.max(1, y1 - y0));
  const cx = (x0 + x1) / 2;
  const cy = (y0 + y1) / 2;
  return { at: ([x, y]) => [w / 2 + (x - cx) * scale, h / 2 - (y - cy) * scale], scale };
}

function axes(g: CanvasRenderingContext2D, m: Map2, c: Colors) {
  const o = m.at([0, 0]);
  const arrow = (to: Pt, color: string, label: string) => {
    g.strokeStyle = color;
    g.fillStyle = color;
    g.lineWidth = 2;
    g.beginPath();
    g.moveTo(o[0], o[1]);
    g.lineTo(to[0], to[1]);
    g.stroke();
    g.font = "11px system-ui, sans-serif";
    g.fillText(label, to[0] + 4, to[1] - 4);
  };
  arrow([o[0] + 34, o[1]], c.x, "X");
  arrow([o[0], o[1] - 34], c.y, "Y");
}

function arrowHead(g: CanvasRenderingContext2D, a: Pt, b: Pt, size = 7) {
  const ang = Math.atan2(b[1] - a[1], b[0] - a[0]);
  g.beginPath();
  g.moveTo(b[0], b[1]);
  g.lineTo(b[0] - size * Math.cos(ang - 0.4), b[1] - size * Math.sin(ang - 0.4));
  g.lineTo(b[0] - size * Math.cos(ang + 0.4), b[1] - size * Math.sin(ang + 0.4));
  g.closePath();
  g.fill();
}

/** The face, the band each pass sprays, the passes and the moves between them. */
export function drawFace(g: CanvasRenderingContext2D, w: number, h: number, face: Face, passes: Pass[], c: Colors) {
  g.clearRect(0, 0, w, h);
  const all: Pt[] = [[face.length, face.width], ...passes.flatMap((p) => [p.from, p.to])];
  const m = fit(all, w, h);
  // The face.
  const [a, b] = [m.at([0, 0]), m.at([face.length, face.width])];
  g.fillStyle = c.part;
  g.fillRect(a[0], b[1], b[0] - a[0], a[1] - b[1]);
  g.strokeStyle = c.line;
  g.lineWidth = 1;
  g.strokeRect(a[0], b[1], b[0] - a[0], a[1] - b[1]);
  // What each pass covers.
  g.lineCap = "butt";
  for (const p of passes) {
    g.strokeStyle = c.spray;
    g.lineWidth = Math.max(1, face.spray * m.scale);
    g.beginPath();
    g.moveTo(...m.at(p.from));
    g.lineTo(...m.at(p.to));
    g.stroke();
  }
  // Between passes, the gun off.
  g.setLineDash([4, 4]);
  g.strokeStyle = c.text3;
  g.lineWidth = 1;
  for (let i = 1; i < passes.length; i++) {
    g.beginPath();
    g.moveTo(...m.at(passes[i - 1].to));
    g.lineTo(...m.at(passes[i].from));
    g.stroke();
  }
  g.setLineDash([]);
  // The passes, the gun on.
  g.strokeStyle = c.accent;
  g.fillStyle = c.accent;
  g.lineWidth = 2;
  for (const p of passes) {
    const [s, e] = [m.at(p.from), m.at(p.to)];
    g.beginPath();
    g.moveTo(...s);
    g.lineTo(...e);
    g.stroke();
    arrowHead(g, s, e);
  }
  if (passes[0]) {
    const s = m.at(passes[0].from);
    g.beginPath();
    g.arc(s[0], s[1], 4, 0, Math.PI * 2);
    g.fill();
  }
  axes(g, m, c);
}

/** The strokes in the order they are laid, numbered at their start, the moves between them dashed. */
export function drawBeads(g: CanvasRenderingContext2D, w: number, h: number, strokes: Pt[][], c: Colors, empty: string) {
  g.clearRect(0, 0, w, h);
  if (!strokes.length) {
    g.fillStyle = c.text3;
    g.font = "13px system-ui, sans-serif";
    g.textAlign = "center";
    g.fillText(empty, w / 2, h / 2);
    g.textAlign = "start";
    return;
  }
  const m = fit(strokes.flat(), w, h);
  g.setLineDash([4, 4]);
  g.strokeStyle = c.text3;
  g.lineWidth = 1;
  let at: Pt = [0, 0];
  for (const s of strokes) {
    g.beginPath();
    g.moveTo(...m.at(at));
    g.lineTo(...m.at(s[0]));
    g.stroke();
    at = s[s.length - 1];
  }
  g.setLineDash([]);
  g.strokeStyle = c.accent;
  g.fillStyle = c.accent;
  g.lineWidth = 2;
  g.lineJoin = "round";
  strokes.forEach((s, i) => {
    g.beginPath();
    s.forEach((p, k) => (k ? g.lineTo(...m.at(p)) : g.moveTo(...m.at(p))));
    g.stroke();
    const p0 = m.at(s[0]);
    g.beginPath();
    g.arc(p0[0], p0[1], 3.5, 0, Math.PI * 2);
    g.fill();
    g.font = "11px system-ui, sans-serif";
    g.fillText(String(i + 1), p0[0] + 5, p0[1] - 5);
  });
  axes(g, m, c);
}

/**
 * A painting taught by hand, seen from above in robot coordinates: the hand's path while it
 * was recorded (thin), the strokes the program paints (thick, numbered), the moves between
 * them (dashed).
 */
export function drawHand(g: CanvasRenderingContext2D, w: number, h: number, path: Pt[], strokes: Pt[][], c: Colors, empty: string) {
  g.clearRect(0, 0, w, h);
  const all = [...path, ...strokes.flat()];
  if (all.length < 2) {
    g.fillStyle = c.text3;
    g.font = "13px system-ui, sans-serif";
    g.textAlign = "center";
    g.fillText(empty, w / 2, h / 2);
    g.textAlign = "start";
    return;
  }
  const m = fit(all, w, h, false);
  g.lineJoin = "round";
  g.strokeStyle = c.line;
  g.lineWidth = 1;
  g.beginPath();
  path.forEach((p, k) => (k ? g.lineTo(...m.at(p)) : g.moveTo(...m.at(p))));
  g.stroke();
  g.setLineDash([4, 4]);
  g.strokeStyle = c.text3;
  for (let i = 1; i < strokes.length; i++) {
    g.beginPath();
    g.moveTo(...m.at(strokes[i - 1][strokes[i - 1].length - 1]));
    g.lineTo(...m.at(strokes[i][0]));
    g.stroke();
  }
  g.setLineDash([]);
  g.strokeStyle = c.accent;
  g.fillStyle = c.accent;
  g.lineWidth = 3;
  strokes.forEach((s, i) => {
    g.beginPath();
    s.forEach((p, k) => (k ? g.lineTo(...m.at(p)) : g.moveTo(...m.at(p))));
    g.stroke();
    const p0 = m.at(s[0]);
    g.beginPath();
    g.arc(p0[0], p0[1], 3.5, 0, Math.PI * 2);
    g.fill();
    g.font = "11px system-ui, sans-serif";
    g.fillText(String(i + 1), p0[0] + 5, p0[1] - 5);
  });
  // A 50 mm scale bar, bottom left.
  const bar = 50 * m.scale;
  g.strokeStyle = c.text3;
  g.fillStyle = c.text3;
  g.lineWidth = 1;
  g.beginPath();
  g.moveTo(16, h - 16);
  g.lineTo(16 + bar, h - 16);
  g.stroke();
  g.font = "11px system-ui, sans-serif";
  g.fillText("50 mm", 16, h - 22);
}
