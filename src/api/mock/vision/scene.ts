// The practice camera of the mock backend: the same table as the core's practice scene
// (crates/deltax-vision/src/scene.rs) — same parts, same robot positions, same camera — so
// the panel, the examples and the guide show one picture. Here the parts are not searched
// for in the pixels: the mock knows where it drew them. OWNER: ui-vision.

export type SceneShape = { kind: "disc"; diameter: number } | { kind: "bar"; length: number; width: number };

export interface SceneItem {
  name: string;
  shape: SceneShape;
  /** Centre in robot coordinates, mm. */
  x: number;
  y: number;
  /** Direction of the long side, degrees from robot +X towards +Y. */
  angle: number;
  color: [number, number, number];
  /** Touches a neighbour: together they are one unclear blob. */
  touching: boolean;
  /** A dark scratch across its top: a check comparing it with a good sample fails. */
  scratched?: boolean;
}

export const SCENE = {
  width: 800,
  height: 600,
  mmPerPx: 0.25,
  /** How far the camera is turned, degrees. */
  turn: 2,
  /** Robot position under the middle of the picture, mm. */
  centre: [6, -4] as [number, number],
  table: [58, 60, 64] as [number, number, number],
  tool: [250, 204, 21] as [number, number, number],
};

const RED: [number, number, number] = [208, 52, 44];
const BLUE: [number, number, number] = [44, 96, 206];
const GREEN: [number, number, number] = [52, 168, 84];
const WHITE: [number, number, number] = [232, 232, 226];

const disc = (name: string, d: number, x: number, y: number, color: [number, number, number], touching = false): SceneItem => ({
  name,
  shape: { kind: "disc", diameter: d },
  x,
  y,
  angle: 0,
  color,
  touching,
});
const bar = (name: string, l: number, w: number, x: number, y: number, angle: number, color: [number, number, number]): SceneItem => ({
  name,
  shape: { kind: "bar", length: l, width: w },
  x,
  y,
  angle,
  color,
  touching: false,
});

export const SCENE_ITEMS: SceneItem[] = [
  disc("Red disc", 20, -65, 40, RED),
  disc("Red disc", 20, -30, 48, RED),
  disc("Red disc", 20, 10, 42, RED),
  disc("Red disc", 20, 50, 45, RED),
  bar("Blue bar", 32, 12, -20, 12, 25, BLUE),
  bar("Blue bar", 32, 12, 22, 8, -40, BLUE),
  { ...bar("Blue bar", 32, 12, 62, 12, 80, BLUE), scratched: true },
  disc("Green disc", 14, -60, -35, GREEN),
  disc("Green disc", 14, -28, -30, GREEN),
  bar("White block", 18, 18, 10, -38, 15, WHITE),
  bar("White block", 18, 18, 45, -32, 0, WHITE),
  disc("Red disc", 20, -75, 8, RED, true),
  disc("Red disc", 20, -56.5, 8, RED, true),
];

// ── the practice belt (crates/deltax-vision/src/belt.rs) ──

/** Belt velocity in robot coordinates, mm/s. */
export const BELT_VELOCITY: [number, number] = [30, 0];
/** A new part comes every this many seconds. */
export const BELT_SPACING_S = 2.5;
const BELT_START_X = -125;
const BELT_END_X = 140;
const BELT_SEQUENCE: SceneItem[] = [
  disc("Red disc", 20, 0, -30, RED),
  bar("Blue bar", 32, 12, 0, 25, 30, BLUE),
  disc("Green disc", 14, 0, -5, GREEN),
  bar("White block", 18, 18, 0, 40, 15, WHITE),
  disc("Red disc", 20, 0, 10, RED),
  bar("Blue bar", 32, 12, 0, -40, -50, BLUE),
  disc("Green disc", 14, 0, 35, GREEN),
  bar("White block", 18, 18, 0, -20, 0, WHITE),
];
const BELT_EDGES: SceneItem[] = [-62, 62].map((y) => bar("edge", 260, 3, SCENE.centre[0], y, 0, [40, 42, 46]));

/** The parts on the practice belt `t` seconds after it started, first come first. */
export function beltItems(t: number): SceneItem[] {
  if (!(t >= 0)) return [];
  const travel = (BELT_END_X - BELT_START_X) / BELT_VELOCITY[0];
  const last = Math.floor(t / BELT_SPACING_S);
  const first = Math.max(0, Math.ceil((t - travel) / BELT_SPACING_S));
  const items: SceneItem[] = [];
  for (let k = first; k <= last; k++) {
    const age = t - k * BELT_SPACING_S;
    const kind = BELT_SEQUENCE[k % BELT_SEQUENCE.length];
    items.push({ ...kind, x: BELT_START_X + BELT_VELOCITY[0] * age, y: kind.y + BELT_VELOCITY[1] * age });
  }
  return items;
}

