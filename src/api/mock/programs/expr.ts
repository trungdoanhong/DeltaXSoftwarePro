// Expression parser and evaluator for the mock's toy GScript runner: numbers, text,
// `#variables`, `#functions(…)`, arithmetic, comparisons and word operators.
// Arithmetic faults are runtime errors (never a silent 0), as the language demands.
// OWNER: ui-program.
import type { VarValue } from "../../types";

/** A runtime value: simple values are plain JS, structured ones stay tagged `VarValue`s. */
export type Value = number | string | boolean | null | Extract<VarValue, { type: "point2" | "point3" | "matrix" | "list" | "map" }>;

export class ScriptError extends Error {
  constructor(
    public code: string,
    message: string,
  ) {
    super(message);
  }
}

export type Node =
  | { t: "num"; v: number }
  | { t: "str"; v: string }
  | { t: "bool"; v: boolean }
  | { t: "var"; name: string }
  | { t: "ident"; name: string }
  | { t: "call"; name: string; args: Node[] }
  | { t: "un"; op: "-" | "!"; a: Node }
  | { t: "bin"; op: string; a: Node; b: Node }
  | { t: "point"; items: Node[] };

interface Token {
  kind: "num" | "str" | "var" | "word" | "op" | "end";
  text: string;
  value?: number;
}

const WORD_OPS: Record<string, string> = {
  AND: "&&", OR: "||", XOR: "^^", NOT: "!",
  EQ: "==", NE: "!=", LT: "<", LE: "<=", GT: ">", GE: ">=",
};

