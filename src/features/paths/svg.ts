// Read the shapes of an SVG file: paths, lines, polylines, polygons, rectangles, circles and
// ellipses, with the transforms of their groups. Text, images and <use> are left out and
// counted, so the dialog can say so. No DOM: the file is read as text. Pure. OWNER: ui-paths.
import { IDENTITY, arcSegs, arcStart, multiply, transformPath, type Drawing, type Matrix, type Pt, type Seg, type Subpath } from "./geometry";

const NUMBER = /[-+]?(?:\d+\.?\d*|\.\d+)(?:[eE][-+]?\d+)?/y;
const PX_MM = 25.4 / 96;

/** Elements whose content is not drawn where it stands. */
const HIDDEN = new Set(["defs", "clippath", "mask", "symbol", "pattern", "marker", "metadata", "style", "script", "title", "desc"]);
/** Things a robot path cannot be made from; the dialog names them. */
const COUNTED = new Set(["text", "image", "use"]);

type Attrs = Record<string, string>;

function attrsOf(text: string): Attrs {
  const out: Attrs = {};
  for (const m of text.matchAll(/([\w:.-]+)\s*=\s*(?:"([^"]*)"|'([^']*)')/g)) out[m[1].toLowerCase()] = m[2] ?? m[3] ?? "";
  return out;
}

function num(value: string | undefined, fallback = 0): number {
  if (value === undefined) return fallback;
  const parsed = parseFloat(value);
  return Number.isFinite(parsed) ? parsed : fallback;
}

/** A length with a unit ("210mm", "8.5in", "300") in millimetres; null when relative or absent. */
export function lengthMm(value: string | undefined): number | null {
  const m = /^\s*([-+]?(?:\d+\.?\d*|\.\d+)(?:[eE][-+]?\d+)?)\s*([a-z%]*)\s*$/i.exec(value ?? "");
  if (!m) return null;
  const n = parseFloat(m[1]);
  const factor: Record<string, number> = { "": PX_MM, px: PX_MM, mm: 1, cm: 10, in: 25.4, pt: 25.4 / 72, pc: 25.4 / 6 };
  const f = factor[m[2].toLowerCase()];
  return f === undefined || !(n > 0) ? null : n * f;
}

/** `transform="translate(10 20) rotate(30)"` as one matrix. */
export function parseTransform(text: string | undefined): Matrix {
  let m: Matrix = IDENTITY;
  for (const part of (text ?? "").matchAll(/(matrix|translate|scale|rotate|skewx|skewy)\s*\(([^)]*)\)/gi)) {
    const v = (part[2].match(/[-+]?(?:\d+\.?\d*|\.\d+)(?:[eE][-+]?\d+)?/g) ?? []).map(Number);
    const rad = (deg: number) => (deg * Math.PI) / 180;
    let next: Matrix = IDENTITY;
    switch (part[1].toLowerCase()) {
      case "matrix":
        if (v.length >= 6) next = [v[0], v[1], v[2], v[3], v[4], v[5]];
        break;
      case "translate":
        next = [1, 0, 0, 1, v[0] ?? 0, v[1] ?? 0];
        break;
      case "scale":
        next = [v[0] ?? 1, 0, 0, v[1] ?? v[0] ?? 1, 0, 0];
        break;
      case "rotate": {
        const [c, s] = [Math.cos(rad(v[0] ?? 0)), Math.sin(rad(v[0] ?? 0))];
        const turn: Matrix = [c, s, -s, c, 0, 0];
        next = v.length >= 3 ? multiply(multiply([1, 0, 0, 1, v[1], v[2]], turn), [1, 0, 0, 1, -v[1], -v[2]]) : turn;
        break;
      }
      case "skewx":
        next = [1, 0, Math.tan(rad(v[0] ?? 0)), 1, 0, 0];
        break;
      case "skewy":
        next = [1, Math.tan(rad(v[0] ?? 0)), 0, 1, 0, 0];
        break;
    }
    m = multiply(m, next);
  }
  return m;
}

