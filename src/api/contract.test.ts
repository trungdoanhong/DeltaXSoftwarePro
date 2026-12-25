// The TypeScript contract is written by hand; this holds it against the core's source, so that
// a field, a value or an argument that one side forgot fails here and not on a machine.
// OWNER: lead (contract).
import { describe, expect, it } from "vitest";
import ts from "typescript";
import { PLC_MAP } from "../features/line/plcMap";
import { Comparer, type Rust } from "../testing/contract";
import { argsByArm, readRust, rustConsts, rustFiles, rustFns, rustTypes } from "../testing/rust";
import { PLUGIN_FILE_EXTENSION, PLUGIN_FILE_FORMAT, PLUGIN_PERMISSIONS, PLUGIN_SDK, PLUGIN_STORE_FORMAT } from "./pluginTypes";

const root = ts.sys.getCurrentDirectory();
const paths = ["types", "pluginTypes", "commands"].map((f) => `${root}/src/api/${f}.ts`);
const program = ts.createProgram(paths, {
  target: ts.ScriptTarget.ES2022,
  module: ts.ModuleKind.ESNext,
  moduleResolution: ts.ModuleResolutionKind.Bundler,
  lib: ["lib.es2022.d.ts", "lib.dom.d.ts"],
  strict: true,
  noEmit: true,
  types: [],
});
const checker = program.getTypeChecker();
const typesFile = program.getSourceFile(paths[0])!;
const commandsFile = program.getSourceFile(paths[2])!;
const exported = (file: ts.SourceFile) => new Map(checker.getExportsOfModule(checker.getSymbolAtLocation(file)!).map((s) => [s.name, s]));
const mirror = exported(typesFile);
const api = checker.getDeclaredTypeOfSymbol(exported(commandsFile).get("Api")!);

/** Core name to its name here, where they differ. */
const OTHER_NAME: Record<string, string> = { Error: "ApiError", ToolSummary: "McpToolSummary" };
/** Core types the interface never sees, and why. */
const CORE_ONLY: Record<string, string> = {
  CharucoSpec: "the maths of a printed board; the interface sends a BoardSpec",
  CommandRequest: "a command inside the core; the interface sends its parts",
  FollowSegment: "one piece of a follow, between the core and a robot's protocol",
};

const rust: Rust = { types: new Map(), names: {} };
for (const path of [...rustFiles("crates/deltax-contract/src"), "crates/deltax-core/src/dry_run.rs", "crates/deltax-mcp/src/lib.rs", "src-tauri/src/updater.rs"]) {
  const { types, names } = rustTypes(readRust(path));
  for (const t of types) {
    if (rust.types.has(t.name)) throw new Error(`two types are named ${t.name}`);
    rust.types.set(t.name, t);
  }
  Object.assign(rust.names, names);
}

const mirrorType = (name: string): ts.Type | undefined => {
  const symbol = mirror.get(OTHER_NAME[name] ?? name);
  return symbol && symbol.flags & (ts.SymbolFlags.Interface | ts.SymbolFlags.TypeAlias) ? checker.getDeclaredTypeOfSymbol(symbol) : undefined;
};

/** Each `invoke("name", { … })` of commands.ts: its arguments' types, and what it answers. */
const calls = new Map<string, { args: Record<string, ts.Type>; answer: ts.Type }>();
(function visit(node: ts.Node) {
  if (ts.isCallExpression(node) && node.expression.getText() === "invoke" && ts.isStringLiteral(node.arguments[0])) {
    const args: Record<string, ts.Type> = {};
    const object = node.arguments[1];
    if (object && !ts.isObjectLiteralExpression(object)) throw new Error(`cannot read ${node.getText()}`);
    for (const p of object?.properties ?? []) {
      if (ts.isPropertyAssignment(p)) args[p.name.getText()] = checker.getTypeAtLocation(p.initializer);
      else if (ts.isShorthandPropertyAssignment(p)) args[p.name.text] = checker.getTypeOfSymbolAtLocation(checker.getShorthandAssignmentValueSymbol(p)!, p);
      else throw new Error(`cannot read ${p.getText()}`);
    }
    // The answer is what the method of `Api` promises.
    let at: ts.Node = node;
    while (!ts.isPropertyAssignment(at) && !ts.isMethodDeclaration(at)) at = at.parent;
    const method = checker.getTypeOfSymbolAtLocation(api.getProperty(at.name.getText())!, at);
    const promise = method.getCallSignatures()[0].getReturnType();
    calls.set(node.arguments[0].text, { args, answer: checker.getAwaitedType(promise)! });
  }
  ts.forEachChild(node, visit);
})(commandsFile);

/** Not a contract argument: what Tauri gives a command by itself. */
const INJECTED = /^(?:Eng|State|AppHandle|Webview|Channel)\b/;
const camel = (name: string) => name.replace(/_(\w)/g, (_, c: string) => c.toUpperCase());
const shell = new Map([...rustFns(readRust("src-tauri/src/commands.rs"))].map(([name, f]) => [
  name,
  {
    args: Object.fromEntries(Object.entries(f.params).filter(([, type]) => !INJECTED.test(type)).map(([k, type]) => [camel(k), type])),
    answer: /^(?:Cmd|Result)<([\s\S]*)>$/.exec(f.returns)?.[1].replace(/,\s*Error$/, "") ?? f.returns,
  },
]));

