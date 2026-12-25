// Reads the core's Rust source for tests that hold the TypeScript side against it. It knows the
// forms this repository uses; a form it does not know is an error, never a silent pass.
// OWNER: lead (contract).
import ts from "typescript";

const root = ts.sys.getCurrentDirectory();

/** Rust source with the comments blanked, and the same text with the strings blanked too: the
 *  second shows the structure, the first the values, at the same positions. */
export interface Source {
  text: string;
  shape: string;
}

export function parseSource(raw: string): Source {
  const text = raw.split("");
  const shape = raw.split("");
  const blank = (out: string[], from: number, to: number) => {
    for (let k = from; k < Math.min(to, out.length); k++) if (out[k] !== "\n") out[k] = " ";
  };
  let i = 0;
  while (i < raw.length) {
    const fence = /\w/.test(raw[i - 1] ?? " ") ? null : /^r(#*)"/.exec(raw.slice(i, i + 12));
    if (raw.startsWith("//", i)) {
      const end = (raw.indexOf("\n", i) + 1 || raw.length + 1) - 1;
      blank(text, i, end);
      blank(shape, i, end);
      i = end;
    } else if (raw.startsWith("/*", i)) {
      const end = (raw.indexOf("*/", i) + 1 || raw.length) + 1;
      blank(text, i, end);
      blank(shape, i, end);
      i = end;
    } else if (fence) {
      const from = i + fence[0].length;
      const end = raw.indexOf(`"${fence[1]}`, from);
      blank(shape, from, end);
      i = end + 1 + fence[1].length;
    } else if (raw[i] === '"') {
      let end = i + 1;
      while (end < raw.length && raw[end] !== '"') end += raw[end] === "\\" ? 2 : 1;
      blank(shape, i + 1, end);
      i = end + 1;
    } else if (raw[i] === "'") {
      // A character, or the name of a lifetime.
      const char = /^'(?:\\(?:u\{\w+\}|x\w\w|.)|[^\\'])'/u.exec(raw.slice(i, i + 14));
      if (char) blank(shape, i + 1, i + char[0].length - 1);
      i += char?.[0].length ?? 1;
    } else i++;
  }
  return { text: text.join(""), shape: shape.join("") };
}

export function readRust(path: string): Source {
  const raw = ts.sys.readFile(`${root}/${path}`);
  if (raw === undefined) throw new Error(`${path} is not there`);
  return parseSource(raw);
}

export function rustFiles(folder: string): string[] {
  return ts.sys
    .readDirectory(`${root}/${folder}`, [".rs"])
    .map((file) => file.replaceAll("\\", "/").slice(root.replaceAll("\\", "/").length + 1))
    .sort();
}

const CLOSES: Record<string, string> = { "(": ")", "[": "]", "{": "}", "<": ">" };

/** The position after the bracket that closes the one at `open`. */
export function closing(shape: string, open: number): number {
  const stack: string[] = [];
  for (let i = open; i < shape.length; i++) {
    const c = shape[i];
    if (c === "(" || c === "[" || c === "{") stack.push(CLOSES[c]);
    else if (c === ")" || c === "]" || c === "}") {
      if (stack.pop() !== c) throw new Error(`unbalanced ${c}`);
      if (!stack.length) return i + 1;
    }
  }
  throw new Error("a bracket is not closed");
}

/** Split at the commas that are in no bracket, generic arguments included. */
export function splitList(src: Source): Source[] {
  const out: Source[] = [];
  let depth = 0;
  let from = 0;
  const cut = (to: number) => {
    const part = { text: src.text.slice(from, to), shape: src.shape.slice(from, to) };
    if (part.text.trim()) out.push(part);
  };
  for (let i = 0; i < src.shape.length; i++) {
    const c = src.shape[i];
    if ("([{<".includes(c)) depth++;
    else if (")]}".includes(c) || (c === ">" && !"-=".includes(src.shape[i - 1]))) depth--;
    else if (c === "," && depth === 0) {
      cut(i);
      from = i + 1;
    }
  }
  cut(src.shape.length);
  return out;
}

