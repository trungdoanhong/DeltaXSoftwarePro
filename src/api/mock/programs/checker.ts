// A light GScript checker for the browser mock. It follows the legacy analyzer's rules and
// diagnostic numbers for structure (delimiters, blocks, labels, calls) so the editor can be
// developed against realistic problems; the real analyzer lives in the Rust core.
// OWNER: ui-program.
import type { Diagnostic, Severity, ValidateResult } from "../../types";
import { KEYWORDS, TEXT_COMMANDS, WORD_OPERATORS, findPrimitive } from "./reference";
import {
  DEVICE_PREFIX,
  conditionOf,
  editDistance,
  firstWord,
  inlineStatement,
  parseCall,
  splitStatement,
  stripComment,
} from "./syntax";

type BlockType = "IF" | "FOR" | "WHILE" | "SWITCH" | "FUNCTION";

interface Block {
  type: BlockType;
  line: number;
  column: number;
  /** ELSE (IF) or DEFAULT (SWITCH) already seen. */
  elseSeen: boolean;
}

interface Reference {
  kind: "label" | "line" | "subprogram";
  target: string;
  line: number;
  column: number;
  length: number;
}

const CLOSER: Record<BlockType, string> = {
  IF: "ENDIF",
  FOR: "ENDFOR",
  WHILE: "ENDWHILE",
  SWITCH: "ENDSWITCH",
  FUNCTION: "ENDFUNCTION",
};

/** Words people coming from other languages type, with what GScript calls them. */
const MISTAKES: Record<string, string> = {
  ELSEIF: "ELIF",
  ELSIF: "ELIF",
  ELSIE: "ELSE",
  END: "ENDIF, ENDFOR, ENDWHILE, ENDSWITCH or ENDFUNCTION",
  ENDLOOP: "ENDFOR or ENDWHILE",
  WEND: "ENDWHILE",
  NEXT: "ENDFOR",
  FI: "ENDIF",
  ENDFUNC: "ENDFUNCTION",
  FUNC: "FUNCTION",
  DEF: "FUNCTION",
  LOOP: "WHILE … ENDWHILE",
  REPEAT: "WHILE … ENDWHILE",
  DO: "WHILE … ENDWHILE",
  ENDCASE: "ENDSWITCH",
  ENDSELECT: "ENDSWITCH",
  PRINT: 'logMessage("…")',
  ECHO: 'logMessage("…")',
  SLEEP: "delay(milliseconds)",
  WAIT: "delay(milliseconds)",
  LET: "#name = value",
  VAR: "#name = value",
  SET: "#name = value",
};

const KEYWORD_SET = new Set<string>(KEYWORDS);
const MID_LINE_ONLY = new Set(["THEN", "TO", "STEP", "IN", "EACH", ...WORD_OPERATORS]);
const TEXT_COMMAND_SET = new Set(TEXT_COMMANDS.map((c) => c.toUpperCase()));

function nearestKeyword(word: string): string | null {
  if (word.length < 4) return null;
  let best: string | null = null;
  let bestDistance = 3;
  for (const keyword of KEYWORDS) {
    if (keyword.length < 4) continue;
    const distance = editDistance(word, keyword, 2);
    if (distance < bestDistance) {
      best = keyword;
      bestDistance = distance;
    }
  }
  return best;
}

/** Index of the first `=` that assigns (not `==`, `!=`, `<=`, `>=`), outside brackets. */
function assignmentIndex(statement: string): number {
  let depth = 0;
  let quote = "";
  for (let i = 0; i < statement.length; i++) {
    const ch = statement[i];
    if (quote) {
      if (ch === quote) quote = "";
    } else if (ch === '"' || ch === "'") quote = ch;
    else if (ch === "(" || ch === "[") depth++;
    else if (ch === ")" || ch === "]") depth--;
    else if (ch === "=" && depth === 0) {
      const before = statement[i - 1];
      if (statement[i + 1] === "=" || before === "=" || before === "!" || before === "<" || before === ">") continue;
      return i;
    }
  }
  return -1;
}

