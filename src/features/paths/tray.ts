// A tray (pallet): three taught corners, rows and columns give every place as a list of
// points a program walks with FOR EACH. Pure. OWNER: ui-paths.
import { own, robotPrefix } from "../../api/gscriptText";
import type { Point3, VarEntry, VarValue, Workspace } from "../../api/types";
import { inside } from "../../api/geometry";

/** `rows`: every row from its first place. `snake`: every other row backwards (shorter moves). */
export type TrayOrder = "rows" | "snake";

export interface TraySpec {
  /** The first place: row 1, column 1. */
  first: Point3;
  /** The last place of the first row. */
  rowEnd: Point3;
  /** The first place of the last row. */
  lastRow: Point3;
  rows: number;
  columns: number;
  order: TrayOrder;
}

export const MAX_SIDE = 200;
export const MAX_PLACES = 2000;

export type TrayProblem = "rows" | "columns" | "tooMany" | "sameRow" | "sameColumn" | "line";

/** A whole number of rows or columns from a text field; null when it is not one. */
export function parseCount(text: string): number | null {
  const clean = text.trim();
  if (!/^\d+$/.test(clean)) return null;
  const n = Number(clean);
  return n >= 1 && n <= MAX_SIDE ? n : null;
}

const sub = (a: Point3, b: Point3): [number, number, number] => [a.x - b.x, a.y - b.y, a.z - b.z];
const norm = (v: [number, number, number]) => Math.hypot(v[0], v[1], v[2]);

/** Why these corners and counts do not make a tray; null when they do. */
export function trayProblem(spec: TraySpec): TrayProblem | null {
  if (!Number.isInteger(spec.rows) || spec.rows < 1 || spec.rows > MAX_SIDE) return "rows";
  if (!Number.isInteger(spec.columns) || spec.columns < 1 || spec.columns > MAX_SIDE) return "columns";
  if (spec.rows * spec.columns > MAX_PLACES) return "tooMany";
  const along = sub(spec.rowEnd, spec.first);
  const across = sub(spec.lastRow, spec.first);
  if (spec.columns > 1 && norm(along) < 0.01) return "sameRow";
  if (spec.rows > 1 && norm(across) < 0.01) return "sameColumn";
  if (spec.rows > 1 && spec.columns > 1) {
    const cross: [number, number, number] = [
      along[1] * across[2] - along[2] * across[1],
      along[2] * across[0] - along[0] * across[2],
      along[0] * across[1] - along[1] * across[0],
    ];
    // Rows and columns within about a degree of each other: the corners are on one line.
    if (norm(cross) < 0.02 * norm(along) * norm(across)) return "line";
  }
  return null;
}

/** 0.001 mm, like taught points. */
function round(value: number): number {
  const rounded = Math.round(value * 1000) / 1000;
  return Object.is(rounded, -0) ? 0 : rounded;
}

/**
 * Every place of the tray, in the order a program visits them. The places of a row are
 * spread evenly from the first corner to the end of the row, the rows evenly from the first
 * row to the last; a tray that is not level keeps its slope.
 */
export function trayPoints(spec: TraySpec): Point3[] {
  if (trayProblem(spec) !== null) return [];
  const { first, rowEnd, lastRow, rows, columns } = spec;
  const out: Point3[] = [];
  for (let row = 0; row < rows; row++) {
    const v = rows > 1 ? row / (rows - 1) : 0;
    for (let step = 0; step < columns; step++) {
      const column = spec.order === "snake" && row % 2 === 1 ? columns - 1 - step : step;
      const u = columns > 1 ? column / (columns - 1) : 0;
      out.push({
        x: round(first.x + u * (rowEnd.x - first.x) + v * (lastRow.x - first.x)),
        y: round(first.y + u * (rowEnd.y - first.y) + v * (lastRow.y - first.y)),
        z: round(first.z + u * (rowEnd.z - first.z) + v * (lastRow.z - first.z)),
      });
    }
  }
  return out;
}

/** The places as the value of a list variable. */
export function trayValue(points: readonly Point3[]): VarValue {
  return { type: "list", value: points.map((value) => ({ type: "point3", value })) };
}

/** The points of a list variable that holds points; null when it is another kind of value. */
export function listPoints(value: VarValue): Point3[] | null {
  if (value.type !== "list" || value.value.length === 0) return null;
  const out: Point3[] = [];
  for (const item of value.value) {
    if (item.type === "point3") out.push(item.value);
    else if (item.type === "point2") out.push({ x: item.value.x, y: item.value.y, z: Number.NaN });
    else return null;
  }
  return out;
}

/** How many places the robot cannot reach, `lift` mm above them included. */
export function outOfReach(points: readonly Point3[], workspace: Workspace | null, lift = 0): number {
  if (!workspace) return 0;
  return points.filter((p) => !inside(workspace, p.x, p.y, p.z) || !inside(workspace, p.x, p.y, p.z + lift)).length;
}

/** Distance between neighbouring places along a row and between rows, in mm. */
export function pitch(spec: TraySpec): { column: number | null; row: number | null } {
  return {
    column: spec.columns > 1 ? norm(sub(spec.rowEnd, spec.first)) / (spec.columns - 1) : null,
    row: spec.rows > 1 ? norm(sub(spec.lastRow, spec.first)) / (spec.rows - 1) : null,
  };
}

