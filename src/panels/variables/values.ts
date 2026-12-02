// Pure helpers of the Variables panel: showing values, reading what the user typed, and
// turning the flat variable list into a tree by dotted prefix.
// OWNER: ui-program.
import type { VarEntry, VarValue } from "../../api/types";

export type VarType = VarValue["type"];

/** Types that are edited in place; the others are shown read-only. */
export function isSimple(value: VarValue): boolean {
  return value.type === "number" || value.type === "text" || value.type === "bool" || value.type === "null";
}

/** A number as people write it: up to 4 decimals, no trailing zeros, never "-0". */
export function formatNumber(value: number): string {
  if (!Number.isFinite(value)) return Number.isNaN(value) ? "NaN" : value > 0 ? "∞" : "-∞";
  if (Number.isInteger(value)) return String(value === 0 ? 0 : value);
  const magnitude = Math.abs(value);
  if (magnitude >= 1e9 || magnitude < 1e-4) {
    // Trim the zeros of the mantissa only: the exponent may end in a zero too ("e+10").
    const [mantissa, exponent] = value.toPrecision(6).split("e");
    const trimmed = mantissa.includes(".") ? mantissa.replace(/\.?0+$/, "") : mantissa;
    return exponent ? `${trimmed}e${exponent}` : trimmed;
  }
  const text = value.toFixed(4).replace(/\.?0+$/, "");
  return text === "-0" ? "0" : text;
}

function clip(text: string, max: number): string {
  return text.length > max ? `${text.slice(0, Math.max(1, max - 1))}…` : text;
}

/** One-line preview of a value, at most `max` characters. */
export function previewValue(value: VarValue, max = 80): string {
  switch (value.type) {
    case "null":
      return "null";
    case "number":
      return formatNumber(value.value);
    case "text":
      return clip(JSON.stringify(value.value), max);
    case "bool":
      return value.value ? "true" : "false";
    case "point2":
      return `(${formatNumber(value.value.x)}, ${formatNumber(value.value.y)})`;
    case "point3":
      return `(${formatNumber(value.value.x)}, ${formatNumber(value.value.y)}, ${formatNumber(value.value.z)})`;
    case "matrix": {
      const rows = value.value.length;
      const columns = rows ? value.value[0].length : 0;
      return `${rows}×${columns}`;
    }
    case "list": {
      const parts: string[] = [];
      let length = 2;
      for (const item of value.value) {
        const part = previewValue(item, 24);
        if (length + part.length + 2 > max - 2) {
          parts.push("…");
          break;
        }
        parts.push(part);
        length += part.length + 2;
      }
      return `[${parts.join(", ")}]`;
    }
    case "map": {
      const parts: string[] = [];
      let length = 2;
      for (const [key, item] of Object.entries(value.value)) {
        const part = `${key}: ${previewValue(item, 24)}`;
        if (length + part.length + 2 > max - 2) {
          parts.push("…");
          break;
        }
        parts.push(part);
        length += part.length + 2;
      }
      return `{${parts.join(", ")}}`;
    }
  }
}

/** Number of items of a structured value (for the "4 items" hint); null for simple values. */
export function itemCount(value: VarValue): number | null {
  if (value.type === "list") return value.value.length;
  if (value.type === "map") return Object.keys(value.value).length;
  if (value.type === "matrix") return value.value.length;
  return null;
}

/** A matrix as aligned rows of text. */
export function formatMatrix(rows: number[][]): string {
  const cells = rows.map((row) => row.map(formatNumber));
  const width = Math.max(1, ...cells.flat().map((cell) => cell.length));
  return cells.map((row) => row.map((cell) => cell.padStart(width)).join("  ")).join("\n");
}

