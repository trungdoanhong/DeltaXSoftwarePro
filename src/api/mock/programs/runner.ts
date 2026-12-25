// A toy GScript runner for the browser mock: it walks a program line by line with small
// delays so the UI can show the running line, variables changing and output arriving.
// It is not the real runtime (that lives in the Rust core) but it follows the same language
// rules for the parts it implements: variables, expressions, IF / FOR / WHILE / SWITCH,
// functions, labels, subprograms, the guard commands and device lines.
// OWNER: ui-program.
import type { Detection, Diagnostic, FoundPart, OutputLevel, VarValue, WorkerState } from "../../types";
import {
  ScriptError,
  type EvalEnv,
  type Value,
  evaluate,
  formatValue,
  fromVarValue,
  member,
  parseExpression,
  replyToValue,
  toNumber,
  toVarValue,
  truthy,
} from "./expr";
import { Routing } from "../../gscriptRoute";
import { findPrimitive } from "./reference";
import {
  conditionOf,
  firstWord,
  inlineStatement,
  maskStringsAndComments,
  parseCall,
  splitArguments,
  splitDevicePrefix,
  splitStatement,
} from "./syntax";

export interface RunnerHost {
  getVar(name: string): VarValue | undefined;
  setVar(name: string, value: VarValue): void;
  varNames(): Iterable<string>;
  output(level: OutputLevel, line: number | null, text: string): void;
  state(state: WorkerState, line: number | null): void;
  /**
   * Send one line to a device and resolve with its reply once the device finished.
   * `device` is the word used in the program (`robot0`) or null for the default device.
   * Reject with `{ code, message }` like the API does.
   */
  send(device: string | null, text: string, timeoutMs?: number): Promise<string>;
  /** True when something outside ended the run (the cell faulted). */
  aborted?(): boolean;
  /** Refill the virtual D600 table. */
  practiceFeed?(keepTray: boolean): void;
  /** A picture of a vision job; on a belt also when it was taken (s) and the belt velocity. */
  detect?(job: string, list?: string | null): Promise<Detection & { time?: number; belt?: [number, number] | null }>;
  /** Choose the product by its name, code or number; reject like the API does. */
  selectProduct?(key: string | number): Promise<void>;
  /** An arm's tool (`useTool`) or work frame (`useFrame`, null: the robot's own) for the program's robot; reject like the API does. */
  useArm?(what: "tool" | "frame", name: string | null): Promise<string | null>;
}

export interface RunnerOptions {
  /** 1-based line to start at. */
  fromLine?: number | null;
  /** Pause before every executed statement, in ms. 0 runs flat out (tests). */
  stepDelayMs?: number;
  /** Bound a motion preview and pass G04 through to its virtual clock. */
  traceMotion?: boolean;
  /** The device the program runs on; its lines without a device word reach the host as null. */
  device?: string | null;
}

export type RunOutcome =
  | { outcome: "completed" }
  | { outcome: "stopped"; line: number | null }
  | { outcome: "failed" | "faulted"; error: Diagnostic };

interface Stmt {
  line: number;
  text: string;
  word: string;
  number: number | null;
}

type LoopState =
  | { each: false; name: string; end: number; step: number }
  | { each: true; item: string; list: string; index: number };

interface Frame {
  locals: Map<string, Value> | null;
  loops: Map<number, LoopState>;
}

type Next = { pc: number } | { ret: Value };

interface FunctionDef {
  start: number;
  params: string[];
}

const STOP = Symbol("stop");
const ABORT = Symbol("abort");
const MAX_DEPTH = 20;
/** Device errors that mean "the outcome is unknown": the worker ends as faulted. */
const FAULT_CODES = new Set(["timeout", "disconnected", "quarantined", "cellFaulted"]);

const next = (pc: number): Next => ({ pc });

export class ToyRunner {
  private stmts: Stmt[];
  private labels = new Map<string, number>();
  private numbered = new Map<number, number>();
  private subprograms = new Map<string, number>();
  private subprogramEnd = new Map<number, number>();
  private functions = new Map<string, FunctionDef>();
  /** opener index ↔ closer index, both directions. */
  private match = new Map<number, number>();
  /** IF index → its ELIF / ELSE / ENDIF indices in order. */
  private branches = new Map<number, number[]>();
  /** ELIF / ELSE / CASE / DEFAULT index → the index of its IF or SWITCH. */
  private owner = new Map<number, number>();
  /** Statement index → innermost FOR / WHILE around it (-1: none). */
  private loopOf: number[] = [];

  private readonly routing: Routing;
  private callStack: number[] = [];
  private depth = 0;
  private steps = 0;
  private line: number | null = null;
  private lastState = "";
  private stopRequested = false;
  private wake: (() => void) | null = null;
  private stopped: Promise<void>;
  private resolveStopped!: () => void;
  /** Robots this program made follow a conveyor. */
  private following = new Set<string | null>();
  /** A path written between `PATH BEGIN` and `PATH END`: its moves, gathered. */
  private path: { device: string | null; moves: string[]; line: number } | null = null;

  constructor(
    source: string,
    private host: RunnerHost,
    private options: RunnerOptions = {},
  ) {
    this.routing = new Routing(options.device);
    this.stmts = source
      .replace(/\r\n?/g, "\n")
      .split("\n")
      .map((raw, index) => {
        const { number, text } = splitStatement(raw);
        return { line: index + 1, text, word: firstWord(text), number };
      });
    this.stopped = new Promise((resolve) => (this.resolveStopped = resolve));
    this.index();
  }