/** What the belt camera draws: its edges and the parts. */
export const beltPicture = (t: number): SceneItem[] => [...BELT_EDGES, ...beltItems(t)];

const rad = (degrees: number) => (degrees * Math.PI) / 180;

/** Pixel of a robot position. */
export function toPixel(x: number, y: number): [number, number] {
  const [dx, dy] = [x - SCENE.centre[0], y - SCENE.centre[1]];
  const [c, s] = [Math.cos(rad(SCENE.turn)), Math.sin(rad(SCENE.turn))];
  const [a, b] = [dx * c + dy * s, -dx * s + dy * c];
  return [a / SCENE.mmPerPx + SCENE.width / 2, -b / SCENE.mmPerPx + SCENE.height / 2];
}

/** Robot position (mm) of a pixel. */
export function toRobot(u: number, v: number): [number, number] {
  const a = (u - SCENE.width / 2) * SCENE.mmPerPx;
  const b = -(v - SCENE.height / 2) * SCENE.mmPerPx;
  const [c, s] = [Math.cos(rad(SCENE.turn)), Math.sin(rad(SCENE.turn))];
  return [a * c - b * s + SCENE.centre[0], a * s + b * c + SCENE.centre[1]];
}

/** Long and short side of an item, pixels. */
export function sizePx(item: SceneItem): { length: number; width: number } {
  const mm = item.shape.kind === "disc" ? { length: item.shape.diameter, width: item.shape.diameter } : item.shape;
  return { length: mm.length / SCENE.mmPerPx, width: mm.width / SCENE.mmPerPx };
}

/** Direction on screen (degrees counter-clockwise) of a robot direction. */
export const angleOnScreen = (robotDegrees: number) => robotDegrees - SCENE.turn;

const css = (c: [number, number, number]) => `rgb(${c[0]}, ${c[1]}, ${c[2]})`;

let base: HTMLCanvasElement | null = null;

function drawBase(): HTMLCanvasElement | null {
  return drawTable(SCENE_ITEMS);
}

/** The table with `items` on it, without the tool. */
function drawTable(items: readonly SceneItem[]): HTMLCanvasElement | null {
  if (typeof document === "undefined") return null;
  const canvas = document.createElement("canvas");
  canvas.width = SCENE.width;
  canvas.height = SCENE.height;
  const g = canvas.getContext("2d");
  if (!g) return null;
  g.fillStyle = css(SCENE.table);
  g.fillRect(0, 0, SCENE.width, SCENE.height);
  for (const item of items) {
    const [u, v] = toPixel(item.x, item.y);
    const size = sizePx(item);
    g.save();
    g.translate(u, v);
    g.rotate(-rad(angleOnScreen(item.angle)));
    g.fillStyle = css(item.color);
    if (item.shape.kind === "disc") {
      g.beginPath();
      g.arc(0, 0, size.length / 2, 0, Math.PI * 2);
      g.fill();
    } else {
      g.fillRect(-size.length / 2, -size.width / 2, size.length, size.width);
    }
    if (item.scratched) {
      g.strokeStyle = "rgba(10, 16, 40, 0.75)";
      g.lineWidth = 0.6 / SCENE.mmPerPx;
      g.beginPath();
      g.moveTo(-SCRATCH.half, -size.width / 2 + 3 / SCENE.mmPerPx);
      g.lineTo(SCRATCH.half, size.width / 2 - 3 / SCENE.mmPerPx);
      g.stroke();
    }
    g.restore();
  }
  // Darker towards the corners, like a real lens.
  const shade = g.createRadialGradient(400, 300, 150, 400, 300, 520);
  shade.addColorStop(0, "rgba(0, 0, 0, 0)");
  shade.addColorStop(1, "rgba(0, 0, 0, 0.14)");
  g.fillStyle = shade;
  g.fillRect(0, 0, SCENE.width, SCENE.height);
  return canvas;
}

/** The scratch of a scratched bar: half its length along the bar, frame pixels. */
export const SCRATCH = { half: 2 / SCENE.mmPerPx };

/**
 * The practice table inside `box` (frame pixels) as a grey PNG, base64: the good sample of a
 * part taught by its shape, as the core keeps it. Empty where there is no canvas.
 */
export function sampleOf(box: { x: number; y: number; width: number; height: number }): string {
  base ??= drawBase();
  if (!base) return "";
  const [w, h] = [Math.max(1, Math.round(box.width)), Math.max(1, Math.round(box.height))];
  const canvas = document.createElement("canvas");
  canvas.width = w;
  canvas.height = h;
  const g = canvas.getContext("2d");
  if (!g) return "";
  g.drawImage(base, Math.round(box.x), Math.round(box.y), w, h, 0, 0, w, h);
  const pixels = g.getImageData(0, 0, w, h);
  const d = pixels.data;
  for (let i = 0; i < d.length; i += 4) {
    const y = Math.round(0.299 * d[i] + 0.587 * d[i + 1] + 0.114 * d[i + 2]);
    d[i] = d[i + 1] = d[i + 2] = y;
  }
  g.putImageData(pixels, 0, 0);
  return canvas.toDataURL("image/png").replace(/^data:image\/png;base64,/, "");
}

