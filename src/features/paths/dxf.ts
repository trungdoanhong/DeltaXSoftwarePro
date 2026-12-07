// Read the shapes of a DXF file (text form): lines, polylines with bulges, circles, arcs,
// ellipses and splines of the drawing itself. Text, dimensions, hatches and block inserts
// are left out and counted. Pure. OWNER: ui-paths.
import { arcSegs, arcStart, transformPath, type Drawing, type Pt, type Seg, type Subpath } from "./geometry";

interface Pair {
  code: number;
  value: string;
}

/** Millimetres per drawing unit for `$INSUNITS`; drawings that do not say are taken as mm. */
const UNITS: Record<number, number> = { 1: 25.4, 2: 304.8, 4: 1, 5: 10, 6: 1000 };

const SKIPPED: Record<string, string> = {
  TEXT: "text",
  MTEXT: "text",
  ATTRIB: "text",
  ATTDEF: "text",
  INSERT: "block",
  IMAGE: "image",
};

function pairs(text: string): Pair[] {
  const lines = text.split(/\r\n|\r|\n/);
  const out: Pair[] = [];
  for (let i = 0; i + 1 < lines.length; i += 2) {
    const code = Number(lines[i].trim());
    if (!Number.isInteger(code)) throw new Error("This is not a DXF file in text form.");
    out.push({ code, value: lines[i + 1].trim() });
  }
  return out;
}

/** The first value of a group code in an entity, as a number. */
function value(entity: Pair[], code: number, fallback = 0): number {
  const found = entity.find((p) => p.code === code);
  const n = found ? Number(found.value) : Number.NaN;
  return Number.isFinite(n) ? n : fallback;
}

function all(entity: Pair[], code: number): number[] {
  return entity.filter((p) => p.code === code).map((p) => Number(p.value)).filter(Number.isFinite);
}

/** The arc from `from` to `to` that a polyline bulge stands for (bulge = tan of a quarter of its angle). */
function bulgeArc(from: Pt, to: Pt, bulge: number): Seg[] {
  const dx = to[0] - from[0];
  const dy = to[1] - from[1];
  const chord = Math.hypot(dx, dy);
  if (Math.abs(bulge) < 1e-9 || chord < 1e-12) return [{ to }];
  const angle = 4 * Math.atan(bulge);
  const radius = chord / (2 * Math.sin(Math.abs(angle) / 2));
  // The centre lies left of the way of travel for a counter-clockwise arc.
  const offset = chord / 2 / Math.tan(angle / 2);
  const cx = (from[0] + to[0]) / 2 - (dy / chord) * offset;
  const cy = (from[1] + to[1]) / 2 + (dx / chord) * offset;
  const segs = arcSegs(cx, cy, radius, radius, Math.atan2(from[1] - cy, from[0] - cx), angle);
  const last = segs[segs.length - 1];
  segs[segs.length - 1] = "c1" in last ? { ...last, to } : { to };
  return segs;
}

interface Vertex {
  at: Pt;
  bulge: number;
}

function polyline(vertices: Vertex[], closed: boolean): Subpath[] {
  if (vertices.length < 2) return [];
  const segs: Seg[] = [];
  for (let i = 1; i < vertices.length; i++) segs.push(...bulgeArc(vertices[i - 1].at, vertices[i].at, vertices[i - 1].bulge));
  const last = vertices[vertices.length - 1];
  // The closing piece of a closed polyline can be an arc too.
  if (closed && Math.abs(last.bulge) > 1e-9) segs.push(...bulgeArc(last.at, vertices[0].at, last.bulge));
  return [{ start: vertices[0].at, segs, closed }];
}

/** The vertices of an LWPOLYLINE: each 10 starts one, the 20 and 42 after it belong to it. */
function lightVertices(entity: Pair[]): Vertex[] {
  const out: Vertex[] = [];
  for (const p of entity) {
    const n = Number(p.value);
    if (p.code === 10) out.push({ at: [Number.isFinite(n) ? n : 0, 0], bulge: 0 });
    else if (out.length === 0 || !Number.isFinite(n)) continue;
    else if (p.code === 20) out[out.length - 1].at[1] = n;
    else if (p.code === 42) out[out.length - 1].bulge = n;
  }
  return out;
}

