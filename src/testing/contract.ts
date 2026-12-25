// Compares the core's serde types with their TypeScript mirror, by what is sent on the wire.
// OWNER: lead (contract).
import ts from "typescript";
import { splitList, type RustField, type RustType } from "./rust";

export interface Rust {
  types: Map<string, RustType>;
  names: Record<string, string>;
}

/** Types whose reader and writer are written by hand in the core. */
const BY_HAND: Record<string, string> = { CodeSet: "Vec<CodeKind>" };
const NUMBER = /^(?:[iu](?:8|16|32|64|128|size)|f32|f64|Duration)$/;

export class Comparer {
  readonly problems: string[] = [];
  /** Core types met on the way, so what no mirror uses can be told. */
  readonly reached = new Set<string>();
  private readonly seen = new Set<string>();

  constructor(
    private readonly rust: Rust,
    private readonly checker: ts.TypeChecker,
    private readonly at: ts.Node,
  ) {}

  /** `rust` is a Rust type as written, `mirror` the TypeScript type of the same value. */
  compare(path: string, rust: string, mirror: ts.Type): void {
    const type = rust.replace(/^(?:\w+::)+/, "").trim();
    const generic = /^(\w+)\s*<([\s\S]*)>$/.exec(type);
    const args = generic ? splitList({ text: generic[2], shape: generic[2] }).map((p) => p.text.trim()) : [];
    const name = generic?.[1] ?? type;
    const is = (flag: ts.TypeFlags, what: string) => {
      if (!parts(mirror).every((p) => p.flags & flag)) this.wrong(path, `${what} in the core, ${this.show(mirror)} here`);
    };
    // Free JSON: the plugin's own data, or a saved window layout.
    if (type === "Value" || type === "serde_json::Value") return;
    if (mirror.flags & ts.TypeFlags.Unknown && name === "Option") return this.compare(path, args[0], mirror);
    if (name === "Option") {
      if (!hasNull(mirror)) this.wrong(path, "may be null in the core, never here");
      return this.compare(path, args[0], this.checker.getNonNullableType(mirror));
    }
    if (mirror.flags & ts.TypeFlags.Any) return this.wrong(path, "is any here");
    if (hasNull(mirror) && type !== "()") return this.wrong(path, "may be null here, never in the core");
    if (["Box", "Arc", "Cow"].includes(name)) return this.compare(path, args[args.length - 1], mirror);
    if (["Vec", "VecDeque", "HashSet", "BTreeSet"].includes(name)) return this.list(path, [args[0]], mirror);
    if (type.startsWith("[")) return this.list(path, [type.slice(1, type.lastIndexOf(";"))], mirror);
    if (type === "()") {
      if (!(mirror.flags & (ts.TypeFlags.Void | ts.TypeFlags.Null))) this.wrong(path, `nothing in the core, ${this.show(mirror)} here`);
      return;
    }
    if (type.startsWith("(")) return this.list(path, splitList({ text: type.slice(1, -1), shape: type.slice(1, -1) }).map((p) => p.text), mirror);
    if (name === "HashMap" || name === "BTreeMap") {
      const value = mirror.getStringIndexType();
      if (value) return this.compare(`${path}[]`, args[1], value);
      // `Record` over a union of names: each has the value's type.
      if (!mirror.getProperties().length) return this.wrong(path, `a map in the core, ${this.show(mirror)} here`);
      for (const p of mirror.getProperties()) this.compare(`${path}.${p.name}`, args[1], this.typeOf(p));
      return;
    }
    if (["String", "str", "&str", "PathBuf", "char"].includes(type) || type === "&'static str") return is(ts.TypeFlags.StringLike, "text");
    if (type === "bool") return is(ts.TypeFlags.BooleanLike, "a boolean");
    if (NUMBER.test(type)) return is(ts.TypeFlags.NumberLike, "a number");
    if (BY_HAND[type]) {
      this.reached.add(type);
      return this.compare(path, BY_HAND[type], mirror);
    }
    if (this.rust.names[type]) return this.compare(path, this.rust.names[type], mirror);
    const known = this.rust.types.get(type);
    if (!known) return this.wrong(path, `has the type ${type}, which src/testing/contract.ts does not know`);
    this.named(path, known, mirror);
  }

  /** An argument the interface sends: an `Option` may also be left out. */
  argument(path: string, rust: string, mirror: ts.Type): void {
    const inner = /^Option\s*<([\s\S]*)>$/.exec(rust)?.[1];
    const type = inner === undefined ? mirror : this.checker.getNonNullableType(mirror);
    // Only ever sent as null: there is no value to compare.
    if (type.flags & ts.TypeFlags.Never) return;
    this.compare(path, inner ?? rust, type);
  }

  private list(path: string, of: string[], mirror: ts.Type) {
    const values = this.checker.isTupleType(mirror)
      ? this.checker.getTypeArguments(mirror as ts.TypeReference)
      : this.checker.isArrayType(mirror) ? [this.checker.getTypeArguments(mirror as ts.TypeReference)[0]] : null;
    if (!values) return this.wrong(path, `a list in the core, ${this.show(mirror)} here`);
    for (let i = 0; i < Math.max(of.length, values.length); i++) {
      this.compare(`${path}[]`, of[Math.min(i, of.length - 1)], values[Math.min(i, values.length - 1)]);
    }
  }

