// The path a program's straight moves take, read from its text for the workspace view:
// `G00`/`G01` lines whose coordinates are numbers, variables set earlier in the program or
// in the project, and simple sums of them. FOR loops with known ends and FOR EACH over a
// list of points are walked. What cannot be read (arcs, values a device gives) breaks the
// line and is counted. This only draws; it never decides what the robot does.
// Pure. OWNER: ui-paths.
import type { VarEntry, VarValue } from "../../api/types";

export interface Xyz {
  x: number;
  y: number;
  z: number;
}

export interface Move {
  /** Null when where the robot was is not known (the first move, after homing). */
  from: Xyz | null;
  to: Xyz;
}

export interface ProgramPath {
  moves: Move[];
  /** Move lines that could not be read. */
  unknown: number;
  /** The walk stopped at the limit: the path is longer than what is drawn. */
  cut: boolean;
}

export const MAX_MOVES = 20000;

type Env = Map<string, number>;

const FUNCTIONS: Record<string, (...args: number[]) => number> = {
  sin: (deg) => Math.sin((deg * Math.PI) / 180),
  cos: (deg) => Math.cos((deg * Math.PI) / 180),
  tan: (deg) => Math.tan((deg * Math.PI) / 180),
  sqrt: Math.sqrt,
  abs: Math.abs,
  round: Math.round,
  floor: Math.floor,
  ceil: Math.ceil,
  min: Math.min,
  max: Math.max,
};

/** The number an expression gives, or null when it needs something this reader does not know. */
export function evaluate(text: string, env: Env): number | null {
  let pos = 0;
  const skip = () => {
    while (pos < text.length && text[pos] === " ") pos++;
  };
  const sum = (): number | null => {
    let left = product();
    for (;;) {
      skip();
      const op = text[pos];
      if (op !== "+" && op !== "-") return left;
      pos++;
      const right = product();
      if (left === null || right === null) return null;
      left = op === "+" ? left + right : left - right;
    }
  };
  const product = (): number | null => {
    let left = unary();
    for (;;) {
      skip();
      const op = text[pos];
      if (op !== "*" && op !== "/") return left;
      pos++;
      const right = unary();
      if (left === null || right === null) return null;
      left = op === "*" ? left * right : left / right;
    }
  };
  const unary = (): number | null => {
    skip();
    if (text[pos] === "-") {
      pos++;
      const value = unary();
      return value === null ? null : -value;
    }
    if (text[pos] === "+") {
      pos++;
      return unary();
    }
    return atom();
  };
  const atom = (): number | null => {
    skip();
    if (text[pos] === "(") {
      pos++;
      const value = sum();
      skip();
      if (text[pos] !== ")") return null;
      pos++;
      return value;
    }
    const number = /^(?:\d+\.?\d*|\.\d+)(?:[eE][-+]?\d+)?/.exec(text.slice(pos));
    if (number) {
      pos += number[0].length;
      return Number(number[0]);
    }
    const name = /^#?([A-Za-z_][A-Za-z0-9_.]*)/.exec(text.slice(pos));
    if (!name) return null;
    pos += name[0].length;
    skip();
    if (text[pos] === "(") {
      pos++;
      const args: number[] = [];
      for (;;) {
        const value = sum();
        if (value === null) return null;
        args.push(value);
        skip();
        if (text[pos] === ",") {
          pos++;
          continue;
        }
        if (text[pos] !== ")") return null;
        pos++;
        break;
      }
      const fn = FUNCTIONS[name[1].toLowerCase()];
      return fn ? fn(...args) : null;
    }
    return env.get(name[1]) ?? null;
  };
  const value = sum();
  skip();
  return value !== null && pos === text.length && Number.isFinite(value) ? value : null;
}

/**
 * The numbers a program can read from the project: plain numbers and the X, Y, Z of points.
 * Names are matched as written, like the app does; a point's `.x` may be in either case.
 */
export function projectNumbers(vars: Record<string, VarEntry>): Env {
  const env: Env = new Map();
  for (const entry of Object.values(vars)) {
    const value = entry.value;
    if (value.type === "number") env.set(entry.name, value.value);
    else if (value.type === "point3" || value.type === "point2") {
      const z = value.type === "point3" ? value.value.z : 0;
      for (const [axis, number] of [["X", value.value.x], ["Y", value.value.y], ["Z", z]] as const) {
        env.set(`${entry.name}.${axis}`, number);
        env.set(`${entry.name}.${axis.toLowerCase()}`, number);
      }
    }
  }
  return env;
}

/** The lists of points a FOR EACH can walk, by name. */
export function projectLists(vars: Record<string, VarEntry>): Map<string, Xyz[]> {
  const lists = new Map<string, Xyz[]>();
  for (const entry of Object.values(vars)) {
    const points = pointsOf(entry.value);
    if (points) lists.set(entry.name, points);
  }
  return lists;
}

function pointsOf(value: VarValue): Xyz[] | null {
  if (value.type !== "list" || value.value.length === 0) return null;
  const out: Xyz[] = [];
  for (const item of value.value) {
    if (item.type === "point3") out.push(item.value);
    else if (item.type === "point2") out.push({ x: item.value.x, y: item.value.y, z: 0 });
    else return null;
  }
  return out;
}

/** A line without its comment, spaces trimmed. */
function code(line: string): string {
  const cut = line.indexOf(";");
  return (cut < 0 ? line : line.slice(0, cut)).trim();
}