/** The arc of an SVG path (`A rx ry tilt large sweep x y`) as curves from `from` to `to`. */
function svgArc(from: Pt, rx: number, ry: number, tiltDeg: number, large: boolean, sweep: boolean, to: Pt): Seg[] {
  rx = Math.abs(rx);
  ry = Math.abs(ry);
  if (rx < 1e-12 || ry < 1e-12 || (from[0] === to[0] && from[1] === to[1])) return [{ to }];
  const tilt = (tiltDeg * Math.PI) / 180;
  const [cos, sin] = [Math.cos(tilt), Math.sin(tilt)];
  const dx = (from[0] - to[0]) / 2;
  const dy = (from[1] - to[1]) / 2;
  const x1 = cos * dx + sin * dy;
  const y1 = -sin * dx + cos * dy;
  // Radii too small to reach are grown, as the SVG rules say.
  const grow = (x1 * x1) / (rx * rx) + (y1 * y1) / (ry * ry);
  if (grow > 1) {
    rx *= Math.sqrt(grow);
    ry *= Math.sqrt(grow);
  }
  const top = rx * rx * ry * ry - rx * rx * y1 * y1 - ry * ry * x1 * x1;
  const bottom = rx * rx * y1 * y1 + ry * ry * x1 * x1;
  const k = (large === sweep ? -1 : 1) * Math.sqrt(Math.max(0, top / bottom));
  const cxp = (k * rx * y1) / ry;
  const cyp = (-k * ry * x1) / rx;
  const cx = cos * cxp - sin * cyp + (from[0] + to[0]) / 2;
  const cy = sin * cxp + cos * cyp + (from[1] + to[1]) / 2;
  const start = Math.atan2((y1 - cyp) / ry, (x1 - cxp) / rx);
  const end = Math.atan2((-y1 - cyp) / ry, (-x1 - cxp) / rx);
  let turn = end - start;
  if (sweep && turn < 0) turn += 2 * Math.PI;
  if (!sweep && turn > 0) turn -= 2 * Math.PI;
  const segs = arcSegs(cx, cy, rx, ry, start, turn, tilt);
  // End exactly where the file says, not where rounding left the last curve.
  const last = segs[segs.length - 1];
  segs[segs.length - 1] = "c1" in last ? { ...last, to } : { to };
  return segs;
}

