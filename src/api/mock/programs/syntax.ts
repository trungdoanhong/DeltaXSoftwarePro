// Lexical helpers shared by the mock checker and the toy runner. They follow the legacy
// language rules: `;` starts a comment, quotes protect text, `N<number>` may prefix a line.
// OWNER: ui-program.

/** Text before the `;` comment (quotes protect a `;`). */
export function stripComment(line: string): string {
  let quote = "";
  for (let i = 0; i < line.length; i++) {
    const ch = line[i];
    if (quote) {
      if (ch === quote) quote = "";
    } else if (ch === '"' || ch === "'") {
      quote = ch;
    } else if (ch === ";") {
      return line.slice(0, i);
    }
  }
  return line;
}

/** Same length as the input; quoted text (quotes included) and comments become spaces. */
export function maskStringsAndComments(line: string): string {
  let out = "";
  let quote = "";
  let comment = false;
  for (let i = 0; i < line.length; i++) {
    const ch = line[i];
    if (comment) {
      out += " ";
    } else if (quote) {
      out += " ";
      if (ch === quote) quote = "";
    } else if (ch === '"' || ch === "'") {
      quote = ch;
      out += " ";
    } else if (ch === ";") {
      comment = true;
      out += " ";
    } else {
      out += ch;
    }
  }
  return out;
}

export interface NumberedStatement {
  /** The `N` number, or null. */
  number: number | null;
  /** The statement without comment, line number and surrounding spaces. */
  text: string;
  /** 0-based offset of `text` in the original line. */
  offset: number;
}

const LINE_NUMBER = /^N(\d+)\b\s*/i;

export function splitStatement(line: string): NumberedStatement {
  const code = stripComment(line);
  const lead = code.length - code.trimStart().length;
  let text = code.trim();
  let offset = lead;
  let number: number | null = null;
  const match = LINE_NUMBER.exec(text);
  if (match) {
    number = Number(match[1]);
    offset += match[0].length;
    text = text.slice(match[0].length);
  }
  return { number, text, offset };
}

/** First word of a statement, upper-cased ("IF", "G01", "ROBOT0", "ASSERT"). */
export function firstWord(statement: string): string {
  const match = /^[A-Za-z_][A-Za-z0-9_]*/.exec(statement);
  return match ? match[0].toUpperCase() : "";
}

/** Index just after a top-level `THEN` word, or -1. */
export function thenEnd(statement: string): number {
  const masked = maskStringsAndComments(statement);
  const match = /\bTHEN\b/i.exec(masked);
  return match ? match.index + match[0].length : -1;
}

/** The statement after `IF … THEN` (inline form), or "" for a block IF. */
export function inlineStatement(statement: string): string {
  if (firstWord(statement) !== "IF") return "";
  const end = thenEnd(statement);
  return end < 0 ? "" : statement.slice(end).trim();
}

/** The condition text of `IF cond [THEN …]`, `ELIF cond [THEN]`, `WHILE cond`. */
export function conditionOf(statement: string): string {
  const word = /^[A-Za-z]+/.exec(statement)?.[0] ?? "";
  const rest = statement.slice(word.length);
  const masked = maskStringsAndComments(rest);
  const then = /\bTHEN\b/i.exec(masked);
  return (then ? rest.slice(0, then.index) : rest).trim();
}

/** Split call arguments at top-level commas (quotes, parentheses and brackets nest). */
export function splitArguments(text: string): string[] {
  if (!text.trim()) return [];
  const masked = maskStringsAndComments(text);
  const result: string[] = [];
  let depth = 0;
  let start = 0;
  for (let i = 0; i < masked.length; i++) {
    const ch = masked[i];
    if (ch === "(" || ch === "[") depth++;
    else if (ch === ")" || ch === "]") depth--;
    else if (ch === "," && depth === 0) {
      result.push(text.slice(start, i).trim());
      start = i + 1;
    }
  }
  result.push(text.slice(start).trim());
  return result;
}

export interface Call {
  /** Name as written, without the `M98 P` form's `P`. */
  name: string;
  /** Lower-case, underscores removed: the lookup key. */
  key: string;
  args: string[];
  /** `M98 P…` form (false: `name(…)`). */
  macro: boolean;
  /** Has a parenthesised argument list. */
  parenthesized: boolean;
  /** The closing parenthesis ends the statement. */
  complete: boolean;
}