/** Multi-line, indented view of a structured value for the read-only inspector. */
export function prettyValue(value: VarValue, indent = 0): string {
  const pad = "  ".repeat(indent);
  switch (value.type) {
    case "matrix":
      return formatMatrix(value.value)
        .split("\n")
        .map((line) => pad + line)
        .join("\n");
    case "list":
      if (value.value.length === 0) return `${pad}[]`;
      return value.value
        .map((item, index) => {
          const label = `${pad}${index}: `;
          return isFlat(item) ? label + previewValue(item, 200) : `${label.trimEnd()}\n${prettyValue(item, indent + 1)}`;
        })
        .join("\n");
    case "map": {
      const entries = Object.entries(value.value);
      if (entries.length === 0) return `${pad}{}`;
      return entries
        .map(([key, item]) => {
          const label = `${pad}${key}: `;
          return isFlat(item) ? label + previewValue(item, 200) : `${label.trimEnd()}\n${prettyValue(item, indent + 1)}`;
        })
        .join("\n");
    }
    default:
      return pad + previewValue(value, 200);
  }
}

function isFlat(value: VarValue): boolean {
  return value.type !== "matrix" && value.type !== "list" && value.type !== "map";
}

// ── reading what the user typed ──

/** Accepts a comma as the decimal mark. Null when the text is not a number. */
export function parseNumberText(text: string): number | null {
  const cleaned = text.trim().replace(",", ".");
  if (!/^[+-]?(?:\d+\.?\d*|\.\d+)(?:[eE][+-]?\d+)?$/.test(cleaned)) return null;
  const value = Number(cleaned);
  return Number.isFinite(value) ? value : null;
}

const TRUE_WORDS = new Set(["true", "yes", "on", "1", "đúng", "có", "bật"]);
const FALSE_WORDS = new Set(["false", "no", "off", "0", "sai", "không", "tắt"]);

export function parseBoolText(text: string): boolean | null {
  const word = text.trim().toLowerCase();
  if (TRUE_WORDS.has(word)) return true;
  if (FALSE_WORDS.has(word)) return false;
  return null;
}

/** Read an edit of a variable that keeps its type. Null when the text does not fit. */
export function parseInput(type: "number" | "text" | "bool", text: string): VarValue | null {
  if (type === "number") {
    const value = parseNumberText(text);
    return value === null ? null : { type: "number", value };
  }
  if (type === "bool") {
    const value = parseBoolText(text);
    return value === null ? null : { type: "bool", value };
  }
  return { type: "text", value: text };
}

/**
 * Read the value of a new variable without asking for its type: a number, true / false,
 * a point `(x, y)` or `(x, y, z)`, nothing (empty), or else text. Quotes force text.
 */
export function parseLoose(text: string): VarValue {
  const trimmed = text.trim();
  if (trimmed === "") return { type: "null" };
  const quoted = /^"(.*)"$|^'(.*)'$/s.exec(trimmed);
  if (quoted) return { type: "text", value: quoted[1] ?? quoted[2] ?? "" };
  const number = parseNumberText(trimmed);
  if (number !== null) return { type: "number", value: number };
  if (/^(true|false)$/i.test(trimmed)) return { type: "bool", value: trimmed.toLowerCase() === "true" };
  if (/^null$/i.test(trimmed)) return { type: "null" };
  const point = /^\(([^()]*)\)$/.exec(trimmed);
  if (point) {
    const parts = point[1].split(/[;,]/).map((part) => parseNumberText(part));
    if (parts.length === 2 && parts.every((part) => part !== null)) {
      return { type: "point2", value: { x: parts[0]!, y: parts[1]! } };
    }
    if (parts.length === 3 && parts.every((part) => part !== null)) {
      return { type: "point3", value: { x: parts[0]!, y: parts[1]!, z: parts[2]! } };
    }
  }
  return { type: "text", value: text };
}

/** The text an inline editor starts with. */
export function editText(value: VarValue): string {
  if (value.type === "number") return formatNumber(value.value);
  if (value.type === "text") return value.value;
  if (value.type === "bool") return value.value ? "true" : "false";
  return "";
}

const NAME = /^[A-Za-z_][A-Za-z0-9_]*(\.[A-Za-z0-9_]+)*$/;

/** A variable name: letters, digits and `_`, parts joined with dots, no leading digit. */
export function isValidName(name: string): boolean {
  return NAME.test(name);
}