/** The subpaths of a path's `d` attribute. */
export function parsePathData(d: string): Subpath[] {
  const paths: Subpath[] = [];
  let current: Subpath | null = null;
  let at: Pt = [0, 0];
  let start: Pt = [0, 0];
  /** The last control point, for the smooth commands S and T. */
  let control: Pt | null = null;
  let controlOf = "";
  let pos = 0;

  const skip = () => {
    while (pos < d.length && /[\s,]/.test(d[pos])) pos++;
  };
  const number = (): number | null => {
    skip();
    NUMBER.lastIndex = pos;
    const m = NUMBER.exec(d);
    if (!m) return null;
    pos = NUMBER.lastIndex;
    return Number(m[0]);
  };
  /** Arc flags are a single 0 or 1 and may be written without a space after them. */
  const flag = (): boolean | null => {
    skip();
    const c = d[pos];
    if (c !== "0" && c !== "1") return null;
    pos++;
    return c === "1";
  };
  const begin = () => {
    if (!current) {
      current = { start: at, segs: [], closed: false };
      paths.push(current);
    }
    return current;
  };

  let command = "";
  while (pos < d.length) {
    skip();
    if (pos >= d.length) break;
    const letter = d[pos];
    if (/[a-zA-Z]/.test(letter)) {
      command = letter;
      pos++;
    } else if (command === "" || command === "Z" || command === "z") {
      break; // numbers without a command: the rest cannot be read
    }
    const rel = command === command.toLowerCase();
    const upper = command.toUpperCase();
    const point = (): Pt | null => {
      const x = number();
      const y = number();
      if (x === null || y === null) return null;
      return rel ? [at[0] + x, at[1] + y] : [x, y];
    };
    if (upper === "Z") {
      if (current) {
        (current as Subpath).closed = true;
        at = start;
      }
      current = null;
      control = null;
      continue;
    }
    if (upper === "M") {
      const to = point();
      if (!to) break;
      at = start = to;
      current = null;
      control = null;
      // More pairs after a move are lines.
      command = rel ? "l" : "L";
      continue;
    }
    let seg: Seg | Seg[] | null = null;
    let nextControl: Pt | null = null;
    if (upper === "L") {
      const to = point();
      if (to) seg = { to };
    } else if (upper === "H") {
      const x = number();
      if (x !== null) seg = { to: [rel ? at[0] + x : x, at[1]] };
    } else if (upper === "V") {
      const y = number();
      if (y !== null) seg = { to: [at[0], rel ? at[1] + y : y] };
    } else if (upper === "C") {
      const [c1, c2, to] = [point(), point(), point()];
      if (c1 && c2 && to) {
        seg = { c1, c2, to };
        nextControl = c2;
      }
    } else if (upper === "S") {
      const [c2, to] = [point(), point()];
      if (c2 && to) {
        const c1: Pt = control && controlOf === "C" ? [2 * at[0] - control[0], 2 * at[1] - control[1]] : at;
        seg = { c1, c2, to };
        nextControl = c2;
      }
    } else if (upper === "Q" || upper === "T") {
      const q: Pt | null = upper === "Q" ? point() : control && controlOf === "Q" ? [2 * at[0] - control[0], 2 * at[1] - control[1]] : at;
      const to = point();
      if (q && to) {
        // The same curve written with two control points.
        seg = {
          c1: [at[0] + (2 / 3) * (q[0] - at[0]), at[1] + (2 / 3) * (q[1] - at[1])],
          c2: [to[0] + (2 / 3) * (q[0] - to[0]), to[1] + (2 / 3) * (q[1] - to[1])],
          to,
        };
        nextControl = q;
      }
    } else if (upper === "A") {
      const [rx, ry, tilt] = [number(), number(), number()];
      const [large, sweep] = [flag(), flag()];
      const to = point();
      if (rx !== null && ry !== null && tilt !== null && large !== null && sweep !== null && to) {
        seg = svgArc(at, rx, ry, tilt, large, sweep, to);
      }
    }
    if (!seg) break; // a command that cannot be read ends the path where it got to
    const path = begin();
    const list = Array.isArray(seg) ? seg : [seg];
    path.segs.push(...list);
    at = list[list.length - 1].to;
    control = nextControl;
    controlOf = upper === "S" ? "C" : upper === "T" ? "Q" : upper;
  }
  return paths.filter((p) => p.segs.length > 0);
}

function pointsAttr(text: string | undefined): Pt[] {
  const values = ((text ?? "").match(/[-+]?(?:\d+\.?\d*|\.\d+)(?:[eE][-+]?\d+)?/g) ?? []).map(Number);
  const out: Pt[] = [];
  for (let i = 0; i + 1 < values.length; i += 2) out.push([values[i], values[i + 1]]);
  return out;
}

function polyline(points: Pt[], closed: boolean): Subpath[] {
  if (points.length < 2) return [];
  return [{ start: points[0], segs: points.slice(1).map((to) => ({ to })), closed }];
}

function ellipse(cx: number, cy: number, rx: number, ry: number): Subpath[] {
  if (!(rx > 0) || !(ry > 0)) return [];
  return [{ start: arcStart(cx, cy, rx, ry, 0), segs: arcSegs(cx, cy, rx, ry, 0, 2 * Math.PI), closed: true }];
}