const RESERVED_CALL =
  /^(?:[GMO]\d+|IF|ELIF|ELSE|ENDIF|WHILE|ENDWHILE|FOR|ENDFOR|SWITCH|CASE|DEFAULT|ENDSWITCH|FUNCTION|ENDFUNCTION|RETURN|LOCAL|LABEL|JUMP|GOTO|SELECT|SYNC|BREAK|CONTINUE)$/i;

function argumentList(statement: string, open: number): { args: string[]; complete: boolean } {
  const masked = maskStringsAndComments(statement);
  let depth = 1;
  for (let i = open + 1; i < masked.length; i++) {
    if (masked[i] === "(") depth++;
    else if (masked[i] === ")" && --depth === 0) {
      return {
        args: splitArguments(statement.slice(open + 1, i)),
        complete: statement.slice(i + 1).trim() === "",
      };
    }
  }
  return { args: splitArguments(statement.slice(open + 1)), complete: false };
}

const callKey = (name: string) => name.replace(/_/g, "").toLowerCase();

/**
 * Parse `M98 Pname(args)`, `M98 Pname`, `M98 P2000` or `name(args)`. Null when neither.
 * `isKnown` tells whether a key is a built-in as written, so `M98 pauseCamera` keeps its
 * leading "p" while `M98 PpauseCamera` and `M98 Psend` lose the `P`.
 */
export function parseCall(statement: string, isKnown: (key: string) => boolean = () => false): Call | null {
  const macro = /^M98\s+([A-Za-z0-9_]+)\s*/i.exec(statement);
  if (macro) {
    let name = macro[1];
    if (!isKnown(callKey(name)) && /^P/i.test(name) && name.length > 1) name = name.slice(1);
    const parenthesized = statement[macro[0].length] === "(";
    const list = parenthesized ? argumentList(statement, macro[0].length) : { args: [], complete: true };
    return {
      name,
      key: callKey(name),
      args: list.args,
      macro: true,
      parenthesized,
      complete: list.complete,
    };
  }
  const direct = /^([A-Za-z_][A-Za-z0-9_]*)\s*\(/.exec(statement);
  if (!direct || RESERVED_CALL.test(direct[1])) return null;
  const list = argumentList(statement, direct[0].length - 1);
  return {
    name: direct[1],
    key: callKey(direct[1]),
    args: list.args,
    macro: false,
    parenthesized: true,
    complete: list.complete,
  };
}

import { DEVICE_WORD } from "../../gscriptRoute";
export const DEVICE_PREFIX = DEVICE_WORD;

/** Split `robot0 G01 X10` into the device word and the rest. */
export function splitDevicePrefix(statement: string): { device: string | null; rest: string } {
  const match = /^([A-Za-z]+\d+)\s+(.*)$/.exec(statement);
  if (match && DEVICE_PREFIX.test(match[1])) return { device: match[1].toLowerCase(), rest: match[2].trim() };
  return { device: null, rest: statement };
}

/** Normalise `G1`, `g01`, `G001` to `G01`; other words are returned upper-cased. */
export function normalizeCode(word: string): string {
  const match = /^([GMgm])0*(\d+)$/.exec(word);
  if (!match) return word.toUpperCase();
  return match[1].toUpperCase() + match[2].padStart(2, "0");
}

/** Levenshtein distance, capped: returns `limit + 1` as soon as it is exceeded. */
export function editDistance(a: string, b: string, limit = 2): number {
  if (Math.abs(a.length - b.length) > limit) return limit + 1;
  let previous = Array.from({ length: b.length + 1 }, (_, i) => i);
  for (let i = 1; i <= a.length; i++) {
    const current = [i];
    let best = i;
    for (let j = 1; j <= b.length; j++) {
      const cost = a[i - 1] === b[j - 1] ? 0 : 1;
      const value = Math.min(previous[j] + 1, current[j - 1] + 1, previous[j - 1] + cost);
      current.push(value);
      if (value < best) best = value;
    }
    if (best > limit) return limit + 1;
    previous = current;
  }
  return previous[b.length];
}
