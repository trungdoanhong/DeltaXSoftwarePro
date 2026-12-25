// GScript tokenizer for the editor: pure functions over one line of text (the language has
// no multi-line constructs), so it can be unit-tested without CodeMirror. The CodeMirror
// adapter is in gscriptLanguage.ts.
// OWNER: ui-program.

export type TokenType =
  | "comment"
  | "string"
  | "number"
  | "variable"
  | "function"
  | "keyword"
  | "wordOperator"
  | "gcode"
  | "param"
  | "call"
  | "device"
  | "label"
  | "lineNumber"
  | "operator"
  | "bracket"
  | "text";

export interface Token {
  /** 0-based offsets in the line; `to` is exclusive. */
  from: number;
  to: number;
  type: TokenType;
}

/** Keywords of the language (the legacy analyzer's list, without M98 / M99). */
export const KEYWORDS: ReadonlySet<string> = new Set([
  "IF", "THEN", "ELIF", "ELSE", "ENDIF",
  "FOR", "EACH", "IN", "TO", "STEP", "ENDFOR",
  "WHILE", "ENDWHILE", "BREAK", "CONTINUE",
  "SWITCH", "CASE", "DEFAULT", "ENDSWITCH",
  "FUNCTION", "ENDFUNCTION", "RETURN", "LOCAL",
  "LABEL", "JUMP", "GOTO", "SELECT", "SYNC", "PATH",
]);

export const WORD_OPERATORS: ReadonlySet<string> = new Set([
  "AND", "OR", "XOR", "NOT", "EQ", "NE", "LT", "LE", "GT", "GE",
]);

export const BLOCK_OPENERS = new Set(["IF", "FOR", "WHILE", "SWITCH", "FUNCTION"]);
const BLOCK_CLOSERS = new Set(["ENDIF", "ENDFOR", "ENDWHILE", "ENDSWITCH", "ENDFUNCTION"]);
const BLOCK_MIDDLES = new Set(["ELIF", "ELSE", "CASE", "DEFAULT"]);