describe("the contract with the core", () => {
  it("has the core's types, field by field", () => {
    expect(rust.types.size).toBeGreaterThan(150);
    const comparer = new Comparer(rust, checker, typesFile);
    for (const name of rust.types.keys()) {
      const type = mirrorType(name);
      if (type) comparer.compare(name, name, type);
    }
    expect(comparer.problems).toEqual([]);
    const alone = [...rust.types.keys()].filter((name) => !comparer.reached.has(name));
    expect(alone.sort()).toEqual(Object.keys(CORE_ONLY).sort());
  });

  it("sends each command what the window's shell reads, and expects what it answers", () => {
    expect(calls.size).toBeGreaterThan(150);
    const comparer = new Comparer(rust, checker, commandsFile);
    for (const [name, call] of calls) {
      // Tauri's own channel carries the events.
      if (name === "subscribe_events" || name === "unsubscribe_events") continue;
      const command = shell.get(name);
      if (!command) {
        comparer.problems.push(`${name}: the shell has no such command`);
        continue;
      }
      expect(Object.keys(call.args).sort(), name).toEqual(Object.keys(command.args).sort());
      for (const [key, type] of Object.entries(command.args)) comparer.argument(`${name}(${key})`, type, call.args[key]);
      comparer.compare(`${name} answers`, command.answer, call.answer);
    }
    expect(comparer.problems).toEqual([]);
  });

  it("is read the same way by the remote door", () => {
    const dispatched = argsByArm(readRust("crates/deltax-remote/src/dispatch.rs"));
    const own = argsByArm(readRust("crates/deltax-remote/src/server.rs"));
    let read = 0;
    for (const [name, call] of calls) {
      const args = dispatched.get(name) ?? own.get(name);
      if (!args) continue;
      read++;
      // The door's own calls share an arm, which reads what one of them needs.
      const keys = Object.keys(call.args);
      expect(dispatched.has(name) ? Object.keys(args).sort() : keys.filter((k) => k in args).sort(), name).toEqual(keys.sort());
      for (const key of keys) if (args[key]) expect(plainType(args[key]), `${name}(${key})`).toBe(plainType(shell.get(name)!.args[key]));
    }
    expect(read).toBeGreaterThan(110);
  });

  it("names the plugin rights and versions as the core does", () => {
    const plugins = readRust("crates/deltax-contract/src/plugins.rs");
    const consts = rustConsts(plugins);
    expect([consts.PLUGIN_SDK, consts.PLUGIN_FILE_FORMAT, consts.PLUGIN_FILE_EXTENSION, consts.PLUGIN_STORE_FORMAT]).toEqual(
      [String(PLUGIN_SDK), ...[PLUGIN_FILE_FORMAT, PLUGIN_FILE_EXTENSION, PLUGIN_STORE_FORMAT].map((v) => JSON.stringify(v))],
    );
    expect(rust.types.get("PluginPermission")!.variants.map((v) => v.key)).toEqual(PLUGIN_PERMISSIONS);
  });

  it("shows the PLC the addresses the core answers", () => {
    const plc = rustConsts(readRust("crates/deltax-core/src/line.rs"), "plc");
    const n = (name: string) => Number(plc[name]);
    const free = `${n("FREE_FIRST")}–${n("FREE_FIRST") + n("FREE_COUNT") - 1}`;
    expect(PLC_MAP).toEqual([
      ...(["run", "stop", "home"] as const).map((what) => ({ area: "coil", address: plc[`COIL_${what.toUpperCase()}`], what })),
      { area: "coil", address: free, what: "in" },
      ...([["READY", "ready"], ["RUNNING", "running"], ["FAULT", "fault"], ["NEEDS_HOME", "needsHome"], ["ESTOP", "estop"]] as const).map(([name, what]) => ({ area: "discreteInput", address: plc[`BIT_${name}`], what })),
      { area: "discreteInput", address: free, what: "out" },
      { area: "holdingRegister", address: plc.WORD_PRODUCT, what: "product" },
      { area: "holdingRegister", address: free, what: "inWord" },
      { area: "inputRegister", address: plc.WORD_STATE, what: "state" },
      { area: "inputRegister", address: `${n("WORD_COUNT")}–${n("WORD_COUNT") + 1}`, what: "count" },
      { area: "inputRegister", address: plc.WORD_PRODUCT_NOW, what: "productNow" },
      { area: "inputRegister", address: plc.WORD_HEARTBEAT, what: "heartbeat" },
      { area: "inputRegister", address: free, what: "outWord" },
    ]);
  });
});

/** `Type` for `module::Type`, with the core's other names resolved, without spaces. */
function plainType(type: string): string {
  return type.replace(/\b\w+::/g, "").replace(/\w+/g, (word) => rust.names[word] ?? word).replace(/\s+/g, "");
}