function tokenize(text: string): Token[] {
  const tokens: Token[] = [];
  let i = 0;
  while (i < text.length) {
    const ch = text[i];
    if (/\s/.test(ch)) {
      i++;
      continue;
    }
    const rest = text.slice(i);
    let m: RegExpExecArray | null;
    if ((m = /^(?:\d+(?:\.\d*)?|\.\d+)(?:[eE][+-]?\d+)?/.exec(rest))) {
      tokens.push({ kind: "num", text: m[0], value: Number(m[0]) });
    } else if (ch === '"' || ch === "'") {
      const end = text.indexOf(ch, i + 1);
      if (end < 0) throw new ScriptError("GSR1001", "Text is missing its closing quote.");
      tokens.push({ kind: "str", text: text.slice(i + 1, end) });
      i = end + 1;
      continue;
    } else if ((m = /^#([A-Za-z_][A-Za-z0-9_]*(?:\.(?:#[A-Za-z_][A-Za-z0-9_]*|[A-Za-z0-9_]+))*)/.exec(rest))) {
      tokens.push({ kind: "var", text: m[1] });
    } else if ((m = /^[A-Za-z_][A-Za-z0-9_]*(?:\.[A-Za-z0-9_]+)*/.exec(rest))) {
      const upper = m[0].toUpperCase();
      if (WORD_OPS[upper]) tokens.push({ kind: "op", text: WORD_OPS[upper] });
      else tokens.push({ kind: "word", text: m[0] });
    } else if ((m = /^(?:==|!=|<=|>=|&&|\|\||[-+*/%()[\],<>!=])/.exec(rest))) {
      tokens.push({ kind: "op", text: m[0] === "=" ? "==" : m[0] });
    } else {
      throw new ScriptError("GSR1001", `Unexpected '${ch}' in an expression.`);
    }
    i += m![0].length;
  }
  tokens.push({ kind: "end", text: "" });
  return tokens;
}

class Parser {
  private pos = 0;
  constructor(private tokens: Token[]) {}

  parse(): Node {
    const node = this.or();
    if (this.peek().kind !== "end") throw new ScriptError("GSR1001", `Unexpected '${this.peek().text}' in an expression.`);
    return node;
  }

  private peek() {
    return this.tokens[this.pos];
  }
  private isOp(...ops: string[]) {
    const token = this.peek();
    return token.kind === "op" && ops.includes(token.text);
  }
  private take() {
    return this.tokens[this.pos++];
  }
  private expect(op: string) {
    if (!this.isOp(op)) throw new ScriptError("GSR1001", `Expected '${op}' in an expression.`);
    this.pos++;
  }

  private binary(next: () => Node, ...ops: string[]): Node {
    let left = next();
    while (this.isOp(...ops)) {
      const op = this.take().text;
      left = { t: "bin", op, a: left, b: next() };
    }
    return left;
  }
  private or = (): Node => this.binary(this.xor, "||");
  private xor = (): Node => this.binary(this.and, "^^");
  private and = (): Node => this.binary(this.comparison, "&&");
  private comparison = (): Node => this.binary(this.additive, "==", "!=", "<", "<=", ">", ">=");
  private additive = (): Node => this.binary(this.multiplicative, "+", "-");
  private multiplicative = (): Node => this.binary(this.unary, "*", "/", "%");

  private unary = (): Node => {
    if (this.isOp("-")) {
      this.pos++;
      return { t: "un", op: "-", a: this.unary() };
    }
    if (this.isOp("+")) {
      this.pos++;
      return this.unary();
    }
    if (this.isOp("!")) {
      this.pos++;
      return { t: "un", op: "!", a: this.unary() };
    }
    return this.primary();
  };

  private list(close: string): Node[] {
    const items: Node[] = [];
    if (this.isOp(close)) {
      this.pos++;
      return items;
    }
    for (;;) {
      items.push(this.or());
      if (this.isOp(",")) {
        this.pos++;
        continue;
      }
      this.expect(close);
      return items;
    }
  }

  private primary(): Node {
    const token = this.take();
    switch (token.kind) {
      case "num":
        return { t: "num", v: token.value! };
      case "str":
        return { t: "str", v: token.text };
      case "var":
        if (this.isOp("(")) {
          this.pos++;
          return { t: "call", name: token.text, args: this.list(")") };
        }
        return { t: "var", name: token.text };
      case "word": {
        const upper = token.text.toUpperCase();
        if (upper === "TRUE") return { t: "bool", v: true };
        if (upper === "FALSE") return { t: "bool", v: false };
        return { t: "ident", name: token.text };
      }
      case "op":
        if (token.text === "(") {
          const items = this.list(")");
          if (items.length === 1) return items[0];
          if (items.length === 2 || items.length === 3) return { t: "point", items };
          throw new ScriptError("GSR1001", "A point needs two or three numbers: (x, y) or (x, y, z).");
        }
        if (token.text === "[") {
          const inner = this.or();
          this.expect("]");
          return inner;
        }
        throw new ScriptError("GSR1001", `Unexpected '${token.text}' in an expression.`);
      default:
        throw new ScriptError("GSR1001", "The expression is incomplete.");
    }
  }
}

const cache = new Map<string, Node>();

export function parseExpression(text: string): Node {
  let node = cache.get(text);
  if (!node) {
    node = new Parser(tokenize(text)).parse();
    if (cache.size > 2000) cache.clear();
    cache.set(text, node);
  }
  return node;
}

export interface EvalEnv {
  /** Value of `#name`, or undefined when it has none. */
  getVar(name: string): Value | undefined;
  /** A user FUNCTION; reject with a ScriptError when the name is unknown. */
  call(name: string, args: Value[]): Promise<Value>;
}

export function truthy(value: Value): boolean {
  if (typeof value === "number") return value !== 0 && !Number.isNaN(value);
  if (typeof value === "boolean") return value;
  if (typeof value === "string") {
    const text = value.trim().toLowerCase();
    return text !== "" && text !== "0" && text !== "false" && text !== "null";
  }
  return value !== null;
}

export function formatNumber(value: number): string {
  if (!Number.isFinite(value)) return String(value);
  return String(Number(value.toFixed(6)));
}

/** Text form used in output lines and when a value is put into a device command. */
export function formatValue(value: Value): string {
  if (value === null) return "NULL";
  if (typeof value === "number") return formatNumber(value);
  if (typeof value === "string") return value;
  if (typeof value === "boolean") return value ? "true" : "false";
  switch (value.type) {
    case "point2":
      return `(${formatNumber(value.value.x)}, ${formatNumber(value.value.y)})`;
    case "point3":
      return `(${formatNumber(value.value.x)}, ${formatNumber(value.value.y)}, ${formatNumber(value.value.z)})`;
    default:
      return JSON.stringify(value.value);
  }
}

function asNumber(value: Value): number | undefined {
  if (typeof value === "number") return value;
  if (typeof value === "boolean") return value ? 1 : 0;
  if (typeof value === "string" && value.trim() !== "" && Number.isFinite(Number(value))) return Number(value);
  return undefined;
}

export function toNumber(value: Value): number {
  const n = asNumber(value);
  if (n === undefined) throw new ScriptError("GSR1102", `${describe(value)} is not a number.`);
  return n;
}

function describe(value: Value): string {
  return typeof value === "string" ? `"${value}"` : formatValue(value);
}

const DEG = Math.PI / 180;

function domain(ok: boolean, name: string, x: number) {
  if (!ok) throw new ScriptError("GSR1201", `${name}(${formatNumber(x)}) has no result.`);
}

const MATH: Record<string, { args: number; fn: (...a: number[]) => number }> = {
  sin: { args: 1, fn: (x) => Math.sin(x * DEG) },
  cos: { args: 1, fn: (x) => Math.cos(x * DEG) },
  tan: { args: 1, fn: (x) => Math.tan(x * DEG) },
  atan: { args: 1, fn: (x) => Math.atan(x) / DEG },
  atan2: { args: 2, fn: (y, x) => Math.atan2(y, x) / DEG },
  sqrt: { args: 1, fn: (x) => (domain(x >= 0, "sqrt", x), Math.sqrt(x)) },
  abs: { args: 1, fn: Math.abs },
  round: { args: 1, fn: Math.round },
  floor: { args: 1, fn: Math.floor },
  ceil: { args: 1, fn: Math.ceil },
  min: { args: 2, fn: Math.min },
  max: { args: 2, fn: Math.max },
  pow: { args: 2, fn: Math.pow },
  log: { args: 1, fn: (x) => (domain(x > 0, "log", x), Math.log(x)) },
  log10: { args: 1, fn: (x) => (domain(x > 0, "log10", x), Math.log10(x)) },
  exp: { args: 1, fn: Math.exp },
};

function compare(op: string, a: Value, b: Value): boolean {
  const x = asNumber(a);
  const y = asNumber(b);
  if (x !== undefined && y !== undefined) {
    switch (op) {
      case "==": return x === y;
      case "!=": return x !== y;
      case "<": return x < y;
      case "<=": return x <= y;
      case ">": return x > y;
      default: return x >= y;
    }
  }
  const s = formatValue(a);
  const t = formatValue(b);
  if (op === "==") return s === t;
  if (op === "!=") return s !== t;
  throw new ScriptError("GSR1102", `Cannot compare ${describe(a)} and ${describe(b)} with '${op}'.`);
}

export async function evaluate(node: Node, env: EvalEnv): Promise<Value> {
  switch (node.t) {
    case "num":
    case "str":
    case "bool":
      return node.v;
    case "ident":
      return node.name;
    case "var": {
      const value = env.getVar(node.name);
      if (value === undefined) throw new ScriptError("GSR1101", `#${node.name} has no value yet.`);
      return value;
    }
    case "point": {
      const n: number[] = [];
      for (const item of node.items) n.push(toNumber(await evaluate(item, env)));
      return n.length === 2
        ? { type: "point2", value: { x: n[0], y: n[1] } }
        : { type: "point3", value: { x: n[0], y: n[1], z: n[2] } };
    }
    case "call": {
      const args: Value[] = [];
      for (const arg of node.args) args.push(await evaluate(arg, env));
      const math = MATH[node.name.toLowerCase()];
      if (math) {
        if (args.length !== math.args) {
          throw new ScriptError("GSR1401", `#${node.name} needs ${math.args} value${math.args === 1 ? "" : "s"}; found ${args.length}.`);
        }
        const result = math.fn(...args.map(toNumber));
        if (!Number.isFinite(result)) throw new ScriptError("GSR1201", `#${node.name} has no result for these values.`);
        return result;
      }
      return env.call(node.name, args);
    }
    case "un": {
      const value = await evaluate(node.a, env);
      return node.op === "-" ? -toNumber(value) : truthy(value) ? 0 : 1;
    }
    case "bin": {
      const { op } = node;
      if (op === "&&" || op === "||") {
        const left = truthy(await evaluate(node.a, env));
        if (op === "&&" ? !left : left) return left ? 1 : 0;
        return truthy(await evaluate(node.b, env)) ? 1 : 0;
      }
      const a = await evaluate(node.a, env);
      const b = await evaluate(node.b, env);
      switch (op) {
        case "^^":
          return truthy(a) !== truthy(b) ? 1 : 0;
        case "+":
          if (asNumber(a) === undefined || asNumber(b) === undefined) return formatValue(a) + formatValue(b);
          return toNumber(a) + toNumber(b);
        case "-":
          return toNumber(a) - toNumber(b);
        case "*":
          return toNumber(a) * toNumber(b);
        case "/":
        case "%": {
          const divisor = toNumber(b);
          if (divisor === 0) throw new ScriptError("GSR1201", "Division by zero.");
          return op === "/" ? toNumber(a) / divisor : toNumber(a) % divisor;
        }
        default:
          return compare(op, a, b) ? 1 : 0;
      }
    }
  }
}

// ── conversion to and from stored variables ──

export function toVarValue(value: Value): VarValue {
  if (value === null) return { type: "null" };
  if (typeof value === "number") return { type: "number", value };
  if (typeof value === "string") return { type: "text", value };
  if (typeof value === "boolean") return { type: "bool", value };
  return value;
}

export function fromVarValue(value: VarValue): Value {
  switch (value.type) {
    case "null":
      return null;
    case "number":
    case "text":
    case "bool":
      return value.value;
    default:
      return value;
  }
}

/** Read `.X`, `.Count`, `.key`, `.0` … of a structured value; undefined when it has no such member. */
export function member(value: VarValue, path: string[]): VarValue | undefined {
  let current: VarValue = value;
  for (const part of path) {
    const key = part.toLowerCase();
    switch (current.type) {
      case "point2":
      case "point3": {
        const coords = current.value as { x: number; y: number; z?: number };
        const n = key === "x" ? coords.x : key === "y" ? coords.y : key === "z" ? coords.z : undefined;
        if (n === undefined) return undefined;
        current = { type: "number", value: n };
        break;
      }
      case "list": {
        if (key === "count" || key === "length") {
          current = { type: "number", value: current.value.length };
          break;
        }
        const item = current.value[Number(part)];
        if (!/^\d+$/.test(part) || item === undefined) return undefined;
        current = item;
        break;
      }
      case "matrix": {
        if (key === "rows") current = { type: "number", value: current.value.length };
        else if (key === "columns") current = { type: "number", value: current.value[0]?.length ?? 0 };
        else return undefined;
        break;
      }
      case "map": {
        const found = Object.keys(current.value).find((k) => k.toLowerCase() === key);
        if (found === undefined) return undefined;
        current = current.value[found];
        break;
      }
      default:
        return undefined;
    }
  }
  return current;
}

/** A device reply as a value: `31.00,43.00,-291.00` becomes a point, a number a number. */
export function replyToValue(reply: string): Value {
  const text = reply.trim();
  const parts = text.split(",").map((p) => p.trim());
  if (parts.length >= 2 && parts.length <= 3 && parts.every((p) => p !== "" && Number.isFinite(Number(p)))) {
    const n = parts.map(Number);
    return parts.length === 2
      ? { type: "point2", value: { x: n[0], y: n[1] } }
      : { type: "point3", value: { x: n[0], y: n[1], z: n[2] } };
  }
  if (text !== "" && Number.isFinite(Number(text))) return Number(text);
  return text;
}