/** A point of a B-spline (de Boor), with weights when the spline has them. */
function splinePoint(degree: number, knots: number[], controls: Pt[], weights: number[], t: number): Pt {
  const n = controls.length;
  let span = degree;
  while (span < n - 1 && t >= knots[span + 1]) span++;
  const d: [number, number, number][] = [];
  for (let j = 0; j <= degree; j++) {
    const i = span - degree + j;
    const w = weights[i] ?? 1;
    d.push([controls[i][0] * w, controls[i][1] * w, w]);
  }
  for (let r = 1; r <= degree; r++) {
    for (let j = degree; j >= r; j--) {
      const i = span - degree + j;
      const width = knots[i + degree - r + 1] - knots[i];
      const a = width > 1e-12 ? (t - knots[i]) / width : 0;
      d[j] = [(1 - a) * d[j - 1][0] + a * d[j][0], (1 - a) * d[j - 1][1] + a * d[j][1], (1 - a) * d[j - 1][2] + a * d[j][2]];
    }
  }
  const [x, y, w] = d[degree];
  return [x / (w || 1), y / (w || 1)];
}

function spline(entity: Pair[]): Subpath[] {
  const closed = (value(entity, 70) & 1) === 1;
  const xs = all(entity, 10);
  const ys = all(entity, 20);
  const controls: Pt[] = xs.map((x, i): Pt => [x, ys[i] ?? 0]);
  const degree = Math.max(1, Math.round(value(entity, 71, 3)));
  const knots = all(entity, 40);
  if (controls.length > degree && knots.length >= controls.length + degree + 1) {
    const weights = all(entity, 41);
    const from = knots[degree];
    const to = knots[controls.length];
    const steps = Math.min(2000, Math.max(16, (controls.length - degree) * 16));
    const points: Pt[] = [];
    for (let i = 0; i <= steps; i++) {
      // The last sample sits just inside the range so it falls in the last span.
      const t = i === steps ? to - (to - from) * 1e-9 : from + ((to - from) * i) / steps;
      points.push(splinePoint(degree, knots, controls, weights, t));
    }
    return [{ start: points[0], segs: points.slice(1).map((p) => ({ to: p })), closed }];
  }
  // No usable control points: join the points the curve was fitted through.
  const fx = all(entity, 11);
  const fy = all(entity, 21);
  const fit: Pt[] = fx.map((x, i): Pt => [x, fy[i] ?? 0]);
  const through = fit.length >= 2 ? fit : controls;
  if (through.length < 2) return [];
  return [{ start: through[0], segs: through.slice(1).map((p) => ({ to: p })), closed }];
}

/** Flat entities drawn on a plane that faces down are mirrored left to right. */
function facing(entity: Pair[], paths: Subpath[]): Subpath[] {
  return value(entity, 230, 1) < 0 ? paths.map((p) => transformPath(p, [-1, 0, 0, 1, 0, 0])) : paths;
}