  /** Wake a script delay, but keep waiting for any command already sent. */
  finishAfterCommand() {
    this.stopRequested = true;
    this.wake?.();
  }

  /** Ask the run to end; `run()` resolves with `stopped` shortly after. */
  stop() {
    this.stopRequested = true;
    this.resolveStopped();
    this.wake?.();
  }

  async run(): Promise<RunOutcome> {
    const from = this.options.fromLine ?? 1;
    let pc = this.stmts.findIndex((s) => s.line >= from && s.text !== "");
    if (pc < 0) pc = this.stmts.length;
    try {
      await this.exec(pc, { locals: null, loops: new Map() });
      if (this.path) {
        this.line = this.path.line;
        throw new ScriptError("GSR1502", `PATH BEGIN on line ${this.path.line} has no PATH END: the path was not sent.`);
      }
      await this.release();
      return { outcome: "completed" };
    } catch (e) {
      if (e !== ABORT) await this.release();
      if (e === STOP) return { outcome: "stopped", line: this.line };
      const line = this.line ?? 1;
      if (e === ABORT) {
        return { outcome: "faulted", error: diagnostic("GSR1503", line, "The cell stopped because of a device fault.") };
      }
      if (e instanceof ScriptError) return { outcome: "failed", error: diagnostic(e.code, line, e.message) };
      const api = e as { code?: string; message?: string };
      if (typeof api?.code === "string") {
        const faulted = FAULT_CODES.has(api.code);
        return {
          outcome: faulted ? "faulted" : "failed",
          error: diagnostic(faulted ? "GSR1503" : "GSR1502", line, api.message ?? api.code),
        };
      }
      return { outcome: "failed", error: diagnostic("GSR1999", line, e instanceof Error ? e.message : String(e)) };
    }
  }

  // ── preparation ──