const DEVICE_WORD = /^(?:robot|conveyor|encoder|slider|device)\d+$/i;
const WORD = /^[A-Za-z_][A-Za-z0-9_]*/;
const NUMBER = /^(?:\d+(?:\.\d*)?|\.\d+)(?:[eE][+-]?\d+)?/;
/** A name; after a dot a part may be a variable of its own (`#Tray.#N.X`). */
const VARIABLE = /^#[A-Za-z_][A-Za-z0-9_]*(?:\.(?:#[A-Za-z_][A-Za-z0-9_]*|[A-Za-z0-9_]+))*/;
const OPERATOR = /^(?:==|!=|<=|>=|&&|\|\||[-+*/%<>=!,:])/;
/** A G-code parameter: one letter, then a value, an expression, a variable or nothing. */
const PARAM = /^([A-Za-z])(?=[-+.\d[#]|\s|$)/;

/** What the next plain word means. */
type Expect = "statement" | "label" | "lineRef" | "device" | "functionName" | "macro" | null;

export function tokenizeLine(line: string): Token[] {
  const tokens: Token[] = [];
  const push = (from: number, to: number, type: TokenType) => {
    if (to > from) tokens.push({ from, to, type });
  };
  let i = 0;
  let expect: Expect = "statement";
  /** After a G/M word: single letters are parameters, `( … )` is a comment. */
  let gcodeLine = false;
  let depth = 0;

  while (i < line.length) {
    const ch = line[i];
    const rest = line.slice(i);
    if (ch === " " || ch === "\t") {
      i++;
      continue;
    }
    if (ch === ";") {
      push(i, line.length, "comment");
      break;
    }
    if (ch === '"' || ch === "'") {
      const end = line.indexOf(ch, i + 1);
      const to = end < 0 ? line.length : end + 1;
      push(i, to, "string");
      i = to;
      expect = null;
      continue;
    }
    if (ch === "#") {
      const match = VARIABLE.exec(rest);
      if (match) {
        const to = i + match[0].length;
        push(i, to, /^\s*\(/.test(line.slice(to)) ? "function" : "variable");
        i = to;
        expect = null;
        continue;
      }
      push(i, i + 1, "operator");
      i++;
      continue;
    }
    if (ch === "(" && gcodeLine && depth === 0 && (i === 0 || /\s/.test(line[i - 1]))) {
      // Classic G-code remark: `G01 X10 (move to the start)`.
      const end = line.indexOf(")", i + 1);
      if (end > 0) {
        push(i, end + 1, "comment");
        i = end + 1;
        continue;
      }
    }
    if (ch === "(" || ch === "[") {
      depth++;
      push(i, i + 1, "bracket");
      i++;
      continue;
    }
    if (ch === ")" || ch === "]") {
      depth = Math.max(0, depth - 1);
      push(i, i + 1, "bracket");
      i++;
      continue;
    }

    const number = NUMBER.exec(rest);
    if (number) {
      push(i, i + number[0].length, expect === "lineRef" ? "label" : "number");
      i += number[0].length;
      expect = null;
      continue;
    }

    if (gcodeLine && depth === 0) {
      const param = PARAM.exec(rest);
      if (param && (i === 0 || /\s/.test(line[i - 1]))) {
        push(i, i + 1, "param");
        i++;
        // A sign belongs to the value: X-10.
        const signed = /^[-+](?=[\d.])/.exec(line.slice(i));
        const value = NUMBER.exec(line.slice(i + (signed ? 1 : 0)));
        if (value) {
          const to = i + (signed ? 1 : 0) + value[0].length;
          push(i, to, "number");
          i = to;
        }
        continue;
      }
    }

    const word = WORD.exec(rest);
    if (word) {
      const text = word[0];
      const upper = text.toUpperCase();
      const to = i + text.length;
      const called = /^\s*\(/.test(line.slice(to));
      let type: TokenType = "text";
      let next: Expect = null;

      if (expect === "macro") {
        // `M98 Psend(…)` calls a command, `M98 P2000` a subprogram.
        type = /^P?\d+$/i.test(text) ? "label" : "call";
      } else if (expect === "label") {
        type = "label";
      } else if (expect === "device") {
        type = "device";
      } else if (expect === "functionName") {
        type = "function";
      } else if (expect === "statement" && /^N\d+$/i.test(text)) {
        type = "lineNumber";
        next = "statement";
      } else if (expect === "statement" && /^M9[89]$/i.test(text)) {
        type = "keyword";
        next = upper === "M98" ? "macro" : null;
      } else if (expect === "statement" && /^[GM]\d+$/i.test(text)) {
        type = "gcode";
        gcodeLine = true;
      } else if (expect === "statement" && /^O\d+$/i.test(text)) {
        type = "label";
      } else if (DEVICE_WORD.test(text)) {
        type = "device";
        // A device word in front of a command keeps the statement open: `robot0 G01 X10`.
        if (expect === "statement") next = "statement";
      } else if (KEYWORDS.has(upper)) {
        type = "keyword";
        if (upper === "THEN" || upper === "ELSE") next = "statement";
        else if (upper === "LABEL" || upper === "JUMP") next = "label";
        else if (upper === "GOTO") next = "lineRef";
        else if (upper === "SELECT" || upper === "SYNC") next = "device";
        else if (upper === "FUNCTION") next = "functionName";
      } else if (WORD_OPERATORS.has(upper)) {
        type = "wordOperator";
      } else if (upper === "TRUE" || upper === "FALSE") {
        type = "number";
      } else if (called) {
        type = "call";
      }
      push(i, to, type);
      i = to;
      expect = next;
      continue;
    }

    const operator = OPERATOR.exec(rest);
    if (operator) {
      push(i, i + operator[0].length, "operator");
      i += operator[0].length;
      // Stay in "line number" mode across the sign of nothing; any operator ends a statement head.
      expect = null;
      continue;
    }
    push(i, i + 1, "text");
    i++;
  }
  return tokens;
}

/** The token that covers a column (0-based), if any. */
export function tokenAt(tokens: readonly Token[], column: number): Token | undefined {
  return tokens.find((token) => column >= token.from && column < token.to);
}

export interface BlockEffect {
  /** Indent levels this line itself moves out (0 or 1): closers and ELSE / CASE lines. */
  dedent: number;
  /** Change of the indent level for the lines after it. */
  after: number;
}

/** First word of the statement on a line, upper-cased, skipping an `N` line number. */
export function statementWord(line: string): string {
  const match = /^\s*(?:N\d+\s+)?([A-Za-z_][A-Za-z0-9_]*)/i.exec(line);
  return match ? match[1].toUpperCase() : "";
}

/** How a line changes block indentation. `IF … THEN statement` on one line opens nothing. */
export function blockEffect(line: string): BlockEffect {
  const tokens = tokenizeLine(line);
  const first = tokens.find((token) => token.type !== "lineNumber");
  if (!first || first.type !== "keyword") return { dedent: 0, after: 0 };
  const word = line.slice(first.from, first.to).toUpperCase();
  if (BLOCK_CLOSERS.has(word)) return { dedent: 1, after: -1 };
  if (BLOCK_MIDDLES.has(word)) return { dedent: 1, after: 0 };
  if (!BLOCK_OPENERS.has(word)) return { dedent: 0, after: 0 };
  if (word === "IF") {
    const then = tokens.find((token) => token.type === "keyword" && line.slice(token.from, token.to).toUpperCase() === "THEN");
    const tail = then ? tokens.some((token) => token.from >= then.to && token.type !== "comment") : false;
    if (tail) return { dedent: 0, after: 0 };
  }
  return { dedent: 0, after: 1 };
}