export function validateGScript(source: string): ValidateResult {
  const lines = source.replace(/\r\n?/g, "\n").split("\n");
  const diagnostics: Diagnostic[] = [];
  const add = (
    severity: Severity,
    code: string,
    line: number,
    column: number,
    endColumn: number | null,
    message: string,
  ) => diagnostics.push({ code, severity, line, column, endColumn, message });

  // ── pass 1: names that may be used before they are defined ──
  const functions = new Map<string, number>();
  const labels = new Map<string, number>();
  const numbered = new Map<number, number>();
  const subprograms = new Map<string, number>();
  const statements = lines.map(splitStatement);
  statements.forEach((s, index) => {
    if (!s.text) return;
    const fn = /^FUNCTION\s+([A-Za-z_][A-Za-z0-9_]*)/i.exec(s.text);
    if (fn && !functions.has(fn[1].toUpperCase())) functions.set(fn[1].toUpperCase(), index + 1);
    const label = /^LABEL\s+([A-Za-z_][A-Za-z0-9_]*)/i.exec(s.text);
    if (label && !labels.has(label[1].toUpperCase())) labels.set(label[1].toUpperCase(), index + 1);
    if (s.number !== null && !numbered.has(s.number)) numbered.set(s.number, index + 1);
    const sub = /^O(\d+)\b/i.exec(s.text);
    if (sub && !subprograms.has(sub[1])) subprograms.set(sub[1], index + 1);
  });

  // ── pass 2: line by line ──
  const blocks: Block[] = [];
  const references: Reference[] = [];
  const seenLabels = new Set<string>();
  const seenFunctions = new Set<string>();
  const seenNumbers = new Set<number>();
  const seenSubprograms = new Set<string>();
  let previousNumber = -1;
  let executable = 0;

  const insideLoop = () => {
    for (let i = blocks.length - 1; i >= 0; i--) {
      if (blocks[i].type === "FUNCTION") return false;
      if (blocks[i].type === "FOR" || blocks[i].type === "WHILE") return true;
    }
    return false;
  };
  const top = () => blocks[blocks.length - 1] as Block | undefined;

  for (let index = 0; index < lines.length; index++) {
    const line = index + 1;
    const { number, text: statement, offset } = statements[index];
    if (!statement) continue;
    executable++;
    const column = offset + 1;
    const word = firstWord(statement);
    const wordEnd = column + (word.length || statement.length);
    const error = (code: string, message: string) => add("error", code, line, column, wordEnd, message);

    if (number !== null) {
      const first = lines[index].length - lines[index].trimStart().length + 1;
      if (seenNumbers.has(number)) {
        add("error", "GS1101", line, first, column - 1, `Duplicate program line N${number}. N${number} was already used on line ${numbered.get(number)}.`);
      }
      seenNumbers.add(number);
      if (previousNumber >= 0 && number <= previousNumber) {
        add("warning", "GS2101", line, first, column - 1, "Program line numbers are not increasing. Use increasing N numbers to keep GOTO behavior predictable.");
      }
      previousNumber = number;
    }

    checkDelimiters(stripComment(lines[index]), line, add);

    // structure keywords
    switch (word) {
      case "IF":
        if (!conditionOf(statement)) error("GS1201", "IF has no condition. Use IF condition, or IF condition THEN statement.");
        if (!inlineStatement(statement)) blocks.push({ type: "IF", line, column, elseSeen: false });
        break;
      case "ELIF":
      case "ELSE": {
        const block = top();
        if (!block || block.type !== "IF") error("GS1202", `${word} is not inside an IF block.`);
        else if (word === "ELIF" && !conditionOf(statement)) error("GS1206", "ELIF has no condition.");
        else if (word === "ELSE") {
          if (block.elseSeen) error("GS1203", "An IF block can contain only one ELSE.");
          block.elseSeen = true;
        } else if (block.elseSeen) error("GS1204", "ELIF cannot appear after ELSE.");
        break;
      }
      case "ENDIF":
        if (top()?.type !== "IF") error("GS1205", "ENDIF has no matching IF.");
        else blocks.pop();
        break;
      case "FOR":
        if (!/\bTO\b/i.test(statement) && !/\bEACH\b.*\bIN\b/i.test(statement)) {
          error("GS1301", "FOR syntax is incomplete. Use FOR #i = start TO end STEP step, or FOR EACH #item IN #list.");
        }
        blocks.push({ type: "FOR", line, column, elseSeen: false });
        break;
      case "ENDFOR":
        if (top()?.type !== "FOR") error("GS1302", "ENDFOR has no matching FOR.");
        else blocks.pop();
        break;
      case "WHILE":
        if (!conditionOf(statement)) error("GS1310", "WHILE has no condition.");
        blocks.push({ type: "WHILE", line, column, elseSeen: false });
        break;
      case "ENDWHILE":
        if (top()?.type !== "WHILE") error("GS1311", "ENDWHILE has no matching WHILE.");
        else blocks.pop();
        break;
      case "SWITCH":
        if (!/^SWITCH\s+\S/i.test(statement)) error("GS1320", "SWITCH requires a value.");
        blocks.push({ type: "SWITCH", line, column, elseSeen: false });
        break;
      case "CASE": {
        const block = top();
        if (!block || block.type !== "SWITCH") error("GS1321", "CASE is not inside a SWITCH block.");
        else if (!/^CASE\s+[^:\s]/i.test(statement)) error("GS1322", "CASE requires a value.");
        else if (block.elseSeen) error("GS1323", "CASE cannot appear after DEFAULT.");
        break;
      }
      case "DEFAULT": {
        const block = top();
        if (!block || block.type !== "SWITCH") error("GS1324", "DEFAULT is not inside a SWITCH block.");
        else if (block.elseSeen) error("GS1325", "A SWITCH block can contain only one DEFAULT.");
        else block.elseSeen = true;
        break;
      }
      case "ENDSWITCH":
        if (top()?.type !== "SWITCH") error("GS1326", "ENDSWITCH has no matching SWITCH.");
        else blocks.pop();
        break;
      case "FUNCTION": {
        const name = /^FUNCTION\s+([A-Za-z_][A-Za-z0-9_]*)/i.exec(statement)?.[1].toUpperCase();
        if (!name) error("GS1401", "FUNCTION requires a valid name.");
        else if (seenFunctions.has(name)) error("GS1402", `Duplicate function '${name}'. First declared on line ${functions.get(name)}.`);
        else seenFunctions.add(name);
        if (blocks.some((b) => b.type === "FUNCTION")) error("GS1403", "Nested FUNCTION definitions are not supported.");
        blocks.push({ type: "FUNCTION", line, column, elseSeen: false });
        break;
      }
      case "ENDFUNCTION":
        if (top()?.type !== "FUNCTION") error("GS1404", "ENDFUNCTION has no matching FUNCTION.");
        else blocks.pop();
        break;
      case "LABEL": {
        const name = /^LABEL\s+([A-Za-z_][A-Za-z0-9_]*)\s*$/i.exec(statement)?.[1].toUpperCase();
        if (!name) error("GS1501", "LABEL requires a valid name.");
        else if (seenLabels.has(name)) error("GS1502", `Duplicate label '${name}'.`);
        else seenLabels.add(name);
        break;
      }
      case "LOCAL":
        if (!blocks.some((b) => b.type === "FUNCTION")) error("GS1410", "LOCAL can only be declared inside FUNCTION.");
        if (!/^LOCAL\s+#[A-Za-z_][A-Za-z0-9_]*(?:\s*=.*)?$/i.test(statement)) {
          error("GS1411", "LOCAL requires a simple variable name. Use LOCAL #name or LOCAL #name = expression.");
        }
        break;
      default: {
        const sub = /^O(\d+)$/i.exec(word);
        if (sub) {
          if (seenSubprograms.has(sub[1])) error("GS1701", `Duplicate subprogram O${sub[1]}.`);
          seenSubprograms.add(sub[1]);
          if (!hasFinalReturn(statements.map((s) => s.text), index)) {
            error("GS1704", "Subprogram definition has no final top-level M99.");
          }
        }
      }
    }

    // the executable part: the statement itself, or what follows IF … THEN / ELSE
    let effective = statement;
    let effectiveColumn = column;
    for (;;) {
      let inline = inlineStatement(effective);
      if (!inline && firstWord(effective) === "ELSE") inline = effective.slice(4).trim();
      if (!inline) break;
      effectiveColumn += effective.length - inline.length;
      effective = inline;
    }
    const eWord = firstWord(effective);
    const eEnd = effectiveColumn + (eWord.length || effective.length);
    const eError = (code: string, message: string) => add("error", code, line, effectiveColumn, eEnd, message);

    if (eWord === "JUMP") {
      const match = /^JUMP\s+([A-Za-z_][A-Za-z0-9_]*)/i.exec(effective);
      if (!match) eError("GS1503", "JUMP requires a label name.");
      else {
        references.push({
          kind: "label",
          target: match[1].toUpperCase(),
          line,
          column: effectiveColumn + match[0].length - match[1].length,
          length: match[1].length,
        });
      }
    } else if (eWord === "GOTO") {
      const match = /^GOTO\s+(\d+)\b/i.exec(effective);
      if (!match) eError("GS1601", "GOTO requires a numeric N target.");
      else {
        references.push({
          kind: "line",
          target: match[1],
          line,
          column: effectiveColumn + match[0].length - match[1].length,
          length: match[1].length,
        });
      }
    } else if (eWord === "BREAK" || eWord === "CONTINUE") {
      if (!insideLoop()) eError("GS1312", `${eWord} can only be used inside FOR or WHILE.`);
    } else if (eWord === "SELECT") {
      if (!DEVICE_PREFIX.test(effective.split(/\s+/)[1] ?? "")) eError("GS1801", "SELECT requires a concrete device such as robot0.");
    }

    const call = parseCall(effective, (key) => findPrimitive(key) !== undefined);
    if (call) {
      const spec = findPrimitive(call.key);
      if (call.macro && !spec) {
        if (!subprograms.has(call.name.replace(/^O/i, ""))) {
          references.push({ kind: "subprogram", target: call.name, line, column: effectiveColumn, length: effective.length });
        }
      } else if (!call.macro && !call.complete) {
        eError("GS1921", `Malformed call to ${call.name}. Use ${call.name}(arguments).`);
      } else if (spec) {
        const bare = !call.parenthesized && spec.min === 0;
        const empty = call.args.some((a) => a === "");
        if (!bare && (call.args.length < spec.min || call.args.length > spec.max || empty)) {
          const expected = spec.min === spec.max ? `${spec.min}` : `${spec.min} to ${spec.max}`;
          eError(spec.code, `${spec.name} expects ${expected} argument${spec.max === 1 ? "" : "s"}; found ${call.args.length}. Use ${spec.signature}.`);
        } else if (!spec.available) {
          add("warning", "GS2920", line, effectiveColumn, eEnd, `${spec.name} works with a camera or a belt, which this browser preview does not have: it runs in the desktop app. Here the program will stop at this line.`);
        }
      } else if (!functions.has(call.name.toUpperCase()) && !subprograms.has(call.name.replace(/^O/i, ""))) {
        const guess = suggestCall(call.key);
        // An error, as in the core: such a program does not start.
        eError("GS1922", `Unknown function or subprogram '${call.name}'.${guess ? ` Did you mean ${guess}?` : ""}`);
      }
    } else if (eWord === "M98") {
      eError("GS1703", "M98 requires a command or subprogram. Use M98 PlogMessage(\"…\") or M98 P2000.");
    }

    if (effective.startsWith("#")) {
      const equals = assignmentIndex(effective);
      if (equals < 0) {
        if (!/^#[A-Za-z_][A-Za-z0-9_.]*\s*\(/.test(effective)) {
          add("error", "GS1902", line, effectiveColumn, effectiveColumn + effective.length, "A line that starts with a variable must give it a value: #name = value.");
        }
      } else if (!effective.slice(equals + 1).trim()) {
        add("error", "GS1901", line, effectiveColumn + equals, effectiveColumn + equals + 1, "Variable assignment has no value.");
      }
    }

    // words that are neither language nor an obvious device line
    if (eWord && !call && !effective.startsWith("#")) {
      if (/^(ROBOT|CONVEYOR|ENCODER|SLIDER|DEVICE)/.test(eWord) && !DEVICE_PREFIX.test(eWord) && /\s/.test(effective)) {
        eError("GS1802", `Invalid device target '${effective.slice(0, eWord.length)}'. Use a numbered device such as robot0 or encoder1.`);
      } else if (MID_LINE_ONLY.has(eWord)) {
        eError("GS1006", `${eWord} cannot start a line.`);
      } else if (!isKnownStart(eWord, effective)) {
        const written = effective.slice(0, eWord.length);
        const fix = MISTAKES[eWord] ?? nearestKeyword(eWord);
        if (fix || eWord.startsWith("END")) {
          eError("GS1005", `Unknown keyword '${written}'.${fix ? ` Did you mean ${fix}?` : ""}`);
        } else {
          add("warning", "GS2002", line, effectiveColumn, eEnd, `'${written}' is not a GScript word. The line will be sent to the device as it is.`);
        }
      }
    }
  }

  for (const block of blocks.reverse()) {
    add("error", "GS1004", block.line, block.column, block.column + block.type.length, `${block.type} block is not closed. Add ${CLOSER[block.type]} for the block opened here.`);
  }
  for (const ref of references) {
    const end = ref.column + ref.length;
    if (ref.kind === "label" && !labels.has(ref.target)) {
      add("error", "GS1504", ref.line, ref.column, end, `Undefined label '${ref.target}'.`);
    } else if (ref.kind === "line" && !numbered.has(Number(ref.target))) {
      add("error", "GS1602", ref.line, ref.column, end, `GOTO target N${ref.target} does not exist.`);
    } else if (ref.kind === "subprogram") {
      add("error", "GS1702", ref.line, ref.column, end, `Undefined M98 command or subprogram '${ref.target}'. Check the name or add a matching O subprogram.`);
    }
  }
  if (executable === 0 && source.trim() !== "") {
    add("warning", "GS2001", 1, 1, null, "The program contains no executable lines.");
  }

  const rank: Record<Severity, number> = { error: 0, warning: 1, info: 2 };
  diagnostics.sort((a, b) => a.line - b.line || a.column - b.column || rank[a.severity] - rank[b.severity]);
  return { ok: !diagnostics.some((d) => d.severity === "error"), diagnostics };
}

