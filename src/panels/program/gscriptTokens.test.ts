// The editor's tokenizer: every legacy example must tokenize cleanly, and the words people
// look at (commands, variables, keywords, comments) must come out as what they are.
import { describe, expect, it } from "vitest";
import { legacyExamples } from "../../api/mock/programs/testFixtures";
import { gscriptLanguage } from "./gscriptLanguage";
import { blockEffect, statementWord, tokenizeLine, type TokenType } from "./gscriptTokens";

/** `[text, type]` pairs of a line, for readable expectations. */
function parts(line: string): [string, TokenType][] {
  return tokenizeLine(line).map((token) => [line.slice(token.from, token.to), token.type]);
}

function typeOf(line: string, word: string): TokenType | undefined {
  return parts(line).find(([text]) => text === word)?.[1];
}

describe("tokenizeLine", () => {
  it("reads a G-code line: command, axis letters, values, comment", () => {
    expect(parts("G01 X10 Y-20.5 Z[#SafeZ] F200 ; go")).toEqual([
      ["G01", "gcode"],
      ["X", "param"],
      ["10", "number"],
      ["Y", "param"],
      ["-20.5", "number"],
      ["Z", "param"],
      ["[", "bracket"],
      ["#SafeZ", "variable"],
      ["]", "bracket"],
      ["F", "param"],
      ["200", "number"],
      ["; go", "comment"],
    ]);
  });

  it("reads assignments, dotted variables and functions", () => {
    expect(parts("#Tray.X = #Tray.Column * #sin(90)")).toEqual([
      ["#Tray.X", "variable"],
      ["=", "operator"],
      ["#Tray.Column", "variable"],
      ["*", "operator"],
      ["#sin", "function"],
      ["(", "bracket"],
      ["90", "number"],
      [")", "bracket"],
    ]);
  });

  it("reads an item of a list taken by a counter as one variable", () => {
    expect(parts("#X = #Tray.#N.X")).toEqual([
      ["#X", "variable"],
      ["=", "operator"],
      ["#Tray.#N.X", "variable"],
    ]);
  });

  it("knows keywords in any case, and what follows them", () => {
    expect(parts("if #a >= 2 then jump again")).toEqual([
      ["if", "keyword"],
      ["#a", "variable"],
      [">=", "operator"],
      ["2", "number"],
      ["then", "keyword"],
      ["jump", "keyword"],
      ["again", "label"],
    ]);
    expect(typeOf("LABEL AGAIN", "AGAIN")).toBe("label");
    expect(typeOf("GOTO 100", "100")).toBe("label");
    expect(typeOf("SELECT robot1", "robot1")).toBe("device");
    expect(typeOf("FUNCTION Double(x)", "Double")).toBe("function");
    expect(typeOf("IF #a AND NOT #b", "AND")).toBe("wordOperator");
    expect(typeOf("IF #a AND NOT #b", "NOT")).toBe("wordOperator");
    expect(typeOf("FOR EACH #p IN #Parts", "EACH")).toBe("keyword");
  });

  it("tells a command call from a subprogram call", () => {
    expect(parts('M98 PlogMessage("hi")').slice(0, 2)).toEqual([
      ["M98", "keyword"],
      ["PlogMessage", "call"],
    ]);
    expect(parts("M98 P2000")).toEqual([
      ["M98", "keyword"],
      ["P2000", "label"],
    ]);
    expect(typeOf("delay(150)", "delay")).toBe("call");
    expect(typeOf("O2000", "O2000")).toBe("label");
    expect(typeOf("M99", "M99")).toBe("keyword");
  });

  it("marks device names and line numbers", () => {
    expect(parts("N10 robot0 G28")).toEqual([
      ["N10", "lineNumber"],
      ["robot0", "device"],
      ["G28", "gcode"],
    ]);
    expect(typeOf('send(conveyor0, "M311 50")', "conveyor0")).toBe("device");
  });

  it("keeps text and comments whole", () => {
    expect(parts('logMessage("a ; b (c)") ; note')).toEqual([
      ["logMessage", "call"],
      ["(", "bracket"],
      ['"a ; b (c)"', "string"],
      [")", "bracket"],
      ["; note", "comment"],
    ]);
    // Text that is not closed runs to the end of the line instead of breaking the rest.
    expect(parts('#a = "open')).toEqual([
      ["#a", "variable"],
      ["=", "operator"],
      ['"open', "string"],
    ]);
  });

  it("treats (…) after a G-code command as a remark, but not inside expressions", () => {
    expect(typeOf("G01 X10 (to the start)", "(to the start)")).toBe("comment");
    expect(parts("#p = (1, 2)").map(([, type]) => type)).not.toContain("comment");
    expect(parts("FOR #i = 0 TO (#n - 1)").map(([, type]) => type)).not.toContain("comment");
  });

  it("never throws and never overlaps, whatever is typed", () => {
    const odd = ["", "   ", "#", "#.", "[[[", ")))", '"', "G", "G01X10Y20", "N", "M98", "M98 P", "IF THEN ELSE", "; ;", "\t#a\t=\t1", "ünïcödé = 1", "#a = 1e", "..5.."];
    for (const line of odd) {
      const tokens = tokenizeLine(line);
      let end = 0;
      for (const token of tokens) {
        expect(token.from).toBeGreaterThanOrEqual(end);
        expect(token.to).toBeGreaterThan(token.from);
        expect(token.to).toBeLessThanOrEqual(line.length);
        end = token.to;
      }
    }
  });
});

