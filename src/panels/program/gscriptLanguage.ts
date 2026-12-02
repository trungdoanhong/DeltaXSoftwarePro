// CodeMirror language for GScript: a StreamLanguage around the pure line tokenizer, with
// block-aware indentation and `;` as the comment mark.
// OWNER: ui-program.
import { StreamLanguage, type StreamParser } from "@codemirror/language";
import { Tag, tags } from "@lezer/highlight";
import { blockEffect, tokenizeLine, type Token, type TokenType } from "./gscriptTokens";

/** Tags of our own, for the parts of the language that have no standard highlight tag. */
export const gscriptTags = {
  /** G and M words sent to a device: G01, M03. */
  gcode: Tag.define(),
  /** Axis and parameter letters: X, Y, Z, F, S, P. */
  param: Tag.define(),
  /** A command called by name: delay(…), logMessage(…). */
  call: Tag.define(),
  /** A device a line is sent to: robot0, conveyor1. */
  device: Tag.define(),
  /** The `N10` in front of a numbered line. */
  lineNumber: Tag.define(),
};

const STYLE: Record<TokenType, string | null> = {
  comment: "gsComment",
  string: "gsString",
  number: "gsNumber",
  variable: "gsVariable",
  function: "gsFunction",
  keyword: "gsKeyword",
  wordOperator: "gsWordOperator",
  gcode: "gsGcode",
  param: "gsParam",
  call: "gsCall",
  device: "gsDevice",
  label: "gsLabel",
  lineNumber: "gsLineNumber",
  operator: "gsOperator",
  bracket: "gsBracket",
  text: null,
};

interface LineState {
  /** Tokens of the line being read. */
  tokens: readonly Token[];
  index: number;
  /** Open blocks (IF, FOR, WHILE, SWITCH, FUNCTION) before the next line. */
  depth: number;
}

const parser: StreamParser<LineState> = {
  name: "gscript",
  startState: () => ({ tokens: [], index: 0, depth: 0 }),
  copyState: (state) => ({ tokens: state.tokens, index: state.index, depth: state.depth }),
  token(stream, state) {
    if (stream.sol()) {
      state.tokens = tokenizeLine(stream.string);
      state.index = 0;
      state.depth = Math.max(0, state.depth + blockEffect(stream.string).after);
    }
    while (state.index < state.tokens.length && state.tokens[state.index].to <= stream.pos) state.index++;
    const token = state.tokens[state.index];
    if (!token) {
      stream.skipToEnd();
      return null;
    }
    if (stream.pos < token.from) {
      stream.pos = token.from;
      return null;
    }
    stream.pos = token.to;
    state.index++;
    return STYLE[token.type];
  },
  indent(state, textAfter, context) {
    return Math.max(0, state.depth - blockEffect(textAfter).dedent) * context.unit;
  },
  languageData: {
    commentTokens: { line: ";" },
    closeBrackets: { brackets: ["(", "[", '"'] },
    indentOnInput: /^\s*(?:END[A-Za-z]*|ELSE|ELIF|CASE|DEFAULT)$/i,
  },
  tokenTable: {
    gsComment: tags.lineComment,
    gsString: tags.string,
    gsNumber: tags.number,
    gsVariable: tags.variableName,
    gsFunction: tags.function(tags.variableName),
    gsKeyword: tags.controlKeyword,
    gsWordOperator: tags.operatorKeyword,
    gsGcode: gscriptTags.gcode,
    gsParam: gscriptTags.param,
    gsCall: gscriptTags.call,
    gsDevice: gscriptTags.device,
    gsLabel: tags.labelName,
    gsLineNumber: gscriptTags.lineNumber,
    gsOperator: tags.operator,
    gsBracket: tags.bracket,
  },
};

export const gscriptLanguage = StreamLanguage.define(parser);
