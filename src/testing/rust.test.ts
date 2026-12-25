import { describe, expect, it } from "vitest";
import ts from "typescript";
import { Comparer } from "./contract";
import { argsByArm, items, parseSource, rustConsts, rustFns, rustTypes } from "./rust";

const only = (raw: string) => rustTypes(parseSource(raw)).types[0];

describe("the reader of Rust source", () => {
  it("reads names, options and defaults as serde writes them", () => {
    const type = only(`
      /// A comment with "a quote" and { a brace.
      #[derive(Clone, Serialize, Deserialize)]
      #[serde(rename_all = "camelCase", default)]
      pub struct Job {
          pub id: String,
          #[serde(rename = "type")]
          pub kind: Kind,
          #[serde(
              default,
              skip_serializing_if = "Option::is_none"
          )]
          pub belt_speed: Option<HashMap<String, [f64; 2]>>,
          #[serde(skip)]
          runtime: Arc<Mutex<State>>,
      }`);
    expect(type.fields).toEqual([
      { key: "id", type: "String", skipIf: false, default: true },
      { key: "type", type: "Kind", skipIf: false, default: true },
      { key: "beltSpeed", type: "Option<HashMap<String, [f64; 2]>>", skipIf: true, default: true },
    ]);
  });

  it("reads the cases of an enum, tagged or not", () => {
    const type = only(`
      #[derive(Serialize)]
      #[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
      pub enum Event { EStop, #[serde(rename = "gone")] Lost { device_id: String }, Cell(CellState), }`);
    expect(type.tag).toBe("kind");
    expect(type.variants).toEqual([
      { key: "eStop", fields: null, types: [] },
      { key: "gone", fields: [{ key: "deviceId", type: "String", skipIf: false, default: false }], types: [] },
      { key: "cell", fields: null, types: ["CellState"] },
    ]);
  });

  it("is not misled by strings, characters, lifetimes and comments", () => {
    const src = parseSource(`
      const QUOTE: char = '"'; const BRACE: char = '{'; const TICK: char = '\\'';
      const RAW: &str = r#"a "quoted" }"#; /* { */
      fn f<'a>(x: &'a str) -> &'a str { x } // }
      pub const LAST: u16 = 7;`);
    expect(items(src)).toHaveLength(6);
    expect(rustConsts(src).RAW).toBe('r#"a "quoted" }"#');
    expect(rustConsts(src).LAST).toBe("7");
  });

  it("reads functions, constants of a module and the arguments of a match", () => {
    const src = parseSource(`
      pub mod plc { pub const COIL_RUN: u16 = 3; }
      pub async fn rename_job(engine: Eng<'_>, job_id: String, name: Option<String>) -> Cmd<Vec<Job>> { todo!() }
      fn dispatch() { match name { "a" | "b" => { let id: JobId = arg(&mut raw, "id")?; run(arg(&mut raw, "on")?) } "c" => {} } }`);
    expect(rustConsts(src, "plc")).toEqual({ COIL_RUN: "3" });
    expect(rustFns(src).get("rename_job")).toEqual({
      params: { engine: "Eng<'_>", job_id: "String", name: "Option<String>" },
      returns: "Cmd<Vec<Job>>",
    });
    expect(Object.fromEntries(argsByArm(src))).toEqual({ a: { id: "JobId", on: null }, b: { id: "JobId", on: null }, c: {} });
  });

  it("stops at a serde form it does not know", () => {
    const flat = '#[derive(Serialize)] pub struct A { #[serde(flatten)] pub b: B }';
    expect(() => only(flat)).toThrow(/A\.b: teach .* flatten/);
    expect(() => only('#[derive(Serialize)] #[serde(untagged)] pub enum A { B }')).toThrow(/untagged/);
    expect(() => only('#[derive(Serialize)] #[serde(rename_all = "UPPERCASE")] pub enum A { B }')).toThrow(/UPPERCASE/);
  });
});

describe("the comparison", () => {
  const RUST = `
    #[derive(Serialize)] #[serde(rename_all = "camelCase")]
    pub enum Mode { Ready, Fault }
    #[derive(Serialize)] #[serde(rename_all = "camelCase")]
    pub struct Cell { pub mode: Mode, pub fault: Option<String>, #[serde(skip_serializing_if = "Option::is_none")] pub at: Option<f64>, pub running: Vec<String> }`;
  const HERE = 'export type Mode = "ready" | "fault"; export interface Cell { mode: Mode; fault: string | null; at?: number | null; running: string[] }';

  function problems(rust: string, here: string): string[] {
    const host = ts.createCompilerHost({});
    const file = ts.createSourceFile("a.ts", here, ts.ScriptTarget.ES2022, true);
    const program = ts.createProgram(["a.ts"], { strict: true, noLib: false, types: [] }, {
      ...host,
      getSourceFile: (name, target) => (name === "a.ts" ? file : host.getSourceFile(name, target)),
      fileExists: (name) => name === "a.ts" || host.fileExists(name),
    });
    const checker = program.getTypeChecker();
    const { types, names } = rustTypes(parseSource(rust));
    const comparer = new Comparer({ types: new Map(types.map((t) => [t.name, t])), names }, checker, file);
    const cell = checker.getExportsOfModule(checker.getSymbolAtLocation(file)!).find((s) => s.name === "Cell")!;
    comparer.compare("Cell", "Cell", checker.getDeclaredTypeOfSymbol(cell));
    return comparer.problems;
  }

  it("finds each way the two sides can drift apart", () => {
    expect(problems(RUST, HERE)).toEqual([]);
    expect(problems(RUST, HERE.replace("fault: string | null; ", ""))).toEqual(["Cell: the field fault is missing here"]);
    expect(problems(RUST, HERE.replace("mode: Mode;", "mode: Mode; extra: number;"))).toEqual(["Cell: the field extra is not in the core"]);
    expect(problems(RUST, HERE.replace('| "fault"', '| "faulted"'))).toEqual(["Mode: the value fault is missing here", "Mode: the value faulted is not in the core"]);
    expect(problems(RUST, HERE.replace("at?:", "at:"))).toEqual(["Cell.at: is left out by the core when empty: it needs a ?"]);
    expect(problems(RUST, HERE.replace("running:", "running?:"))).toEqual(["Cell.running: is always there in the core: no ?"]);
    expect(problems(RUST, HERE.replace("string | null", "string"))).toEqual(["Cell.fault: may be null in the core, never here"]);
    expect(problems(RUST, HERE.replace("string[]", "number[]"))).toEqual(["Cell.running[]: text in the core, number here"]);
    expect(problems(RUST.replace("Vec<String>", "Vec<Name>"), HERE)).toEqual(["Cell.running[]: has the type Name, which src/testing/contract.ts does not know"]);
  });
});