  private index() {
    const stack: number[] = [];
    const loops: number[] = [];
    this.stmts.forEach((stmt, i) => {
      this.loopOf[i] = loops.length ? loops[loops.length - 1] : -1;
      if (!stmt.text) return;
      if (stmt.number !== null && !this.numbered.has(stmt.number)) this.numbered.set(stmt.number, i);
      const top = stack[stack.length - 1];
      const topWord = top === undefined ? "" : this.stmts[top].word;
      const close = (opener: string) => {
        if (topWord !== opener) return;
        this.match.set(top, i);
        this.match.set(i, top);
        stack.pop();
        if (opener === "FOR" || opener === "WHILE") loops.pop();
        if (opener === "IF") this.branches.get(top)!.push(i);
      };
      switch (stmt.word) {
        case "IF":
          if (!inlineStatement(stmt.text)) {
            stack.push(i);
            this.branches.set(i, []);
          }
          break;
        case "ELIF":
        case "ELSE":
          if (topWord === "IF") {
            this.branches.get(top)!.push(i);
            this.owner.set(i, top);
          }
          break;
        case "ENDIF":
          close("IF");
          break;
        case "FOR":
        case "WHILE":
          stack.push(i);
          loops.push(i);
          break;
        case "ENDFOR":
          close("FOR");
          break;
        case "ENDWHILE":
          close("WHILE");
          break;
        case "SWITCH":
          stack.push(i);
          this.branches.set(i, []);
          break;
        case "CASE":
        case "DEFAULT":
          if (topWord === "SWITCH") {
            this.branches.get(top)!.push(i);
            this.owner.set(i, top);
          }
          break;
        case "ENDSWITCH":
          close("SWITCH");
          break;
        case "FUNCTION": {
          const def = /^FUNCTION\s+([A-Za-z_][A-Za-z0-9_]*)\s*(?:\(([^)]*)\))?/i.exec(stmt.text);
          if (def) {
            const params = (def[2] ?? "").split(",").map((p) => p.trim().replace(/^#/, "")).filter(Boolean);
            this.functions.set(def[1].toUpperCase(), { start: i, params });
          }
          stack.push(i);
          // A function body is its own loop scope.
          loops.push(-1);
          break;
        }
        case "ENDFUNCTION":
          if (topWord === "FUNCTION") loops.pop();
          close("FUNCTION");
          break;
        case "LABEL": {
          const name = /^LABEL\s+([A-Za-z_][A-Za-z0-9_]*)/i.exec(stmt.text)?.[1];
          if (name && !this.labels.has(name.toUpperCase())) this.labels.set(name.toUpperCase(), i);
          break;
        }
        default: {
          const sub = /^O(\d+)$/.exec(stmt.word);
          if (sub && !this.subprograms.has(sub[1])) this.subprograms.set(sub[1], i);
        }
      }
    });
    // Where each subprogram ends: its first M99 outside nested blocks.
    for (const start of this.subprograms.values()) {
      for (let i = start + 1; i < this.stmts.length; i++) {
        if (/^O\d+$/.test(this.stmts[i].word)) break;
        if (this.stmts[i].word === "M99") {
          this.subprogramEnd.set(start, i);
          break;
        }
      }
    }
  }

  // ── execution ──

  private async exec(start: number, frame: Frame): Promise<Value> {
    let pc = start;
    while (pc < this.stmts.length) {
      const stmt = this.stmts[pc];
      if (!stmt.text) {
        pc++;
        continue;
      }
      await this.tick(stmt.line);
      const result = await this.step(pc, stmt, frame);
      if ("ret" in result) return result.ret;
      pc = result.pc;
    }
    return null;
  }

  private checkStop() {
    if (this.stopRequested) throw STOP;
    if (this.host.aborted?.()) throw ABORT;
  }

  private setState(state: WorkerState) {
    const key = `${state}:${this.line}`;
    if (key === this.lastState) return;
    this.lastState = key;
    this.host.state(state, this.line);
  }

  private async tick(line: number) {
    this.checkStop();
    this.line = line;
    this.setState("running");
    const pause = this.options.stepDelayMs ?? 0;
    this.steps++;
    if (this.options.traceMotion && this.steps > 5000) throw new ScriptError("GSR1301", "Too many preview steps.");
    if (pause > 0) await this.wait(pause);
    else if (this.steps % 64 === 0) await this.wait(0);
  }

  /** Sleep that ends early when Stop is pressed. */
  private async wait(ms: number) {
    if (this.options.traceMotion && ms > 0) throw new ScriptError("GSR1301", "Only G04 waits are supported in motion previews.");
    await new Promise<void>((resolve) => {
      const done = () => {
        clearTimeout(timer);
        if (this.wake === done) this.wake = null;
        resolve();
      };
      const timer = setTimeout(done, ms);
      this.wake = done;
    });
    this.checkStop();
  }

  private async untilDone<T>(work: Promise<T>): Promise<T> {
    work.catch(() => undefined); // a failure that arrives after Stop is of no interest
    const result = await Promise.race([work, this.stopped.then(() => STOP)]);
    this.checkStop();
    return result as T;
  }

  private env(frame: Frame): EvalEnv {
    return {
      getVar: (name) => this.getVar(name, frame),
      call: (name, args) => this.callFunction(name, args),
    };
  }

  private eval(text: string, frame: Frame): Promise<Value> {
    if (!text.trim()) throw new ScriptError("GSR1001", "A value is missing here.");
    return evaluate(parseExpression(text.trim()), this.env(frame));
  }

  private async step(pc: number, stmt: Stmt, frame: Frame): Promise<Next> {
    const { text, word } = stmt;
    switch (word) {
      case "IF": {
        const taken = truthy(await this.eval(conditionOf(text), frame));
        const inline = inlineStatement(text);
        if (inline) return taken ? this.simple(inline, pc, frame) : next(pc + 1);
        if (taken) return next(pc + 1);
        for (const branch of this.branches.get(pc) ?? []) {
          const b = this.stmts[branch];
          if (b.word === "ELIF") {
            this.line = b.line;
            if (truthy(await this.eval(conditionOf(b.text), frame))) return next(branch + 1);
          } else if (b.word === "ELSE") {
            const tail = b.text.slice(4).trim();
            return tail ? this.simple(tail, branch, frame) : next(branch + 1);
          } else {
            return next(branch + 1);
          }
        }
        return next(pc + 1);
      }
      case "ELIF":
      case "ELSE": {
        // Reached by running off the end of the branch above: leave the IF block.
        const open = this.owner.get(pc);
        const end = open === undefined ? undefined : this.match.get(open);
        return next(end === undefined ? pc + 1 : end + 1);
      }
      case "ENDIF":
      case "ENDSWITCH":
        return next(pc + 1);
      case "FOR":
        return this.enterFor(pc, text, frame);
      case "ENDFOR":
        return this.endFor(pc, frame);
      case "WHILE": {
        if (truthy(await this.eval(conditionOf(text), frame))) return next(pc + 1);
        const end = this.match.get(pc);
        if (end === undefined) throw new ScriptError("GSR1701", "WHILE has no ENDWHILE.");
        return next(end + 1);
      }
      case "ENDWHILE": {
        const open = this.match.get(pc);
        return next(open === undefined ? pc + 1 : open);
      }
      case "SWITCH": {
        const value = await this.eval(text.slice(6), frame);
        let fallback: number | undefined;
        for (const branch of this.branches.get(pc) ?? []) {
          const b = this.stmts[branch];
          if (b.word === "DEFAULT") fallback = branch;
          else if (b.word === "CASE") {
            const candidate = await this.eval(b.text.slice(4).replace(/:\s*$/, ""), frame);
            if (formatValue(candidate) === formatValue(value)) return next(branch + 1);
          }
        }
        if (fallback !== undefined) return next(fallback + 1);
        const end = this.match.get(pc);
        return next(end === undefined ? pc + 1 : end + 1);
      }
      case "CASE":
      case "DEFAULT": {
        // No fall-through: the previous CASE is done.
        const open = this.owner.get(pc);
        const end = open === undefined ? undefined : this.match.get(open);
        return next(end === undefined ? pc + 1 : end + 1);
      }
      case "FUNCTION": {
        const end = this.match.get(pc);
        return next(end === undefined ? pc + 1 : end + 1);
      }
      case "ENDFUNCTION":
        return frame.locals ? { ret: null } : next(pc + 1);
      default:
        return this.simple(text, pc, frame);
    }
  }

  private async enterFor(pc: number, text: string, frame: Frame): Promise<Next> {
    const end = this.match.get(pc);
    if (end === undefined) throw new ScriptError("GSR1701", "FOR has no ENDFOR.");
    const each = /^FOR\s+EACH\s+#([A-Za-z_][\w.]*)\s+IN\s+#([A-Za-z_][\w.]*)\s*$/i.exec(text);
    if (each) {
      const state: LoopState = { each: true, item: each[1], list: each[2], index: 0 };
      if (!this.loadItem(state, frame)) return next(end + 1);
      frame.loops.set(pc, state);
      return next(pc + 1);
    }
    const masked = maskStringsAndComments(text);
    const head = /^FOR\s+#([A-Za-z_][\w.]*)\s*=/i.exec(masked);
    // The keywords, not a variable that contains them (`#Path.Step`, `#To`).
    const keyword = (word: string, from: number) => {
      const found = new RegExp(`(?<![#.\\w])${word}(?![\\w.])`, "i").exec(masked.slice(from));
      return found ? from + found.index : -1;
    };
    const toAt = head ? keyword("TO", head[0].length) : -1;
    if (!head || toAt < 0) throw new ScriptError("GSR1701", "Use FOR #i = start TO end STEP step.");
    const stepIndex = keyword("STEP", toAt + 2);
    const stepAt = stepIndex < 0 ? null : { index: stepIndex };
    const first = toNumber(await this.eval(text.slice(head[0].length, toAt), frame));
    const last = toNumber(await this.eval(text.slice(toAt + 2, stepAt ? stepAt.index : undefined), frame));
    const step = stepAt ? toNumber(await this.eval(text.slice(stepAt.index + 4), frame)) : 1;
    if (step === 0) throw new ScriptError("GSR1201", "STEP cannot be 0.");
    this.setVar(head[1], first, frame);
    if (step > 0 ? first > last : first < last) return next(end + 1);
    frame.loops.set(pc, { each: false, name: head[1], end: last, step });
    return next(pc + 1);
  }

  private endFor(pc: number, frame: Frame): Next {
    const open = this.match.get(pc);
    const state = open === undefined ? undefined : frame.loops.get(open);
    if (open === undefined || !state) return next(pc + 1);
    if (state.each) {
      state.index++;
      if (this.loadItem(state, frame)) return next(open + 1);
    } else {
      const value = toNumber(this.getVar(state.name, frame) ?? 0) + state.step;
      this.setVar(state.name, value, frame);
      if (state.step > 0 ? value <= state.end : value >= state.end) return next(open + 1);
    }
    frame.loops.delete(open);
    return next(pc + 1);
  }

  /** FOR EACH: publish item `index` as `#item_current_<field>`; false when the list ended. */
  private loadItem(state: Extract<LoopState, { each: true }>, frame: Frame): boolean {
    const whole = this.host.getVar(state.list);
    if (whole?.type === "list") {
      // Like the app: the counter is the number of the item, its values are `_current_X` ….
      const item = whole.value[state.index];
      if (!item) return false;
      this.setVar(state.item, state.index, frame);
      const fields: [string, VarValue][] =
        item.type === "point3" || item.type === "point2"
          ? [
              ["X", { type: "number", value: item.value.x }],
              ["Y", { type: "number", value: item.value.y }],
              ["Z", { type: "number", value: item.type === "point3" ? item.value.z : 0 }],
            ]
          : item.type === "map"
            ? Object.entries(item.value)
            : [];
      for (const [field, value] of fields) this.host.setVar(`${state.item}_current_${field}`, value);
      return true;
    }
    const prefix = `${state.list}.${state.index}.`;
    const x = this.host.getVar(`${prefix}X`);
    if (!x || (x.type === "text" && x.value.toUpperCase() === "NULL")) return false;
    for (const name of [...this.host.varNames()]) {
      if (!name.startsWith(prefix)) continue;
      const value = this.host.getVar(name);
      if (value) this.host.setVar(`${state.item}_current_${name.slice(prefix.length)}`, value);
    }
    return true;
  }

  /** A statement that is not a block keyword. Also runs what follows `IF … THEN`. */
  private async simple(text: string, pc: number, frame: Frame): Promise<Next> {
    const word = firstWord(text);
    switch (word) {
      case "IF": {
        // Nested inline form: IF a THEN IF b THEN statement.
        const inline = inlineStatement(text);
        const taken = truthy(await this.eval(conditionOf(text), frame));
        return taken && inline ? this.simple(inline, pc, frame) : next(pc + 1);
      }
      case "RETURN": {
        const rest = text.slice(6).trim();
        return { ret: rest ? await this.eval(rest, frame) : null };
      }
      case "LOCAL": {
        const local = /^LOCAL\s+#([A-Za-z_][A-Za-z0-9_]*)\s*(?:=\s*(.+))?$/i.exec(text);
        if (!local) throw new ScriptError("GSR1001", "Use LOCAL #name or LOCAL #name = value.");
        const value = local[2] ? await this.eval(local[2], frame) : 0;
        if (frame.locals) frame.locals.set(local[1], value);
        else this.setVar(local[1], value, frame);
        return next(pc + 1);
      }
      case "LABEL":
        return next(pc + 1);
      case "JUMP": {
        const target = this.labels.get(text.slice(4).trim().toUpperCase());
        if (target === undefined) throw new ScriptError("GSR1701", `Label '${text.slice(4).trim()}' does not exist.`);
        return next(target);
      }
      case "GOTO": {
        const target = this.numbered.get(Number(text.slice(4).trim()));
        if (target === undefined) throw new ScriptError("GSR1701", `Line N${text.slice(4).trim()} does not exist.`);
        return next(target);
      }
      case "BREAK":
      case "CONTINUE": {
        const loop = this.loopOf[pc];
        const end = loop >= 0 ? this.match.get(loop) : undefined;
        if (loop < 0 || end === undefined) throw new ScriptError("GSR1701", `${word} is not inside FOR or WHILE.`);
        if (word === "CONTINUE") return next(end);
        frame.loops.delete(loop);
        return next(end + 1);
      }
      case "SELECT":
        this.routing.select(text.slice(6));
        return next(pc + 1);
      case "SYNC": {
        await this.sync(text, frame);
        return next(pc + 1);
      }
      case "M99": {
        const back = this.callStack.pop();
        return back === undefined ? { ret: null } : next(back);
      }
    }
    if (/^O\d+$/.test(word)) {
      // A subprogram body met in normal flow is a definition: step over it.
      const end = this.subprogramEnd.get(pc);
      return next(end === undefined ? pc + 1 : end + 1);
    }

    const call = parseCall(text, (key) => findPrimitive(key) !== undefined);
    if (call) {
      const spec = findPrimitive(call.key);
      if (spec) {
        await this.primitive(spec.key, spec.name, call.args, frame);
        return next(pc + 1);
      }
      const sub = this.subprograms.get(call.name.replace(/^O/i, ""));
      if (call.macro && sub !== undefined) {
        if (this.callStack.length >= MAX_DEPTH) throw new ScriptError("GSR1601", "Subprograms are nested more than 20 deep.");
        this.callStack.push(pc + 1);
        return next(sub + 1);
      }
      if (!call.macro && this.functions.has(call.name.toUpperCase())) {
        const args: Value[] = [];
        for (const arg of call.args) args.push(await this.eval(arg, frame));
        await this.callFunction(call.name, args);
        return next(pc + 1);
      }
      throw new ScriptError("GSR1401", `Unknown command '${call.name}'.`);
    }

    if (text.startsWith("#")) {
      const equals = assignmentAt(text);
      if (equals < 0) {
        await this.eval(text, frame); // `#Name(args)` used as a statement
        return next(pc + 1);
      }
      const name = text.slice(1, equals).trim();
      if (!/^[A-Za-z_][A-Za-z0-9_]*(\.[A-Za-z0-9_]+)*$/.test(name)) {
        throw new ScriptError("GSR1001", `'#${name}' is not a valid variable name.`);
      }
      this.setVar(name, await this.eval(text.slice(equals + 1), frame), frame);
      return next(pc + 1);
    }

    await this.deviceLine(text, frame);
    return next(pc + 1);
  }

  /** `SYNC [robot0] (vx, vy, vz) [AT t]`, `SYNC [robot0] #Point [AT t]` or `SYNC [robot0] OFF`. */
  private async sync(text: string, frame: Frame) {
    const named = /^SYNC\s+(robot\S*)\s+(.+)$/i.exec(text.trim());
    const plain = named ? null : /^SYNC\s+(\(.*\)(?:\s+AT\s+.+)?|#\S+(?:\s+AT\s+.+)?|OFF)\s*$/i.exec(text.trim());
    if (!named && !plain) {
      await this.deviceLine(text, frame);
      return;
    }
    // Without a robot named: the robot the program's moves go to.
    const device = named ? named[1].toLowerCase() : this.routing.route("G01");
    const full = (named ? named[2] : plain![1]).trim();
    const split = /^(.*?)\s+AT\s+(.+)$/i.exec(full);
    const arg = split ? split[1].trim() : full;
    let payload = "SYNC OFF";
    if (!/^off$/i.test(arg)) {
      let values: string[] = [];
      if (arg.startsWith("#")) {
        const point = this.getVar(arg.slice(1), frame);
        if (!point || typeof point !== "object" || point.type !== "point3") {
          throw new ScriptError("GSR1001", "SYNC requires a three-component velocity vector.");
        }
        values = [point.value.x, point.value.y, point.value.z].map((v) => formatValue(v));
      } else {
        const inner = /^\((.*)\)$/.exec(arg);
        const parts = inner ? splitArguments(inner[1]) : [];
        if (parts.length < 2 || parts.length > 3) {
          throw new ScriptError("GSR1001", "SYNC takes the belt velocity as (vx, vy, vz), or OFF.");
        }
        for (const part of parts) values.push(formatValue(await this.eval(part, frame)));
      }
      payload = `SYNC (${values.join(", ")})`;
      if (split) payload += ` AT ${toNumber(await this.eval(split[2].replace(/^\[(.*)\]$/, "$1"), frame)).toFixed(4)}`;
    }
    this.setState("waitingForDevice");
    await this.untilDone(this.host.send(device, payload));
    this.following.delete(device);
    if (payload !== "SYNC OFF") this.following.add(device);
  }

  /** A robot left following a conveyor is released when the program ends. */
  private async release() {
    for (const device of this.following) {
      try {
        await this.host.send(device, "SYNC OFF");
      } catch {
        // Stopped or gone: nothing to release.
      }
    }
    this.following.clear();
  }

  private async deviceLine(text: string, frame: Frame) {
    const { device, rest } = splitDevicePrefix(text);
    const line = await this.substitute(rest, frame);
    if (device) this.routing.select(device);
    const to = device ?? this.routing.route(line);
    // A path: the core plays its moves as one; the mock moves through them one by one.
    const path = /^PATH\s+(BEGIN|END)\b/i.exec(line.trim());
    if (this.path) {
      const open = this.path.line;
      if (path?.[1].toUpperCase() === "END") {
        const { device: target, moves } = this.path;
        this.path = null;
        if (!moves.length) throw new ScriptError("GSR1502", `The path from line ${open} has no moves.`);
        this.setState("waitingForDevice");
        for (const move of moves) await this.untilDone(this.host.send(target, move));
        return;
      }
      if (path || !/^G0*[0-3](?:\s|$)/i.test(line.trim())) {
        throw new ScriptError(
          "GSR1502",
          `Only the path's moves (G01, G02, G03) go between PATH BEGIN on line ${open} and PATH END.`,
        );
      }
      this.path.moves.push(line.trim());
      return;
    }
    if (path?.[1].toUpperCase() === "BEGIN") {
      this.path = { device: to, moves: [], line: this.line ?? 1 };
      return;
    }
    if (path) throw new ScriptError("GSR1502", "PATH END without PATH BEGIN.");
    const dwell = /^G0*4(?:\s|$)/i.test(line) ? /\bP\s*(-?\d+(?:\.\d+)?)/i.exec(line) : null;
    if (dwell && !this.options.traceMotion) {
      this.setState("waitingForTimer");
      await this.wait(Math.max(0, Number(dwell[1])));
      return;
    }
    this.setState("waitingForDevice");
    await this.untilDone(this.host.send(to, line));
  }

  /** Replace `[expression]` and `#variables` in a device line with their values. */
  private async substitute(text: string, frame: Frame): Promise<string> {
    let out = "";
    let i = 0;
    while (i < text.length) {
      const ch = text[i];
      if (ch === '"' || ch === "'") {
        const end = text.indexOf(ch, i + 1);
        const stop = end < 0 ? text.length : end + 1;
        out += text.slice(i, stop);
        i = stop;
      } else if (ch === "[") {
        const end = closing(text, i, "[", "]");
        if (end < 0) throw new ScriptError("GSR1001", "A '[' is missing its ']'.");
        out += formatValue(await this.eval(text.slice(i + 1, end), frame));
        i = end + 1;
      } else if (ch === "#") {
        const name = /^#[A-Za-z_][A-Za-z0-9_]*(?:\.(?:#[A-Za-z_][A-Za-z0-9_]*|[A-Za-z0-9_]+))*/.exec(text.slice(i));
        if (!name) throw new ScriptError("GSR1001", "A variable name is missing after '#'.");
        let end = i + name[0].length;
        if (text[end] === "(") {
          const close = closing(text, end, "(", ")");
          if (close < 0) throw new ScriptError("GSR1001", "A '(' is missing its ')'.");
          end = close + 1;
        }
        out += formatValue(await this.eval(text.slice(i, end), frame));
        i = end;
      } else {
        out += ch;
        i++;
      }
    }
    return out;
  }

  private async primitive(key: string, name: string, args: string[], frame: Frame) {
    switch (key) {
      case "assert": {
        if (truthy(await this.eval(args[0] ?? "", frame))) return;
        const message = args[1] ? formatValue(await this.eval(args[1], frame)) : "";
        throw new ScriptError("GSR1301", message ? `Check failed: ${message}` : "Check failed.");
      }
      case "delay": {
        const ms = toNumber(await this.eval(args[0] ?? "", frame));
        this.setState("waitingForTimer");
        await this.wait(Math.max(0, ms));
        return;
      }
      case "waituntil": {
        const timeout = toNumber(await this.eval(args[1] ?? "", frame));
        const poll = args[2] ? Math.max(1, toNumber(await this.eval(args[2], frame))) : 20;
        const started = Date.now();
        while (!truthy(await this.eval(args[0] ?? "", frame))) {
          if (Date.now() - started >= timeout) {
            const message = args[3] ? formatValue(await this.eval(args[3], frame)) : "";
            throw new ScriptError("GSR1302", message ? `Waited too long: ${message}` : "The condition did not become true in time.");
          }
          this.setState("waitingForCondition");
          await this.wait(poll);
        }
        return;
      }
      case "logmessage":
        this.host.output("print", this.line, formatValue(await this.eval(args[0] ?? "", frame)));
        return;
      case "send":
      case "sendgcode": {
        const device = formatValue(await this.eval(args[0] ?? "", frame));
        const command = formatValue(await this.eval(args[1] ?? "", frame));
        const timeout = args[3] ? toNumber(await this.eval(args[3], frame)) : undefined;
        this.setState("waitingForDevice");
        const reply = await this.untilDone(this.host.send(device.toLowerCase(), command, timeout));
        const target = args[2]?.trim().replace(/^#/, "");
        if (target) this.setVar(target, replyToValue(reply), frame);
        return;
      }
      case "practicefeed":
        if (!this.host.practiceFeed || args.length > 1 || (args.length && formatValue(await this.eval(args[0], frame)) !== "keep")) throw new ScriptError("GSR1402", "practiceFeed() is unavailable here.");
        this.host.practiceFeed(args.length === 1);
        return;
      case "detect": {
        const job = formatValue(await this.eval(args[0] ?? "", frame));
        const asked = args[1] ? formatValue(await this.eval(args[1], frame)) : null;
        if (!this.host.detect) throw new ScriptError("GSR1402", `${name} is not available here.`);
        this.setState("waitingForDevice");
        let detection: Detection & { time?: number; belt?: [number, number] | null };
        try {
          detection = await this.untilDone(this.host.detect(job, asked));
        } catch (e) {
          const message = (e as { message?: string })?.message;
          if (typeof message !== "string" || e instanceof ScriptError) throw e;
          // Never leave the parts of an older picture behind.
          this.host.setVar(`VisionLists.${asked ?? "Parts"}`, {
            type: "map",
            value: { Status: text("Error"), Count: num(0), Message: text(message) },
          });
          throw new ScriptError("GSR1502", `${name} failed: ${message}`);
        }
        const rows: Record<string, VarValue> = {
          Status: text("OK"),
          Count: num(detection.parts.length),
          FrameId: num(detection.frameId),
          Frame: num(detection.frameId),
          CaptureNs: num(detection.capturedMs * 1e6),
          Revision: num(1),
          TestMedia: num(1),
          Ambiguous: num(detection.unclear),
        };
        const belt = detection.belt ? point3(detection.belt) : null;
        if (detection.time !== undefined) rows.Time = moment(detection.time);
        if (belt) rows.Belt = belt;
        detection.parts.forEach((part, index) => {
          const row = detectionRow(part);
          if (row.type === "map") {
            if (detection.time !== undefined) row.value.Time = moment(detection.time);
            if (belt) row.value.Belt = belt;
          }
          rows[String(index)] = row;
        });
        this.host.setVar(`VisionLists.${asked ?? detection.list}`, { type: "map", value: rows });
        return;
      }
      case "readdetection": {
        const list = formatValue(await this.eval(args[0] ?? "", frame));
        const index = Math.round(toNumber(await this.eval(args[1] ?? "", frame)));
        const item = formatValue(await this.eval(args[2] ?? "", frame));
        const stored = this.host.getVar(`VisionLists.${list}`);
        const row = stored?.type === "map" ? stored.value[String(index)] : undefined;
        const value: Record<string, VarValue> = row?.type === "map" ? { ...row.value, Found: num(1) } : { Found: num(0) };
        value.Index = num(index);
        this.host.setVar(`VisionItems.${item}`, { type: "map", value });
        return;
      }
      case "usetool":
      case "useframe": {
        if (!this.host.useArm) throw new ScriptError("GSR1402", `${name} is not available here.`);
        const value = args[0]?.trim() ? formatValue(await this.eval(args[0], frame)) : null;
        try {
          await this.host.useArm(key === "usetool" ? "tool" : "frame", value);
        } catch (e) {
          const message = (e as { message?: string })?.message;
          if (typeof message !== "string" || e instanceof ScriptError) throw e;
          throw new ScriptError("GSR1002", `${name} failed: ${message}`);
        }
        return;
      }
      case "selectproduct": {
        if (!this.host.selectProduct) throw new ScriptError("GSR1402", `${name} is not available here.`);
        const value = await this.eval(args[0] ?? "", frame);
        const key = typeof value === "number" ? value : formatValue(value);
        try {
          await this.host.selectProduct(key);
        } catch (e) {
          const message = (e as { message?: string })?.message;
          if (typeof message !== "string" || e instanceof ScriptError) throw e;
          throw new ScriptError("GSR1002", `selectproduct failed: ${message}`);
        }
        return;
      }
      case "logpart": {
        // The core writes the part down in the run's journal; the mock only checks there is one.
        const item = formatValue(await this.eval(args[0] ?? "", frame));
        const stored = this.host.getVar(`VisionItems.${item}`);
        const found = stored?.type === "map" && stored.value.Found?.type === "number" && stored.value.Found.value === 1;
        if (!found) throw new ScriptError("GSR1001", `There is no part #VisionItems.${item}: read one with readDetection first.`);
        return;
      }
      case "waitforpart": {
        const item = formatValue(await this.eval(args[0] ?? "", frame));
        const axis = formatValue(await this.eval(args[1] ?? "", frame)).toUpperCase();
        const from = toNumber(await this.eval(args[2] ?? "", frame));
        const to = args[3] ? toNumber(await this.eval(args[3], frame)) : null;
        const stored = this.host.getVar(`VisionItems.${item}`);
        if (stored?.type !== "map") throw new ScriptError("GSR1001", `There is no part #VisionItems.${item}: read one with readDetection first.`);
        const fields = stored.value;
        const time = fields.Time?.type === "number" ? fields.Time.value : null;
        const belt = fields.Belt?.type === "point3" ? fields.Belt.value : null;
        if (time === null || !belt) throw new ScriptError("GSR1001", `#VisionItems.${item} is not on a conveyor: its vision job has no belt speed.`);
        if (axis !== "X" && axis !== "Y") throw new ScriptError("GSR1001", 'waitForPart needs the axis "X" or "Y".');
        const speed = axis === "X" ? belt.x : belt.y;
        if (Math.abs(speed) < 1e-9) throw new ScriptError("GSR1001", `The belt of #VisionItems.${item} does not move along ${axis}.`);
        const start = fields[axis]?.type === "number" ? (fields[axis] as { value: number }).value : 0;
        const at = (seconds: number) => start + speed * (seconds - time);
        const wait = (from - at(Date.now() / 1000)) / speed;
        if (wait > 120) throw new ScriptError("GSR1001", `#VisionItems.${item} would take ${Math.round(wait)} s to reach ${from}.`);
        if (wait > 0) {
          this.setState("waitingForTimer");
          await this.wait(wait * 1000);
        }
        // The part's position now goes into the item, as the core does (the mock belt has no encoder).
        const now = Date.now() / 1000;
        const missed = to !== null && (at(now) - to) * Math.sign(speed) > 0;
        const other = axis === "X" ? "Y" : "X";
        const otherSpeed = axis === "X" ? belt.y : belt.x;
        const otherStart = fields[other]?.type === "number" ? (fields[other] as { value: number }).value : 0;
        this.host.setVar(`VisionItems.${item}`, {
          type: "map",
          value: {
            ...fields,
            Missed: num(missed ? 1 : 0),
            [axis]: num(Math.round(at(now) * 1000) / 1000),
            [other]: num(Math.round((otherStart + otherSpeed * (now - time)) * 1000) / 1000),
            Time: num(Math.round(now * 1e4) / 1e4),
          },
        });
        return;
      }
      default:
        throw new ScriptError("GSR1402", `${name} works with a camera or a belt, which this browser preview does not have. It runs in the desktop app.`);
    }
  }

  private async callFunction(name: string, args: Value[]): Promise<Value> {
    const def = this.functions.get(name.toUpperCase());
    if (!def) throw new ScriptError("GSR1401", `Unknown function '#${name}'.`);
    if (this.depth >= MAX_DEPTH) throw new ScriptError("GSR1601", "Functions are nested more than 20 deep.");
    const locals = new Map<string, Value>();
    def.params.forEach((param, i) => locals.set(param, args[i] ?? 0));
    const caller = this.line;
    this.depth++;
    try {
      return await this.exec(def.start + 1, { locals, loops: new Map() });
    } finally {
      this.depth--;
      this.line = caller;
    }
  }

  // ── variables ──

  private getVar(name: string, frame: Frame): Value | undefined {
    // `Tray.#N.X`: a part that starts with `#` is the whole number that variable holds.
    const parts = name.split(".").map((part) => {
      if (!part.startsWith("#")) return part;
      const index = this.getVar(part.slice(1), frame);
      return typeof index === "number" && Number.isInteger(index) && index >= 0 ? String(index) : part.slice(1);
    });
    if (frame.locals?.has(parts[0])) {
      const local = frame.locals.get(parts[0])!;
      if (parts.length === 1) return local;
      const inner = member(toVarValue(local), parts.slice(1));
      return inner ? fromVarValue(inner) : undefined;
    }
    for (let k = parts.length; k >= 1; k--) {
      const stored = this.host.getVar(parts.slice(0, k).join("."));
      if (!stored) continue;
      if (k === parts.length) return fromVarValue(stored);
      const inner = member(stored, parts.slice(k));
      if (inner) return fromVarValue(inner);
    }
    return undefined;
  }

  private setVar(name: string, value: Value, frame: Frame) {
    if (frame.locals?.has(name)) {
      frame.locals.set(name, value);
      return;
    }
    // `#P.X = 5` on a stored point changes that coordinate.
    const dot = name.lastIndexOf(".");
    if (dot > 0 && typeof value === "number" && !this.host.getVar(name)) {
      const parent = this.host.getVar(name.slice(0, dot));
      const axis = name.slice(dot + 1).toLowerCase();
      if (parent?.type === "point3" && (axis === "x" || axis === "y" || axis === "z")) {
        this.host.setVar(name.slice(0, dot), { type: "point3", value: { ...parent.value, [axis]: value } });
        return;
      }
      if (parent?.type === "point2" && (axis === "x" || axis === "y")) {
        this.host.setVar(name.slice(0, dot), { type: "point2", value: { ...parent.value, [axis]: value } });
        return;
      }
    }
    this.host.setVar(name, toVarValue(value));
  }
}

const num = (value: number): VarValue => ({ type: "number", value: Math.round(value * 1000) / 1000 });
/** A clock moment, to the tenth of a millisecond. */
const moment = (seconds: number): VarValue => ({ type: "number", value: Math.round(seconds * 1e4) / 1e4 });
const point3 = ([x, y]: [number, number]): VarValue => ({ type: "point3", value: { x, y, z: 0 } });
const text = (value: string): VarValue => ({ type: "text", value });

/** One part of a detect list, as programs read it. */
function detectionRow(part: FoundPart): VarValue {
  return {
    type: "map",
    value: {
      Type: num(part.part),
      Label: text(part.name),
      Confidence: num(part.score),
      X: num(part.x ?? 0),
      Y: num(part.y ?? 0),
      W: num(part.widthMm ?? 0),
      L: num(part.lengthMm ?? 0),
      U: num(part.u),
      V: num(part.v),
      AngleKnown: num(part.angleRobot == null ? 0 : 1),
      Directed: num(part.angleRobot != null && part.anglePeriod === 360 ? 1 : 0),
      A: num(part.angleRobot ?? 0),
      Ignored: num(0),
      // What its checks said: a part with nothing to check passes.
      Pass: num(part.pass === false ? 0 : 1),
      Checked: num(part.pass == null ? 0 : 1),
      Failed: text((part.checks ?? []).filter((c) => c.fail).map((c) => c.name).join(", ")),
      ...(part.kind ? { Kind: text(part.kind), KindScore: num(part.kindScore ?? 0) } : {}),
      ...(part.text ? { Text: text(part.text), Code: text(part.code ?? "") } : {}),
      // A part found in a bin: the height of its top.
      ...(part.z == null ? {} : { Z: num(part.z) }),
    },
  };
}

function diagnostic(code: string, line: number, message: string): Diagnostic {
  return { code, severity: "error", line, column: 1, endColumn: null, message };
}

/** Index of the `=` of an assignment statement (not part of `==`), or -1. */
function assignmentAt(text: string): number {
  const masked = maskStringsAndComments(text);
  let depth = 0;
  for (let i = 0; i < masked.length; i++) {
    const ch = masked[i];
    if (ch === "(" || ch === "[") depth++;
    else if (ch === ")" || ch === "]") depth--;
    else if (ch === "=" && depth === 0) return masked[i + 1] === "=" ? -1 : i;
  }
  return -1;
}

function closing(text: string, open: number, left: string, right: string): number {
  let depth = 0;
  let quote = "";
  for (let i = open; i < text.length; i++) {
    const ch = text[i];
    if (quote) {
      if (ch === quote) quote = "";
    } else if (ch === '"' || ch === "'") quote = ch;
    else if (ch === left) depth++;
    else if (ch === right && --depth === 0) return i;
  }
  return -1;
}