const slice = (src: Source, from: number, to?: number): Source => ({ text: src.text.slice(from, to), shape: src.shape.slice(from, to) });

interface Item {
  attrs: Source[];
  body: Source;
}

/** The items of a module, or the fields of a type, with their attributes. */
function takeAttrs(src: Source): Item {
  const attrs: Source[] = [];
  let i = 0;
  for (;;) {
    while (/\s/.test(src.shape[i] ?? "")) i++;
    if (src.shape[i] !== "#") break;
    const open = src.shape.indexOf("[", i);
    const end = closing(src.shape, open);
    attrs.push(slice(src, open + 1, end - 1));
    i = end;
  }
  return { attrs, body: slice(src, i) };
}

export function items(src: Source): Item[] {
  const out: Item[] = [];
  let rest = src;
  while (rest.shape.trim()) {
    const { attrs, body } = takeAttrs(rest);
    if (!body.shape.trim()) break;
    // These end at a semicolon, whatever brackets they hold; the others also at a closing brace.
    const toSemicolon = /^(?:pub(?:\([^)]*\))?\s+)?(?:use|const(?!\s+fn\b)|static|type)\b/.test(body.shape);
    let end = 0;
    for (;;) {
      const c = body.shape[end];
      if (c === undefined) break;
      if (c === ";") {
        end++;
        break;
      }
      if (c === "(" || c === "[" || c === "{") {
        end = closing(body.shape, end);
        if (c === "{" && !toSemicolon) break;
      } else end++;
    }
    out.push({ attrs, body: slice(body, 0, end) });
    rest = slice(body, end);
  }
  return out;
}

export interface Serde {
  rename?: string;
  renameAll?: string;
  renameAllFields?: string;
  tag?: string;
  content?: string;
  default?: boolean;
  skip?: boolean;
  skipIf?: boolean;
  denyUnknown?: boolean;
}

const SERDE = {
  container: ["rename_all", "rename_all_fields", "tag", "content", "default", "deny_unknown_fields"],
  field: ["rename", "skip", "default", "skip_serializing_if"],
  variant: ["rename", "rename_all"],
} as const;

function serde(attrs: Source[], where: keyof typeof SERDE, name: string): Serde {
  const out: Serde = {};
  for (const attr of attrs) {
    if (!/^\s*serde\s*\(/.test(attr.shape)) continue;
    const open = attr.shape.indexOf("(");
    for (const arg of splitList(slice(attr, open + 1, closing(attr.shape, open) - 1))) {
      const [, key, value] = /^\s*(\w+)\s*(?:=\s*"([^"]*)")?\s*$/.exec(arg.text) ?? [];
      if (!key || !(SERDE[where] as readonly string[]).includes(key)) {
        throw new Error(`${name}: teach src/testing/rust.ts the serde attribute ${arg.text.trim()} on a ${where}`);
      }
      if (key === "rename") out.rename = value;
      else if (key === "rename_all") out.renameAll = value;
      else if (key === "rename_all_fields") out.renameAllFields = value;
      else if (key === "tag") out.tag = value;
      else if (key === "content") out.content = value;
      else if (key === "default") out.default = true;
      else if (key === "skip") out.skip = true;
      else if (key === "skip_serializing_if") out.skipIf = true;
      else if (key === "deny_unknown_fields") out.denyUnknown = true;
    }
  }
  return out;
}

function renamed(name: string, rule: string | undefined, what: "field" | "variant"): string {
  if (!rule) return name;
  const words = what === "field" ? name.split("_").filter(Boolean) : (name.match(/[A-Z][a-z0-9]*/g) ?? [name]).map((w) => w.toLowerCase());
  const cap = (w: string) => w.charAt(0).toUpperCase() + w.slice(1);
  switch (rule) {
    case "camelCase":
      // serde lowers only the first letter of a variant: `EStopX` is `eStopX`.
      return what === "variant" ? name.charAt(0).toLowerCase() + name.slice(1) : words.map((w, i) => (i ? cap(w) : w)).join("");
    case "snake_case":
      return words.join("_");
    case "kebab-case":
      return words.join("-");
    case "lowercase":
      return what === "variant" ? name.toLowerCase() : name;
    default:
      throw new Error(`${name}: teach src/testing/rust.ts rename_all = "${rule}"`);
  }
}

