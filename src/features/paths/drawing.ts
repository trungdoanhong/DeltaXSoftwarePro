// From a drawing file to a program: read the file, check the strokes against the robot's
// reach, and write the GScript that draws them (pen, glue, laser), on a table or on a
// moving belt. Pure. OWNER: ui-paths.
import type { Workspace } from "../../api/types";
import { parseDxf } from "./dxf";
import { strokeLength, type Drawing, type Pt } from "./geometry";
import { parseSvg } from "./svg";

/** More lines than this make a program slow to open and to check. */
export const MAX_POINTS = 6000;

export type DrawingKind = "svg" | "dxf";

/** Which reader a file needs, by its name and, failing that, by how it starts. */
export function drawingKind(fileName: string, text: string): DrawingKind | null {
  const lower = fileName.toLowerCase();
  if (lower.endsWith(".svg")) return "svg";
  if (lower.endsWith(".dxf")) return "dxf";
  if (/<svg[\s>]/i.test(text.slice(0, 4000))) return "svg";
  if (/^\s*0\s*\r?\n\s*SECTION/i.test(text)) return "dxf";
  return null;
}

export function parseDrawing(kind: DrawingKind, text: string): Drawing {
  return kind === "svg" ? parseSvg(text) : parseDxf(text);
}

export interface DrawingStats {
  strokes: number;
  points: number;
  /** Length drawn with the tool down, in mm. */
  drawn: number;
  /** Length moved between strokes with the tool up, in mm. */
  travel: number;
}

export function drawingStats(strokes: readonly Pt[][]): DrawingStats {
  let drawn = 0;
  let travel = 0;
  let points = 0;
  for (let i = 0; i < strokes.length; i++) {
    drawn += strokeLength(strokes[i]);
    points += strokes[i].length;
    if (i > 0) {
      const from = strokes[i - 1][strokes[i - 1].length - 1];
      const to = strokes[i][0];
      travel += Math.hypot(to[0] - from[0], to[1] - from[1]);
    }
  }
  return { strokes: strokes.length, points, drawn, travel };
}

/** Seconds the drawing takes at these speeds (mm/s), without the time to speed up and slow down. */
export function drawingSeconds(stats: DrawingStats, drawSpeed: number, travelSpeed: number, lift: number): number {
  if (!(drawSpeed > 0) || !(travelSpeed > 0)) return 0;
  return stats.drawn / drawSpeed + (stats.travel + 2 * Math.abs(lift) * stats.strokes) / travelSpeed;
}

export interface Reach {
  /** Points of the drawing outside the robot's radius. */
  outside: number;
  /** The drawing or the travel height is above or below what the robot reaches. */
  height: boolean;
}

export function drawingReach(strokes: readonly Pt[][], workspace: Workspace | null, drawZ: number, travelZ: number): Reach {
  if (!workspace) return { outside: 0, height: false };
  const eps = 0.01;
  let outside = 0;
  for (const stroke of strokes) for (const [x, y] of stroke) if (Math.hypot(x, y) > workspace.radius + eps) outside++;
  const ok = (z: number) => z >= workspace.zMin - eps && z <= workspace.zMax + eps;
  return { outside, height: !ok(drawZ) || !ok(travelZ) };
}

export interface DrawOptions {
  /** Name of the file, for the first comment. */
  source: string;
  /** Height of the tool tip while it draws, and between strokes. */
  drawZ: number;
  travelZ: number;
  /** mm/s. */
  drawSpeed: number;
  travelSpeed: number;
  /** Lines that switch the tool on at the start of a stroke and off at its end; null for a pen. */
  tool: { on: string; off: string } | null;
  /** How fast the belt carries the part (mm/s along X and Y); null on a table. */
  belt: { x: number; y: number } | null;
}

type Translate = (key: string, vars?: Record<string, string | number>) => string;

function line(code: string, comment?: string): string {
  return comment ? `${code.padEnd(20)} ; ${comment}` : code;
}

/** A coordinate as short as it can be written: `12`, `12.5`, `-0.25`. */
export function coord(value: number): string {
  const rounded = Math.round(value * 100) / 100;
  return String(Object.is(rounded, -0) ? 0 : rounded);
}

/**
 * The program that draws `strokes`. Heights and speeds are variables at the top, so they
 * are changed in one place; like every example that moves a robot it stops at its first
 * lines until the user has checked them and set `#Checked = 1`.
 */
export function drawingProgram(t: Translate, strokes: readonly Pt[][], options: DrawOptions): string {
  const stats = drawingStats(strokes);
  const out: string[] = [
    `; ${t("paths.draw.code.title", { source: options.source, strokes: stats.strokes, mm: Math.round(stats.drawn) })}`,
    `; ${t("paths.draw.code.c1")}`,
    `; ${t("paths.draw.code.c2")}`,
    "#Checked = 0",
    "",
    line(`#DrawZ = ${coord(options.drawZ)}`, t("paths.draw.code.drawZ")),
    line(`#TravelZ = ${coord(options.travelZ)}`, t("paths.draw.code.travelZ")),
    line(`#DrawF = ${coord(options.drawSpeed)}`, t("paths.draw.code.drawF")),
    line(`#TravelF = ${coord(options.travelSpeed)}`, t("paths.draw.code.travelF")),
    line(`#JoinF = ${coord(Math.min(options.drawSpeed, 20))}`, t("paths.draw.code.joinF")),
  ];
  if (options.belt) {
    out.push(line(`#Belt.X = ${coord(options.belt.x)}`, t("paths.draw.code.beltX")));
    out.push(line(`#Belt.Y = ${coord(options.belt.y)}`, t("paths.draw.code.beltY")));
  }
  out.push("", `assert(#Checked == 1, "${t("program.example.pick.assert")}")`, "");
  out.push(line("G28", t("program.example.pick.home")));
  out.push(line("M205 S[#JoinF]", t("paths.draw.code.join")));
  if (strokes.length > 0) {
    const [x, y] = strokes[0][0];
    out.push(`G01 X${coord(x)} Y${coord(y)} Z[#TravelZ] F[#TravelF]`);
  }
  if (options.belt) {
    out.push(`; ${t("paths.draw.code.wait")}`, "", `; ${t("paths.draw.code.follow")}`, "SYNC (#Belt.X, #Belt.Y, 0)");
  }
  strokes.forEach((stroke, index) => {
    out.push("", `; ${t("paths.draw.code.stroke", { n: index + 1, of: strokes.length })}`);
    const [x, y] = stroke[0];
    if (index > 0) out.push(`G01 X${coord(x)} Y${coord(y)} F[#TravelF]`);
    out.push("G01 Z[#DrawZ] F[#DrawF]");
    if (options.tool) out.push(options.tool.on);
    for (const [px, py] of stroke.slice(1)) out.push(`G01 X${coord(px)} Y${coord(py)}`);
    if (options.tool) out.push(options.tool.off);
    out.push("G01 Z[#TravelZ] F[#TravelF]");
  });
  out.push("");
  if (options.belt) {
    out.push(line("SYNC OFF", t("program.example.glue.release")));
    // SYNC OFF does not wait for the last lift: this move ends it at the travel height.
    out.push(line("G01 Z[#TravelZ]", t("paths.draw.code.up")));
  }
  out.push(line("M205 S20", t("paths.draw.code.joinBack")));
  out.push(`logMessage("${t("paths.draw.code.done")}")`, "");
  return out.join("\n");
}