function shape(type: string, entity: Pair[], vertices: Vertex[]): Subpath[] | null {
  const rad = (deg: number) => (deg * Math.PI) / 180;
  switch (type) {
    case "LINE": {
      const from: Pt = [value(entity, 10), value(entity, 20)];
      const to: Pt = [value(entity, 11), value(entity, 21)];
      return [{ start: from, segs: [{ to }], closed: false }];
    }
    case "LWPOLYLINE":
      return facing(entity, polyline(lightVertices(entity), (value(entity, 70) & 1) === 1));
    case "POLYLINE":
      return facing(entity, polyline(vertices, (value(entity, 70) & 1) === 1));
    case "CIRCLE": {
      const [cx, cy, r] = [value(entity, 10), value(entity, 20), value(entity, 40)];
      if (!(r > 0)) return [];
      return facing(entity, [{ start: arcStart(cx, cy, r, r, 0), segs: arcSegs(cx, cy, r, r, 0, 2 * Math.PI), closed: true }]);
    }
    case "ARC": {
      const [cx, cy, r] = [value(entity, 10), value(entity, 20), value(entity, 40)];
      if (!(r > 0)) return [];
      const start = rad(value(entity, 50));
      let sweep = rad(value(entity, 51)) - start;
      while (sweep <= 1e-12) sweep += 2 * Math.PI;
      return facing(entity, [{ start: arcStart(cx, cy, r, r, start), segs: arcSegs(cx, cy, r, r, start, sweep), closed: false }]);
    }
    case "ELLIPSE": {
      const [cx, cy] = [value(entity, 10), value(entity, 20)];
      const [mx, my] = [value(entity, 11), value(entity, 21)];
      const rx = Math.hypot(mx, my);
      const ry = rx * value(entity, 40, 1);
      if (!(rx > 0) || !(ry > 0)) return [];
      const tilt = Math.atan2(my, mx);
      const start = value(entity, 41, 0);
      let sweep = value(entity, 42, 2 * Math.PI) - start;
      while (sweep <= 1e-12) sweep += 2 * Math.PI;
      const whole = sweep >= 2 * Math.PI - 1e-9;
      // Seen from below, the same ellipse turns the other way.
      const turn = value(entity, 230, 1) < 0 ? -sweep : sweep;
      const from = value(entity, 230, 1) < 0 ? -start : start;
      return [{ start: arcStart(cx, cy, rx, ry, from, tilt), segs: arcSegs(cx, cy, rx, ry, from, turn, tilt), closed: whole }];
    }
    case "SPLINE":
      return spline(entity);
    default:
      return null;
  }
}

/** Read a DXF file. Throws an Error with a plain message when it is not one. */
export function parseDxf(text: string): Drawing {
  if (text.includes("AutoCAD Binary DXF")) throw new Error("This DXF file is in binary form. Save it as text (ASCII) DXF.");
  const list = pairs(text);
  const paths: Subpath[] = [];
  const skipped: Record<string, number> = {};
  let unitMm = 1;
  let section = "";
  let seenSection = false;

  let i = 0;
  while (i < list.length) {
    const pair = list[i];
    if (pair.code === 0 && pair.value === "SECTION") {
      section = list[i + 1]?.code === 2 ? list[i + 1].value.toUpperCase() : "";
      seenSection = true;
      i += 2;
      continue;
    }
    if (pair.code === 0 && pair.value === "ENDSEC") {
      section = "";
      i++;
      continue;
    }
    if (section === "HEADER" && pair.code === 9 && pair.value === "$INSUNITS") {
      const unit = list[i + 1]?.code === 70 ? Number(list[i + 1].value) : 0;
      unitMm = UNITS[unit] ?? 1;
      i += 2;
      continue;
    }
    if (section !== "ENTITIES" || pair.code !== 0) {
      i++;
      continue;
    }
    // One entity: from its type up to the next code 0.
    const type = pair.value.toUpperCase();
    let end = i + 1;
    while (end < list.length && list[end].code !== 0) end++;
    const entity = list.slice(i + 1, end);
    const vertices: Vertex[] = [];
    if (type === "POLYLINE") {
      // Its vertices follow as entities of their own, up to SEQEND.
      while (end < list.length && list[end].code === 0 && list[end].value.toUpperCase() === "VERTEX") {
        let next = end + 1;
        while (next < list.length && list[next].code !== 0) next++;
        const vertex = list.slice(end + 1, next);
        vertices.push({ at: [value(vertex, 10), value(vertex, 20)], bulge: value(vertex, 42) });
        end = next;
      }
    }
    // Paper space (layout sheets) is not the drawing.
    const shown = value(entity, 67) !== 1 && value(entity, 60) !== 1;
    if (shown && type !== "SEQEND" && type !== "VERTEX") {
      const found = shape(type, entity, vertices);
      if (found) paths.push(...found.filter((p) => p.segs.length > 0));
      else {
        const kind = SKIPPED[type] ?? "other";
        skipped[kind] = (skipped[kind] ?? 0) + 1;
      }
    }
    i = end;
  }
  if (!seenSection) throw new Error("This is not a DXF file in text form.");
  return { paths, unitMm, yDown: false, skipped };
}