export interface RustField {
  key: string;
  type: string;
  /** Left out when empty, so the other side may not find it. */
  skipIf: boolean;
  /** May be left out when it is sent to the core. */
  default: boolean;
}

export interface RustVariant {
  key: string;
  fields: RustField[] | null;
  /** The types of a tuple variant. */
  types: string[];
}

export interface RustType {
  name: string;
  kind: "struct" | "newtype" | "enum";
  tag?: string;
  content?: string;
  fields: RustField[];
  /** The type inside a newtype. */
  inner?: string;
  variants: RustVariant[];
}

function fields(src: Source, rule: string | undefined, allDefault: boolean, owner: string): RustField[] {
  const out: RustField[] = [];
  for (const part of splitList(src)) {
    const { attrs, body } = takeAttrs(part);
    const m = /^(?:pub(?:\([^)]*\))?\s+)?(\w+)\s*:\s*([\s\S]+)$/.exec(body.text.trim());
    if (!m) throw new Error(`${owner}: cannot read the field ${body.text.trim()}`);
    const s = serde(attrs, "field", `${owner}.${m[1]}`);
    if (s.skip) continue;
    out.push({ key: s.rename ?? renamed(m[1], rule, "field"), type: m[2].replace(/\s+/g, " ").trim(), skipIf: !!s.skipIf, default: allDefault || !!s.default });
  }
  return out;
}