  private named(path: string, type: RustType, mirror: ts.Type) {
    this.reached.add(type.name);
    const key = `${type.name}:${(mirror as ts.Type & { id: number }).id}`;
    if (this.seen.has(key)) return;
    this.seen.add(key);
    if (type.kind === "newtype") return this.compare(path, type.inner!, mirror);
    if (type.kind === "struct") return this.fields(type.name, type.fields, mirror);
    const tag = type.tag;
    if (!tag && type.variants.every((v) => !v.fields && !v.types.length)) {
      const here = parts(mirror).map((p) => (p.isStringLiteral() ? p.value : this.show(p)));
      this.sameKeys(type.name, "value", type.variants.map((v) => v.key), here);
      return;
    }
    const cases = new Map<string, ts.Type>();
    for (const part of parts(mirror)) {
      if (tag) {
        const p = part.getProperty(tag);
        for (const v of p ? parts(this.typeOf(p)) : []) if (v.isStringLiteral()) cases.set(v.value, part);
      } else if (part.isStringLiteral()) cases.set(part.value, part);
      else for (const p of part.getProperties()) cases.set(p.name, this.typeOf(p));
    }
    this.sameKeys(type.name, "case", type.variants.map((v) => v.key), [...cases.keys()]);
    for (const v of type.variants) {
      const part = cases.get(v.key);
      if (!part) continue;
      const own = `${type.name}.${v.key}`;
      if (tag && type.content) {
        const content = part.getProperty(type.content);
        if (v.types.length && content) this.compare(own, v.types.length > 1 ? `(${v.types.join(", ")})` : v.types[0], this.typeOf(content));
        else if (v.types.length || content || v.fields) this.wrong(own, `${type.content} is not the same`);
      } else if (v.types.length === 1 && tag) {
        const inner = this.rust.types.get(v.types[0]);
        if (!inner) this.wrong(own, `teach src/testing/contract.ts the case ${v.types[0]}`);
        else {
          this.reached.add(inner.name);
          this.fields(own, inner.fields, part, tag);
        }
      } else if (v.types.length) this.compare(own, v.types.length > 1 ? `(${v.types.join(", ")})` : v.types[0], part);
      else this.fields(own, v.fields ?? [], part, tag);
    }
  }

  private fields(owner: string, fields: RustField[], mirror: ts.Type, tag?: string) {
    if (parts(mirror).length > 1) return this.wrong(owner, `one shape in the core, ${this.show(mirror)} here`);
    const here = mirror.getProperties().filter((p) => p.name !== tag);
    this.sameKeys(owner, "field", fields.map((f) => f.key), here.map((p) => p.name));
    for (const f of fields) {
      const p = here.find((x) => x.name === f.key);
      if (!p) continue;
      const path = `${owner}.${f.key}`;
      const optional = (p.flags & ts.SymbolFlags.Optional) !== 0;
      const inner = /^Option\s*<([\s\S]*)>$/.exec(f.type)?.[1];
      if (f.skipIf && !optional) this.wrong(path, "is left out by the core when empty: it needs a ?");
      if (optional && !f.skipIf && !f.default && inner === undefined) this.wrong(path, "is always there in the core: no ?");
      const type = this.typeOf(p);
      // A left-out `Option` is never sent as null.
      if (inner !== undefined && (f.skipIf || (optional && f.default)) && !hasNull(type)) this.compare(path, inner, this.checker.getNonNullableType(type));
      else this.compare(path, f.type, hasNull(type) || !optional ? withoutUndefined(this.checker, type) : this.checker.getNonNullableType(type));
    }
  }

  private sameKeys(owner: string, what: string, core: string[], here: string[]) {
    for (const k of core) if (!here.includes(k)) this.wrong(owner, `the ${what} ${k} is missing here`);
    for (const k of here) if (!core.includes(k)) this.wrong(owner, `the ${what} ${k} is not in the core`);
  }

  private typeOf(symbol: ts.Symbol): ts.Type {
    return this.checker.getTypeOfSymbolAtLocation(symbol, this.at);
  }

  private show(type: ts.Type): string {
    return this.checker.typeToString(type).slice(0, 120);
  }

  private wrong(path: string, what: string) {
    this.problems.push(`${path}: ${what}`);
  }
}

const parts = (type: ts.Type): ts.Type[] => (type.isUnion() ? type.types : [type]).filter((t) => !(t.flags & (ts.TypeFlags.Undefined | ts.TypeFlags.Null)));
const hasNull = (type: ts.Type): boolean => (type.isUnion() ? type.types : [type]).some((t) => t.flags & ts.TypeFlags.Null);

/** `T | null | undefined` to `T | null`: a missing key and null read the same in the core. */
function withoutUndefined(checker: ts.TypeChecker, type: ts.Type): ts.Type {
  return hasNull(type) ? type : checker.getNonNullableType(type);
}