/** Points this close are the same place: a list keeps 0.001 mm. */
const SAME = 0.01;

/** The rows, columns and order a list of places was made with; null when it is no tray. */
export function trayGrid(points: readonly Point3[]): Pick<TraySpec, "rows" | "columns" | "order"> | null {
  const n = points.length;
  if (n === 0 || n > MAX_PLACES) return null;
  for (let columns = Math.min(n, MAX_SIDE); columns >= 1; columns--) {
    if (n % columns !== 0 || n / columns > MAX_SIDE) continue;
    const rows = n / columns;
    for (const order of ["rows", "snake"] as const) {
      // Back and forth, an even number of rows ends at the first column.
      const lastRow = order === "snake" && rows % 2 === 0 ? points[n - 1] : points[(rows - 1) * columns];
      const made = trayPoints({ first: points[0], rowEnd: points[columns - 1], lastRow, rows, columns, order });
      if (made.length === n && made.every((p, i) => norm(sub(p, points[i])) < SAME)) return { rows, columns, order };
    }
  }
  return null;
}

export interface TrayStart extends Pick<TraySpec, "rows" | "columns" | "order"> {
  /** The list the corners belong to, without `#`. */
  list: string;
  /** Names of the three taught corners. */
  first: string;
  rowEnd: string;
  lastRow: string;
}

/** The taught points a tray's corners are saved under, next to its list. */
export const trayCorners = (list: string) => ({ first: `${list}First`, rowEnd: `${list}RowEnd`, lastRow: `${list}LastRow` });

/**
 * The tray this project already has (the one of `wanted`, else the first): three taught points named after its list, the way the
 * templates name them (`BoxFirst`, `BoxRowEnd`, `BoxLastRow` for `Box`), and the grid of the
 * list as it is now. Null when there is none.
 */
export function trayStart(vars: Record<string, VarEntry>, wanted?: string): TrayStart | null {
  const corner = (name: string) => {
    const value = Object.prototype.hasOwnProperty.call(vars, name) ? vars[name].value : null;
    return value?.type === "point3" ? value.value : null;
  };
  for (const name of Object.keys(vars).sort()) {
    const list = /^(.+)First$/.exec(name)?.[1];
    if (!list || (wanted !== undefined && list !== wanted) || !Object.prototype.hasOwnProperty.call(vars, list)) continue;
    const names = trayCorners(list);
    const [first, rowEnd, lastRow] = [corner(names.first), corner(names.rowEnd), corner(names.lastRow)];
    const points = listPoints(vars[list].value);
    const grid = points && trayGrid(points);
    if (!first || !rowEnd || !lastRow || !grid) continue;
    // Places on one line are a row or a column: the corners tell which was meant.
    const column = grid.rows === 1 && norm(sub(rowEnd, first)) < norm(sub(lastRow, first));
    return { list, ...names, ...grid, ...(column ? { rows: grid.columns, columns: 1 } : {}) };
  }
  return null;
}

type Translate = (key: string, vars?: Record<string, string | number>) => string;

export interface TrayText {
  /** Name of the list variable, without `#`. */
  list: string;
  rows: number;
  columns: number;
  /** How far above a place the robot travels, in mm. */
  lift: number;
}

function line(code: string, comment?: string): string {
  return comment ? `${code.padEnd(20)} ; ${comment}` : code;
}

/** The loop that visits every place: lines to put into a program. */
export function trayLoop(t: Translate, text: TrayText): string {
  return own("Tray", loopLines(t, text));
}

function loopLines(t: Translate, text: TrayText, feed = ""): string {
  const { list } = text;
  return [
    `; ${t("paths.tray.code.title", { list, rows: text.rows, columns: text.columns, n: text.rows * text.columns })}`,
    line(`#Lift = ${text.lift}`, t("paths.tray.code.lift")),
    `FOR EACH #Place IN #${list}`,
    `    G01 X[#Place_current_X] Y[#Place_current_Y] Z[#Place_current_Z + #Lift]${feed}`,
    "    G01 Z[#Place_current_Z]",
    `    ; ${t("paths.tray.code.here")}`,
    "    G01 Z[#Place_current_Z + #Lift]",
    "ENDFOR",
  ].join("\n");
}

/**
 * A whole program around the loop. Like every example that moves a robot it stops at its
 * first lines until the user has checked the places and ticked **Checked** next to Run.
 */
export function trayProgram(t: Translate, text: TrayText, robot?: string): string {
  return own(robotPrefix("Tray", robot), [
    `; ${t("paths.tray.code.c1", { list: text.list })}`,
    `; ${t("paths.tray.code.c2")}`,
    "",
    line("#Speed = 100", t("program.example.pick.speed")),
    "",
    `assert(#Checked == 1, "${t("program.example.pick.assert")}")`,
    "",
    line("G28", t("program.example.pick.home")),
    "",
    loopLines(t, text, " F[#Speed]"),
    "",
    `logMessage("${t("paths.tray.code.done")}")`,
    "",
  ].join("\n"));
}