/** What the user typed as a name, without a leading `#` or spaces. */
export function cleanName(text: string): string {
  return text.trim().replace(/^#/, "");
}

// ── tree ──

const collator = new Intl.Collator("en", { numeric: true, sensitivity: "base" });

/** Order names the way people expect: Slot2 before Slot10, case ignored. */
export function naturalCompare(a: string, b: string): number {
  return collator.compare(a, b) || (a < b ? -1 : a > b ? 1 : 0);
}

export interface TreeNode {
  /** Full dotted path of this node. */
  path: string;
  /** Text shown for it (the part of the path below its parent). */
  label: string;
  /** Name of the variable at this path, if there is one. */
  name: string | null;
  children: TreeNode[];
  /** Variables at or below this node. */
  count: number;
}

/**
 * Build the tree of dotted names. A prefix with a single variable under it is not worth a
 * group: `Camera.Offset` alone stays one row.
 */
export function buildTree(names: readonly string[]): TreeNode[] {
  interface Raw {
    part: string;
    path: string;
    leaf: boolean;
    children: Map<string, Raw>;
  }
  const root: Raw = { part: "", path: "", leaf: false, children: new Map() };
  for (const name of names) {
    let node = root;
    const parts = name.split(".");
    parts.forEach((part, index) => {
      let child = node.children.get(part);
      if (!child) {
        child = { part, path: parts.slice(0, index + 1).join("."), leaf: false, children: new Map() };
        node.children.set(part, child);
      }
      node = child;
    });
    node.leaf = true;
    node.path = name;
  }

  const convert = (raw: Raw, parentPath: string): TreeNode[] => {
    const children = [...raw.children.values()]
      .sort((a, b) => naturalCompare(a.part, b.part))
      .flatMap((child) => convert(child, raw.path));
    const count = children.reduce((sum, child) => sum + child.count, 0) + (raw.leaf ? 1 : 0);
    const label = parentPath ? raw.path.slice(parentPath.length + 1) : raw.path;
    const out: TreeNode[] = [];
    if (raw.leaf) out.push({ path: raw.path, label, name: raw.path, children: [], count: 1 });
    if (children.length === 1) {
      // One row below: lift it up with its longer label instead of a one-row group.
      const only = children[0];
      out.push({ ...only, label: parentPath ? only.path.slice(parentPath.length + 1) : only.path });
    } else if (children.length > 0) {
      out.push({ path: raw.path, label, name: null, children, count: count - (raw.leaf ? 1 : 0) });
    }
    return out;
  };

  return [...root.children.values()].sort((a, b) => naturalCompare(a.part, b.part)).flatMap((child) => convert(child, ""));
}

export type Row =
  | { kind: "group"; key: string; path: string; label: string; depth: number; count: number; open: boolean }
  | { kind: "var"; key: string; name: string; label: string; depth: number };

/** The visible rows, top to bottom. Groups in `collapsed` hide what is below them. */
export function flattenTree(nodes: readonly TreeNode[], collapsed: ReadonlySet<string>, depth = 0, out: Row[] = []): Row[] {
  for (const node of nodes) {
    if (node.name !== null) {
      out.push({ kind: "var", key: `v:${node.name}`, name: node.name, label: node.label, depth });
      continue;
    }
    const open = !collapsed.has(node.path);
    out.push({ kind: "group", key: `g:${node.path}`, path: node.path, label: node.label, depth, count: node.count, open });
    if (open) flattenTree(node.children, collapsed, depth + 1, out);
  }
  return out;
}

/** Paths of every group in the tree (for "collapse all"). */
export function groupPaths(nodes: readonly TreeNode[], out: string[] = []): string[] {
  for (const node of nodes) {
    if (node.name === null) {
      out.push(node.path);
      groupPaths(node.children, out);
    }
  }
  return out;
}

/** Does a variable match what was typed in the filter box (name or value)? */
export function matchesFilter(entry: VarEntry, filter: string): boolean {
  const wanted = filter.trim().toLowerCase().replace(/^#/, "");
  if (!wanted) return true;
  if (entry.name.toLowerCase().includes(wanted)) return true;
  return previewValue(entry.value, 200).toLowerCase().includes(wanted);
}

/** A cheap fingerprint of a set of names: the tree is rebuilt only when it changes. */
export function namesKey(names: readonly string[]): string {
  return names.join("\n");
}