function rect(a: Attrs): Subpath[] {
  const [x, y, w, h] = [num(a.x), num(a.y), num(a.width), num(a.height)];
  if (!(w > 0) || !(h > 0)) return [];
  let rx = a.rx !== undefined ? num(a.rx) : num(a.ry);
  let ry = a.ry !== undefined ? num(a.ry) : num(a.rx);
  rx = Math.min(Math.max(rx, 0), w / 2);
  ry = Math.min(Math.max(ry, 0), h / 2);
  if (rx === 0 || ry === 0) {
    return polyline(
      [
        [x, y],
        [x + w, y],
        [x + w, y + h],
        [x, y + h],
      ],
      true,
    );
  }
  const q = Math.PI / 2;
  const segs: Seg[] = [
    { to: [x + w - rx, y] },
    ...arcSegs(x + w - rx, y + ry, rx, ry, -q, q),
    { to: [x + w, y + h - ry] },
    ...arcSegs(x + w - rx, y + h - ry, rx, ry, 0, q),
    { to: [x + rx, y + h] },
    ...arcSegs(x + rx, y + h - ry, rx, ry, q, q),
    { to: [x, y + ry] },
    ...arcSegs(x + rx, y + ry, rx, ry, 2 * q, q),
  ];
  return [{ start: [x + rx, y], segs, closed: true }];
}

function shape(name: string, a: Attrs): Subpath[] {
  switch (name) {
    case "path":
      return parsePathData(a.d ?? "");
    case "line":
      return polyline(
        [
          [num(a.x1), num(a.y1)],
          [num(a.x2), num(a.y2)],
        ],
        false,
      );
    case "polyline":
      return polyline(pointsAttr(a.points), false);
    case "polygon":
      return polyline(pointsAttr(a.points), true);
    case "rect":
      return rect(a);
    case "circle":
      return ellipse(num(a.cx), num(a.cy), num(a.r), num(a.r));
    case "ellipse":
      return ellipse(num(a.cx), num(a.cy), num(a.rx), num(a.ry));
    default:
      return [];
  }
}

const invisible = (a: Attrs) =>
  a.display === "none" || a.visibility === "hidden" || /(?:^|;)\s*display\s*:\s*none/i.test(a.style ?? "");

/** Read an SVG file. Throws an Error with a plain message when it is not one. */
export function parseSvg(text: string): Drawing {
  const source = text.replace(/<!--[\s\S]*?-->/g, "").replace(/<!\[CDATA\[[\s\S]*?\]\]>/g, "");
  const paths: Subpath[] = [];
  const skipped: Record<string, number> = {};
  /** One entry per open element: its transform, and whether its content is drawn. */
  const stack: { name: string; matrix: Matrix; shown: boolean }[] = [];
  let unitMm = PX_MM;
  let seenRoot = false;

  for (const tag of source.matchAll(/<(\/?)([A-Za-z][\w:.-]*)((?:"[^"]*"|'[^']*'|[^>"'])*?)(\/?)>/g)) {
    const name = tag[2].toLowerCase().replace(/^svg:/, "");
    if (tag[1] === "/") {
      // Close the nearest open element of that name (files are well formed, but be kind).
      for (let i = stack.length - 1; i >= 0; i--) {
        if (stack[i].name === name) {
          stack.length = i;
          break;
        }
      }
      continue;
    }
    const a = attrsOf(tag[3]);
    const parent = stack[stack.length - 1];
    let matrix = multiply(parent?.matrix ?? IDENTITY, parseTransform(a.transform));
    const shown = (parent?.shown ?? true) && !HIDDEN.has(name) && !invisible(a);

    if (name === "svg" && !seenRoot) {
      seenRoot = true;
      const box = (a.viewbox ?? "").split(/[\s,]+/).filter(Boolean).map(Number);
      const width = lengthMm(a.width);
      if (box.length === 4 && box[2] > 0 && box[3] > 0) {
        // The picture's own units: the viewBox spread over the stated width.
        unitMm = width !== null ? width / box[2] : PX_MM;
        matrix = multiply(matrix, [1, 0, 0, 1, -box[0], -box[1]]);
      }
    } else if (shown) {
      if (COUNTED.has(name)) skipped[name] = (skipped[name] ?? 0) + 1;
      for (const path of shape(name, a)) paths.push(transformPath(path, matrix));
    }
    if (tag[4] !== "/") stack.push({ name, matrix, shown });
  }
  if (!seenRoot) throw new Error("This is not an SVG file.");
  return { paths, unitMm, yDown: true, skipped };
}