/** The value after an axis letter: a number, or a bracket with an expression. */
function axisValue(text: string, axis: string, env: Env): number | null | undefined {
  const found = new RegExp(`(?:^|\\s)${axis}\\s*(\\[[^\\]]*\\]|[-+]?(?:\\d+\\.?\\d*|\\.\\d+))`, "i").exec(text);
  if (!found) return undefined;
  const raw = found[1];
  return raw.startsWith("[") ? evaluate(raw.slice(1, -1), env) : Number(raw);
}

/**
 * Walk the program text and collect its straight moves. `numbers` and `lists` are what the
 * project already holds (see `projectNumbers`, `projectLists`).
 */
export function programPath(source: string, numbers: Env = new Map(), lists: Map<string, Xyz[]> = new Map()): ProgramPath {
  const lines = source.split(/\r\n|\r|\n/).map(code);
  const env: Env = new Map(numbers);
  const result: ProgramPath = { moves: [], unknown: 0, cut: false };
  const at: { x: number | null; y: number | null; z: number | null } = { x: null, y: null, z: null };
  let relative = false;
  /** Lines walked, so a loop that never ends in this reader cannot hang the app. */
  let budget = 200000;

  /** The line of the ENDFOR that closes the FOR at `open`. */
  const closing = (open: number, end: number): number => {
    let depth = 0;
    for (let i = open; i < end; i++) {
      if (/^FOR\b/i.test(lines[i])) depth++;
      else if (/^ENDFOR\b/i.test(lines[i]) && --depth === 0) return i;
    }
    return end;
  };

  const move = (text: string) => {
    const values = { x: axisValue(text, "X", env), y: axisValue(text, "Y", env), z: axisValue(text, "Z", env) };
    if (values.x === undefined && values.y === undefined && values.z === undefined) return;
    const from: Xyz | null = at.x !== null && at.y !== null && at.z !== null ? { x: at.x, y: at.y, z: at.z } : null;
    let readable = true;
    for (const axis of ["x", "y", "z"] as const) {
      const value = values[axis];
      if (value === undefined) continue;
      if (value === null || !Number.isFinite(value)) {
        at[axis] = null;
        readable = false;
      } else if (relative) {
        at[axis] = at[axis] === null ? null : (at[axis] as number) + value;
      } else {
        at[axis] = value;
      }
    }
    if (!readable) {
      result.unknown++;
      return;
    }
    if (at.x === null || at.y === null || at.z === null) return;
    if (result.moves.length >= MAX_MOVES) {
      result.cut = true;
      return;
    }
    result.moves.push({ from, to: { x: at.x, y: at.y, z: at.z } });
  };

  const walk = (first: number, end: number) => {
    for (let i = first; i < end && !result.cut; i++) {
      if (--budget < 0) {
        result.cut = true;
        return;
      }
      const text = lines[i];
      if (text === "") continue;
      const each = /^FOR\s+EACH\s+#?([A-Za-z_][\w.]*)\s+IN\s+#?([A-Za-z_][\w.]*)\s*$/i.exec(text);
      const counted = each ? null : /^FOR\s+#?([A-Za-z_][\w.]*)\s*=(.*?)\bTO\b(.*?)(?:\bSTEP\b(.*))?$/i.exec(text);
      if (each || counted) {
        const close = closing(i, end);
        if (each) {
          const item = each[1];
          const points = lists.get(each[2]);
          if (points) {
            points.forEach((p, index) => {
              env.set(item, index);
              env.set(`${item}_current_X`, p.x);
              env.set(`${item}_current_Y`, p.y);
              env.set(`${item}_current_Z`, p.z);
              walk(i + 1, close);
            });
          } else {
            // A list that is filled while the program runs: its places are not known here.
            for (const axis of ["X", "Y", "Z"]) env.delete(`${item}_current_${axis}`);
            walk(i + 1, close);
          }
        } else if (counted) {
          const name = counted[1];
          const start = evaluate(counted[2].trim(), env);
          const limit = evaluate(counted[3].trim(), env);
          const step = counted[4] === undefined ? 1 : evaluate(counted[4].trim(), env);
          if (start === null || limit === null || step === null || step === 0) {
            env.delete(name);
            walk(i + 1, close);
          } else {
            for (let k = start; step > 0 ? k <= limit : k >= limit; k += step) {
              env.set(name, k);
              walk(i + 1, close);
              if (result.cut) break;
            }
          }
        }
        i = close;
        continue;
      }
      const assign = /^#([A-Za-z_][\w.]*)\s*=(?!=)(.*)$/.exec(text);
      if (assign) {
        const value = evaluate(assign[2].trim(), env);
        if (value === null) env.delete(assign[1]);
        else env.set(assign[1], value);
        continue;
      }
      const word = /^([GM])0*(\d+)\b/i.exec(text);
      if (!word || word[1].toUpperCase() !== "G") continue;
      const g = Number(word[2]);
      if (g === 0 || g === 1) move(text.slice(word[0].length));
      else if (g === 90) relative = false;
      else if (g === 91) relative = true;
      else if (g === 28) {
        // Home: where that is depends on the robot.
        at.x = at.y = at.z = null;
      } else if (g === 2 || g === 3) {
        // An arc ends where it says, but its way there is not drawn.
        const before = result.moves.length;
        move(text.slice(word[0].length));
        if (result.moves.length > before) result.moves[result.moves.length - 1].from = null;
        result.unknown++;
      }
    }
  };
  walk(0, lines.length);
  return result;
}

/** The lowest height of a path: moves at it are the work, the rest is travel. */
export function workHeight(moves: readonly Move[]): number | null {
  let low: number | null = null;
  for (const m of moves) low = low === null ? m.to.z : Math.min(low, m.to.z);
  return low;
}