/** The printed chessboard of the practice cameras: inner corners and square size, as in the core. */
export const PRACTICE_BOARD = { cols: 9, rows: 6, squareMm: 15, turn: 4 };

/** Robot position of a point given in board mm (corner 0 at 0, 0). */
export function boardToRobot(bx: number, by: number): [number, number] {
  const { cols, rows, squareMm, turn } = PRACTICE_BOARD;
  const [dx, dy] = [bx - ((cols - 1) * squareMm) / 2, by - ((rows - 1) * squareMm) / 2];
  const [c, s] = [Math.cos(rad(turn)), Math.sin(rad(turn))];
  return [SCENE.centre[0] + dx * c - dy * s, SCENE.centre[1] + dx * s + dy * c];
}

/** Pixels of the board's inner corners, row by row. */
export function boardCorners(): [number, number][] {
  const { cols, rows, squareMm } = PRACTICE_BOARD;
  const out: [number, number][] = [];
  for (let r = 0; r < rows; r++) for (let c = 0; c < cols; c++) out.push(toPixel(...boardToRobot(c * squareMm, r * squareMm)));
  return out;
}

let board: HTMLCanvasElement | null = null;

/** The practice table with the chessboard lying on it, as base64 JPEG. */
export function renderBoard(tool: [number, number] | null, maxWidth?: number | null): string {
  board ??= drawBoard();
  return board ? finish(board, tool, maxWidth) : "";
}

function drawBoard(): HTMLCanvasElement | null {
  const canvas = drawTable([]);
  const g = canvas?.getContext("2d");
  if (!canvas || !g) return null;
  const { cols, rows, squareMm: sq } = PRACTICE_BOARD;
  const quad = (x0: number, y0: number, x1: number, y1: number, color: string) => {
    g.fillStyle = color;
    g.beginPath();
    for (const [x, y] of [
      [x0, y0],
      [x1, y0],
      [x1, y1],
      [x0, y1],
    ])
      g.lineTo(...toPixel(...boardToRobot(x, y)));
    g.closePath();
    g.fill();
  };
  // White paper with a margin, then the dark squares.
  quad(-2 * sq, -2 * sq, (cols + 1) * sq, (rows + 1) * sq, "rgb(236, 236, 230)");
  for (let i = 0; i <= cols; i++)
    for (let j = 0; j <= rows; j++)
      if ((i + j) % 2 === 0) quad((i - 1) * sq, (j - 1) * sq, i * sq, j * sq, "rgb(24, 24, 26)");
  return canvas;
}

/**
 * The picture as base64 JPEG, at most `maxWidth` wide, with the robot's tool at `tool`
 * (robot X, Y). Empty where there is no canvas (unit tests).
 */
export function renderScene(tool: [number, number] | null, maxWidth?: number | null): string {
  base ??= drawBase();
  return base ? finish(base, tool, maxWidth) : "";
}

/** The same camera over other parts (the practice belt), as base64 JPEG. */
export function renderItems(items: readonly SceneItem[], tool: [number, number] | null, maxWidth?: number | null): string {
  const table = drawTable(items);
  return table ? finish(table, tool, maxWidth) : "";
}

function finish(base: HTMLCanvasElement, tool: [number, number] | null, maxWidth?: number | null): string {
  const scale = maxWidth && maxWidth > 0 && maxWidth < SCENE.width ? maxWidth / SCENE.width : 1;
  const canvas = document.createElement("canvas");
  canvas.width = Math.round(SCENE.width * scale);
  canvas.height = Math.round(SCENE.height * scale);
  const g = canvas.getContext("2d");
  if (!g) return "";
  g.scale(scale, scale);
  g.drawImage(base, 0, 0);
  if (tool) {
    const [u, v] = toPixel(tool[0], tool[1]);
    const ring = 5 / SCENE.mmPerPx;
    g.strokeStyle = css(SCENE.tool);
    g.fillStyle = css(SCENE.tool);
    g.lineWidth = 0.9 / SCENE.mmPerPx;
    g.beginPath();
    g.arc(u, v, ring - g.lineWidth / 2, 0, Math.PI * 2);
    g.stroke();
    g.beginPath();
    g.arc(u, v, 1 / SCENE.mmPerPx, 0, Math.PI * 2);
    g.fill();
  }
  return canvas.toDataURL("image/jpeg", 0.85).replace(/^data:image\/jpeg;base64,/, "");
}