function isKnownStart(word: string, statement: string): boolean {
  if (KEYWORD_SET.has(word)) return true;
  if (/^[A-Z]\d+$/.test(word)) return true; // G01, M03, O2000, T1…
  if (DEVICE_PREFIX.test(word)) return true;
  if (TEXT_COMMAND_SET.has(word)) return true;
  if (findPrimitive(word)) return true; // legacy bare form: `pauseCamera`
  // Text commands with a value: `Emergency:Stop`, `FEEDBACK:done`.
  return statement[word.length] === ":";
}

function suggestCall(key: string): string | null {
  for (const name of ["send", "sendGcode", "assert", "waitUntil", "delay", "logMessage"]) {
    if (editDistance(key, name.toLowerCase(), 2) <= 2) return name;
  }
  return null;
}

/** A subprogram needs an unconditional M99 before the next `O` definition. */
function hasFinalReturn(statements: string[], definition: number): boolean {
  let depth = 0;
  for (let i = definition + 1; i < statements.length; i++) {
    const word = firstWord(statements[i]);
    if (/^O\d+$/.test(word)) return false;
    if (word === "M99" && depth === 0) return true;
    if ((word === "IF" && !inlineStatement(statements[i])) || ["FOR", "WHILE", "SWITCH", "FUNCTION"].includes(word)) depth++;
    else if (["ENDIF", "ENDFOR", "ENDWHILE", "ENDSWITCH", "ENDFUNCTION"].includes(word) && depth > 0) depth--;
  }
  return false;
}

