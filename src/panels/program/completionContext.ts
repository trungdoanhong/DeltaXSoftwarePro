// What the user is typing, worked out from the text of the line before the cursor, and the
// names a program defines. Pure functions: the CodeMirror glue is in completion.ts.
// OWNER: ui-program.
import { tokenizeLine } from "./gscriptTokens";

export type CompletionKind =
  /** After `#`: variables and functions. */
  | "variable"
  /** At the start of a statement: keywords, commands, device commands. */
  | "statement"
  /** After a device name (`robot0 …`): that device's commands. */
  | "deviceCommand"
  /** After `M98 P`: commands called the older way. */
  | "macro"
  /** After `JUMP`: the labels of the program. */
  | "label"
  /** After `SELECT` / `SYNC`: device names. */
  | "device"
  /** Inside a condition or expression: word operators and the words that finish a statement. */
  | "expression"
  /** Inside a comment or text, or on a G-code parameter: nothing to offer. */
  | "none";

export interface CompletionSpot {
  kind: CompletionKind;
  /** Offset in the line where the word being typed starts. */
  from: number;
  /** What was typed of it so far (without `#`, and without the `P` of `M98 P`). */
  prefix: string;
  /** First word of the statement, upper-cased ("" when the word being typed is the first). */
  statement: string;
}

const NONE: CompletionSpot = { kind: "none", from: 0, prefix: "", statement: "" };

/** `before` is the text of the line from its start to the cursor. */
export function completionSpot(before: string): CompletionSpot {
  const tokens = tokenizeLine(before);
  const last = tokens[tokens.length - 1];
  if (last && last.type === "comment") return NONE;
  if (last && last.type === "string") {
    const text = before.slice(last.from, last.to);
    const closed = text.length > 1 && text[text.length - 1] === text[0];
    // Inside the text, or right behind its closing quote: nothing to offer.
    if (!closed || last.to === before.length) return { ...NONE, from: before.length };
  }

  const variable = /#(?:[A-Za-z_][A-Za-z0-9_.]*)?$/.exec(before);
  if (variable) {
    return { kind: "variable", from: variable.index, prefix: variable[0].slice(1), statement: statementOf(tokens, before) };
  }

  const word = /[A-Za-z_][A-Za-z0-9_]*$/.exec(before);
  const from = word ? word.index : before.length;
  const typed = word ? word[0] : "";
  const head = before.slice(0, from);
  const headTokens = tokenizeLine(head);
  const statement = statementOf(headTokens, head);

  if (/(?:^|\s)M98\s+$/i.test(head)) {
    return { kind: "macro", from, prefix: typed.replace(/^P/i, ""), statement };
  }
  if (/(?:^|\s)(?:JUMP)\s+$/i.test(head)) return { kind: "label", from, prefix: typed, statement };
  if (/(?:^|\s)(?:SELECT|SYNC)\s+$/i.test(head)) return { kind: "device", from, prefix: typed, statement };
  if (/(?:^|\s)(?:LABEL|GOTO|FUNCTION|LOCAL|CASE)\s+$/i.test(head)) return { ...NONE, from };

  // Start of a statement: nothing before it, an `N10` number, or right after THEN / ELSE.
  const previous = headTokens[headTokens.length - 1];
  if (!previous || previous.type === "lineNumber") return { kind: "statement", from, prefix: typed, statement: "" };
  if (previous.type === "keyword") {
    const keyword = head.slice(previous.from, previous.to).toUpperCase();
    if (keyword === "THEN" || (keyword === "ELSE" && headTokens.length > 1)) {
      return { kind: "statement", from, prefix: typed, statement: "" };
    }
  }
  if (previous.type === "device" && headTokens.every((token) => token.type === "device" || token.type === "lineNumber")) {
    return { kind: "deviceCommand", from, prefix: typed, statement };
  }
  // On a G-code line the letters are axis words, not names.
  if (headTokens.some((token) => token.type === "gcode")) return { ...NONE, from };
  // A word glued to something else (`10abc`, `)abc`) is not a name being started.
  if (typed && from > 0 && /[A-Za-z0-9_.)\]]/.test(before[from - 1])) return { ...NONE, from };
  return { kind: "expression", from, prefix: typed, statement };
}

function statementOf(tokens: ReturnType<typeof tokenizeLine>, line: string): string {
  const first = tokens.find((token) => token.type !== "lineNumber");
  return first ? line.slice(first.from, first.to).toUpperCase() : "";
}

export interface DocumentNames {
  /** Variables the program assigns or loops over, without `#`, in order of appearance. */
  variables: string[];
  /** Names after LABEL. */
  labels: string[];
  /** Names after FUNCTION. */
  functions: string[];
}

/** The names a program defines itself (offered next to the project's variables). */
export function documentNames(source: string): DocumentNames {
  const variables = new Set<string>();
  const labels = new Set<string>();
  const functions = new Set<string>();
  for (const line of source.split("\n")) {
    if (!line.trim()) continue;
    const tokens = tokenizeLine(line);
    tokens.forEach((token, index) => {
      const text = line.slice(token.from, token.to);
      const previous = index > 0 ? tokens[index - 1] : undefined;
      const previousWord = previous ? line.slice(previous.from, previous.to).toUpperCase() : "";
      if (token.type === "variable") variables.add(text.slice(1));
      else if (token.type === "label" && previousWord === "LABEL") labels.add(text);
      else if (token.type === "function" && previousWord === "FUNCTION") functions.add(text);
    });
  }
  return { variables: [...variables], labels: [...labels], functions: [...functions] };
}

/** Spellings of a G/M word that mean the same command: G1 = G01, M3 = M03. */
export function normalizeCode(word: string): string {
  const match = /^([GMgm])(\d+)$/.exec(word);
  if (!match) return word;
  const digits = match[2].replace(/^0+(?=\d)/, "");
  return match[1].toUpperCase() + (digits.length < 2 ? `0${digits}` : digits);
}