/** The types of a file that serde writes or reads, and its `type` names. */
export function rustTypes(src: Source): { types: RustType[]; names: Record<string, string> } {
  const types: RustType[] = [];
  const names: Record<string, string> = {};
  for (const { attrs, body } of items(src)) {
    const alias = /^pub\s+type\s+(\w+)\s*=\s*([^;]+);/.exec(body.text);
    if (alias) {
      names[alias[1]] = alias[2].replace(/\s+/g, " ").trim();
      continue;
    }
    if (!attrs.some((a) => /^\s*derive\s*\(/.test(a.text) && /\b(?:Serialize|Deserialize)\b/.test(a.text))) continue;
    const head = /^(?:pub(?:\([^)]*\))?\s+)?(struct|enum)\s+(\w+)\s*([{(;])/.exec(body.text);
    if (!head) {
      // Private helpers of a hand-written reader may be generic; a public type may not.
      if (/^pub\s/.test(body.text)) throw new Error(`cannot read ${body.text.slice(0, 60)}`);
      continue;
    }
    if (!body.text.startsWith("pub ")) continue;
    const [, what, name, open] = head;
    const s = serde(attrs, "container", name);
    if (open === ";") {
      types.push({ name, kind: "struct", fields: [], variants: [] });
      continue;
    }
    const from = body.shape.indexOf(open);
    const inside = slice(body, from + 1, closing(body.shape, from) - 1);
    if (what === "struct" && open === "(") {
      const parts = splitList(inside).map((p) => takeAttrs(p).body.text.replace(/^\s*pub(?:\([^)]*\))?\s+/, "").trim());
      if (parts.length !== 1) throw new Error(`${name}: teach src/testing/rust.ts tuple structs`);
      types.push({ name, kind: "newtype", inner: parts[0], fields: [], variants: [] });
    } else if (what === "struct") {
      types.push({ name, kind: "struct", fields: fields(inside, s.renameAll, !!s.default, name), variants: [] });
    } else {
      const variants = splitList(inside).map((part): RustVariant => {
        const v = takeAttrs(part);
        const m = /^(\w+)\s*(?:([({])|$|=)/.exec(v.body.text.trim());
        if (!m) throw new Error(`${name}: cannot read the variant ${v.body.text.trim()}`);
        const own = serde(v.attrs, "variant", `${name}::${m[1]}`);
        const key = own.rename ?? renamed(m[1], s.renameAll, "variant");
        if (!m[2]) return { key, fields: null, types: [] };
        const at = v.body.shape.indexOf(m[2]);
        const content = slice(v.body, at + 1, closing(v.body.shape, at) - 1);
        return m[2] === "{"
          ? { key, fields: fields(content, own.renameAll ?? s.renameAllFields, false, `${name}::${m[1]}`), types: [] }
          : { key, fields: null, types: splitList(content).map((p) => p.text.trim()) };
      });
      types.push({ name, kind: "enum", tag: s.tag, content: s.content, fields: [], variants });
    }
  }
  return { types, names };
}

/** The `const` items of a file, or of one `mod` in it: name to the text of its value. */
export function rustConsts(src: Source, mod?: string): Record<string, string> {
  let from = src;
  if (mod) {
    const found = items(src).find(({ body }) => new RegExp(`^(?:pub(?:\\([^)]*\\))?\\s+)?mod\\s+${mod}\\s*\\{`).test(body.shape));
    if (!found) throw new Error(`there is no mod ${mod}`);
    const open = found.body.shape.indexOf("{");
    from = slice(found.body, open + 1, closing(found.body.shape, open) - 1);
  }
  const out: Record<string, string> = {};
  for (const { body } of items(from)) {
    const m = /^(?:pub(?:\([^)]*\))?\s+)?const\s+(\w+)\s*:[^=]*=\s*([\s\S]*);\s*$/.exec(body.text);
    if (m) out[m[1]] = m[2].trim();
  }
  return out;
}

/** The functions of a file: each parameter's type by name, and the type that is returned. */
export function rustFns(src: Source): Map<string, { params: Record<string, string>; returns: string }> {
  const out = new Map<string, { params: Record<string, string>; returns: string }>();
  for (const { body } of items(src)) {
    const head = /^(?:pub(?:\([^)]*\))?\s+)?(?:async\s+)?fn\s+(\w+)/.exec(body.text);
    if (!head) continue;
    const open = body.shape.indexOf("(", head[0].length);
    const end = closing(body.shape, open);
    const params: Record<string, string> = {};
    for (const part of splitList(slice(body, open + 1, end - 1))) {
      const m = /^\s*(?:mut\s+)?(\w+)\s*:\s*([\s\S]+)$/.exec(part.text);
      if (m) params[m[1]] = m[2].replace(/\s+/g, " ").trim();
    }
    const returns = /^\s*->\s*([\s\S]*?)\s*(?:where\b[\s\S]*)?$/.exec(body.text.slice(end, body.shape.indexOf("{", end)))?.[1] ?? "()";
    out.set(head[1], { params, returns: returns.replace(/\s+/g, " ") });
  }
  return out;
}

/** The arms of the `match` on a call's name: the arguments each reads with `arg(…, "key")`. */
export function argsByArm(src: Source): Map<string, Record<string, string | null>> {
  const out = new Map<string, Record<string, string | null>>();
  for (const m of src.text.matchAll(/((?:"\w+"\s*\|\s*)*"\w+")\s*=>\s*\{/g)) {
    const open = m.index + m[0].length - 1;
    const body = src.text.slice(open, closing(src.shape, open));
    const args: Record<string, string | null> = {};
    for (const a of body.matchAll(/(?:let\s+(?:mut\s+)?\w+\s*:\s*([^=;]+?)\s*=\s*)?\barg\(\s*&mut\s+\w+\s*,\s*"(\w+)"\s*,?\s*\)/g)) {
      args[a[2]] = a[1]?.replace(/\s+/g, " ") ?? null;
    }
    for (const name of m[1].matchAll(/"(\w+)"/g)) out.set(name[1], { ...out.get(name[1]), ...args });
  }
  return out;
}