function checkDelimiters(
  code: string,
  line: number,
  add: (severity: Severity, code: string, line: number, column: number, endColumn: number | null, message: string) => void,
) {
  const stack: { ch: string; column: number }[] = [];
  let quote = "";
  for (let i = 0; i < code.length; i++) {
    const ch = code[i];
    if (quote) {
      if (ch === quote) quote = "";
      continue;
    }
    if (ch === '"' || ch === "'") {
      quote = ch;
    } else if (ch === "(" || ch === "[") {
      stack.push({ ch, column: i + 1 });
    } else if (ch === ")" || ch === "]") {
      const expected = ch === ")" ? "(" : "[";
      const open = stack[stack.length - 1];
      if (!open || open.ch !== expected) {
        add("error", "GS1002", line, i + 1, i + 2, `Unmatched closing '${ch}'. Check the parentheses and square brackets on this line.`);
        return;
      }
      stack.pop();
    }
  }
  if (quote) {
    add("error", "GS1003", line, Math.max(1, code.lastIndexOf(quote) + 1), code.length + 1, "Unterminated text. Close the quoted text before the end of the line.");
  }
  const open = stack[stack.length - 1];
  if (open) {
    const closer = open.ch === "(" ? ")" : "]";
    add("error", "GS1001", line, open.column, open.column + 1, `Unclosed '${open.ch}'. Add the matching '${closer}'.`);
  }
}