describe("the legacy example programs", () => {
  const files = Object.entries(legacyExamples);

  it("are all there", () => {
    expect(files.length).toBeGreaterThan(15);
  });

  it("tokenize without gaps in what matters", () => {
    for (const [name, source] of files) {
      for (const [index, line] of source.split(/\r?\n/).entries()) {
        const tokens = tokenizeLine(line);
        let end = 0;
        for (const token of tokens) {
          expect(token.from, `${name}:${index + 1}`).toBeGreaterThanOrEqual(end);
          expect(token.to, `${name}:${index + 1}`).toBeGreaterThan(token.from);
          end = token.to;
        }
        expect(end, `${name}:${index + 1}`).toBeLessThanOrEqual(line.length);
        // Whatever is not a token is white space.
        let covered = "";
        for (const token of tokens) covered += line.slice(token.from, token.to);
        expect(covered.replace(/\s/g, ""), `${name}:${index + 1}`).toBe(line.replace(/\s/g, ""));
        // A comment line is one comment; a `#name =` line starts with a variable.
        if (/^\s*;/.test(line)) expect(tokens.map((t) => t.type), `${name}:${index + 1}`).toEqual(["comment"]);
        if (/^\s*#[A-Za-z_][\w.]*\s*=/.test(line)) expect(tokens[0].type, `${name}:${index + 1}`).toBe("variable");
        if (/^\s*[GM]\d+(\s|$)/.test(line) && !/^\s*M9[89]\b/.test(line)) expect(tokens[0].type, `${name}:${index + 1}`).toBe("gcode");
      }
    }
  });

  it("find the language's keywords where the examples use them", () => {
    const seen = new Set<string>();
    for (const [, source] of files) {
      for (const line of source.split(/\r?\n/)) {
        for (const token of tokenizeLine(line)) {
          if (token.type === "keyword") seen.add(line.slice(token.from, token.to).toUpperCase());
        }
      }
    }
    for (const keyword of ["IF", "ELIF", "ELSE", "ENDIF", "FOR", "ENDFOR", "WHILE", "ENDWHILE", "M98"]) {
      expect(seen, keyword).toContain(keyword);
    }
  });

  it("parse through the CodeMirror language", () => {
    for (const [name, source] of files) {
      const tree = gscriptLanguage.parser.parse(source);
      expect(tree.length, name).toBe(source.length);
    }
  });
});

describe("blocks", () => {
  it("knows which lines open, continue and close a block", () => {
    expect(blockEffect("IF #a > 1")).toEqual({ dedent: 0, after: 1 });
    expect(blockEffect("IF #a > 1 THEN G28")).toEqual({ dedent: 0, after: 0 });
    expect(blockEffect("IF #a > 1 THEN ; only a note")).toEqual({ dedent: 0, after: 1 });
    expect(blockEffect("ELSE")).toEqual({ dedent: 1, after: 0 });
    expect(blockEffect("  elif #b")).toEqual({ dedent: 1, after: 0 });
    expect(blockEffect("ENDIF")).toEqual({ dedent: 1, after: -1 });
    expect(blockEffect("FOR #i = 1 TO 3")).toEqual({ dedent: 0, after: 1 });
    expect(blockEffect("N20 WHILE #a")).toEqual({ dedent: 0, after: 1 });
    expect(blockEffect("G01 X1")).toEqual({ dedent: 0, after: 0 });
    expect(blockEffect("; IF in a comment")).toEqual({ dedent: 0, after: 0 });
  });

  it("finds the first word of a statement", () => {
    expect(statementWord("  N10 for #i = 1 TO 2")).toBe("FOR");
    expect(statementWord("G01 X1")).toBe("G01");
    expect(statementWord("#a = 1")).toBe("");
  });
});
