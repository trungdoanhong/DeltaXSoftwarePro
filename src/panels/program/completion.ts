// Autocomplete and hover help of the GScript editor, fed by the core's language reference
// and the project's variables.
// OWNER: ui-program.
import {
  snippetCompletion,
  type Completion,
  type CompletionContext,
  type CompletionResult,
  type CompletionSource,
} from "@codemirror/autocomplete";
import type { Extension } from "@codemirror/state";
import { hoverTooltip } from "@codemirror/view";
import type { ReferenceItem, VarEntry } from "../../api/types";
import { previewValue } from "../variables/values";
import { completionSpot, documentNames, normalizeCode } from "./completionContext";
import { tokenAt, tokenizeLine } from "./gscriptTokens";

/** What the editor needs to know about the world; read fresh on every request. */
export interface EditorData {
  reference: readonly ReferenceItem[];
  vars: Readonly<Record<string, VarEntry>>;
  devices: readonly { id: string; name: string }[];
  /** Localized headings and notes. */
  text: {
    keyword: string;
    command: string;
    function: string;
    deviceCommand: string;
    variable: string;
    device: string;
    label: string;
    structure: string;
    inProgram: string;
    example: string;
  };
}

/** Words that only make sense in the middle of a statement. */
const MID_LINE = new Set(["THEN", "EACH", "IN", "TO", "STEP", "AND", "OR", "XOR", "NOT", "EQ", "NE", "LT", "LE", "GT", "GE"]);

/** Offered as whole blocks instead of the bare word. */
const BLOCK_OPENERS = new Set(["IF", "FOR", "WHILE", "SWITCH", "FUNCTION"]);

/** Whole blocks, so the closing word is never forgotten. */
const BLOCKS: { label: string; keyword: string; template: string }[] = [
  { label: "IF … ENDIF", keyword: "IF", template: "IF ${1:condition}\n\t${2}\nENDIF" },
  { label: "IF … ELSE … ENDIF", keyword: "IF", template: "IF ${1:condition}\n\t${2}\nELSE\n\t${3}\nENDIF" },
  { label: "IF … THEN", keyword: "THEN", template: "IF ${1:condition} THEN ${2:statement}" },
  { label: "FOR … ENDFOR", keyword: "FOR", template: "FOR #${1:i} = ${2:1} TO ${3:10}\n\t${4}\nENDFOR" },
  { label: "FOR EACH … ENDFOR", keyword: "EACH", template: "FOR EACH #${1:item} IN #${2:list}\n\t${3}\nENDFOR" },
  { label: "WHILE … ENDWHILE", keyword: "WHILE", template: "WHILE ${1:condition}\n\t${2}\nENDWHILE" },
  {
    label: "SWITCH … ENDSWITCH",
    keyword: "SWITCH",
    template: "SWITCH ${1:value}\nCASE ${2:1}\n\t${3}\nDEFAULT\n\t${4}\nENDSWITCH",
  },
  {
    label: "FUNCTION … ENDFUNCTION",
    keyword: "FUNCTION",
    template: "FUNCTION ${1:Name}(${2:x})\n\tRETURN ${3:#x}\nENDFUNCTION",
  },
];

function docNode(kind: string, signature: string, summary: string, example: string | null, exampleLabel: string): HTMLElement {
  const root = document.createElement("div");
  root.className = "pg-doc";
  const add = (className: string, text: string) => {
    const node = document.createElement("div");
    node.className = className;
    node.textContent = text;
    root.appendChild(node);
  };
  add("pg-doc-kind", kind);
  add("pg-doc-signature", signature);
  if (summary) add("pg-doc-summary", summary);
  if (example) {
    add("pg-doc-kind pg-doc-example-label", exampleLabel);
    add("pg-doc-example", example);
  }
  return root;
}

function kindText(item: ReferenceItem, text: EditorData["text"]): string {
  if (item.category === "keyword") return text.keyword;
  if (item.category === "primitive") return text.command;
  if (item.category === "function") return text.function;
  return text.deviceCommand;
}

function info(item: ReferenceItem, data: EditorData): () => HTMLElement {
  return () => docNode(kindText(item, data.text), item.signature, item.summary, item.example, data.text.example);
}

function short(text: string, max = 56): string {
  return text.length > max ? `${text.slice(0, max - 1)}…` : text;
}

function callTemplate(prefix: string, item: ReferenceItem): string {
  const takesArguments = /\(\s*[^)\s]/.test(item.signature);
  return takesArguments ? `${prefix}${item.name}(\${1})` : `${prefix}${item.name}()`;
}

function referenceByName(data: EditorData, category: ReferenceItem["category"], name: string): ReferenceItem | undefined {
  const wanted = name.toLowerCase();
  return data.reference.find((item) => item.category === category && item.name.toLowerCase() === wanted);
}

function variableOptions(data: EditorData, source: string): Completion[] {
  const names = documentNames(source);
  const options: Completion[] = [];
  const seen = new Set<string>();
  for (const entry of Object.values(data.vars)) {
    seen.add(entry.name);
    options.push({
      label: `#${entry.name}`,
      detail: previewValue(entry.value, 32),
      type: "variable",
      section: { name: data.text.variable, rank: 0 },
    });
  }
  for (const name of names.variables) {
    if (seen.has(name)) continue;
    seen.add(name);
    options.push({ label: `#${name}`, detail: data.text.inProgram, type: "variable", section: { name: data.text.variable, rank: 0 } });
  }
  for (const name of names.functions) {
    options.push(
      snippetCompletion(`#${name}(\${1})`, {
        label: `#${name}`,
        detail: data.text.inProgram,
        type: "function",
        section: { name: data.text.function, rank: 1 },
      }),
    );
  }
  for (const item of data.reference) {
    if (item.category !== "function") continue;
    options.push(
      snippetCompletion(callTemplate("#", item), {
        label: `#${item.name}`,
        detail: short(item.summary),
        type: "function",
        info: info(item, data),
        section: { name: data.text.function, rank: 1 },
      }),
    );
  }
  return options;
}

function commandOptions(data: EditorData, prefix: string): Completion[] {
  return data.reference
    .filter((item) => item.category === "primitive")
    .map((item) =>
      snippetCompletion(callTemplate(prefix, item), {
        label: prefix + item.name,
        detail: short(item.summary),
        type: "function",
        info: info(item, data),
        section: { name: data.text.command, rank: 2 },
      }),
    );
}

function deviceCommandOptions(data: EditorData): Completion[] {
  return data.reference
    .filter((item) => item.category === "deviceCommand")
    .map((item) => ({
      label: item.name,
      detail: short(item.summary),
      type: "constant",
      info: info(item, data),
      section: { name: data.text.deviceCommand, rank: 3 },
    }));
}

function statementOptions(data: EditorData): Completion[] {
  const options: Completion[] = [];
  for (const block of BLOCKS) {
    const item = referenceByName(data, "keyword", block.keyword);
    options.push(
      snippetCompletion(block.template, {
        label: block.label,
        type: "keyword",
        info: item ? info(item, data) : undefined,
        section: { name: data.text.structure, rank: 0 },
        boost: 1,
      }),
    );
  }
  for (const item of data.reference) {
    const word = item.name.toUpperCase();
    if (item.category !== "keyword" || MID_LINE.has(word) || BLOCK_OPENERS.has(word)) continue;
    options.push({
      label: item.name,
      detail: short(item.summary),
      type: "keyword",
      info: info(item, data),
      section: { name: data.text.keyword, rank: 1 },
    });
  }
  options.push(...commandOptions(data, ""));
  options.push(...deviceCommandOptions(data));
  for (const device of data.devices) {
    options.push({
      label: device.id,
      detail: device.name === device.id ? undefined : device.name,
      apply: `${device.id} `,
      type: "namespace",
      section: { name: data.text.device, rank: 4 },
    });
  }
  return options;
}

function expressionOptions(data: EditorData, statement: string): Completion[] {
  const words = ["AND", "OR", "XOR", "NOT"];
  if (statement === "IF" || statement === "ELIF") words.push("THEN");
  if (statement === "FOR") words.push("TO", "STEP", "IN", "EACH");
  return words.map((word) => {
    const item = referenceByName(data, "keyword", word);
    return {
      label: word,
      detail: item ? short(item.summary) : undefined,
      type: "keyword",
      info: item ? info(item, data) : undefined,
      section: { name: data.text.keyword, rank: 1 },
    };
  });
}

/** The completion source. `getData` is called on every request, so it is always current. */
export function gscriptCompletions(getData: () => EditorData): CompletionSource {
  return (context: CompletionContext): CompletionResult | null => {
    const line = context.state.doc.lineAt(context.pos);
    const spot = completionSpot(line.text.slice(0, context.pos - line.from));
    if (spot.kind === "none") return null;
    const typed = context.pos - (line.from + spot.from);
    const data = getData();
    const from = line.from + spot.from;

    switch (spot.kind) {
      case "variable":
        return { from, options: variableOptions(data, context.state.doc.toString()), validFor: /^#[\w.]*$/ };
      case "macro":
        return { from, options: commandOptions(data, "P"), validFor: /^\w*$/ };
      case "label": {
        const labels = documentNames(context.state.doc.toString()).labels;
        if (labels.length === 0) return null;
        return {
          from,
          options: labels.map((label) => ({ label, type: "text", section: { name: data.text.label, rank: 0 } })),
          validFor: /^\w*$/,
        };
      }
      case "device":
        if (data.devices.length === 0) return null;
        return {
          from,
          options: data.devices.map((device) => ({
            label: device.id,
            detail: device.name === device.id ? undefined : device.name,
            type: "namespace",
            section: { name: data.text.device, rank: 0 },
          })),
          validFor: /^\w*$/,
        };
      case "deviceCommand":
        if (typed === 0 && !context.explicit) return null;
        return { from, options: deviceCommandOptions(data), validFor: /^\w*$/ };
      case "statement":
        if (typed === 0 && !context.explicit) return null;
        return { from, options: statementOptions(data), validFor: /^\w*$/ };
      case "expression":
        if (typed === 0 && !context.explicit) return null;
        return { from, options: expressionOptions(data, spot.statement), validFor: /^\w*$/ };
    }
    return null;
  };
}

/** The variable a `#Name.Part` word reads: the longest stored name it starts with. */
export function findVariable(vars: Readonly<Record<string, VarEntry>>, word: string): VarEntry | undefined {
  const parts = word.replace(/^#/, "").split(".");
  for (let length = parts.length; length > 0; length--) {
    const entry = vars[parts.slice(0, length).join(".")];
    if (entry) return entry;
  }
  return undefined;
}

/** The reference entry for the word under a column of a line, if it has one. */
export function referenceAt(data: Pick<EditorData, "reference">, line: string, column: number): ReferenceItem | undefined {
  const tokens = tokenizeLine(line);
  const token = tokenAt(tokens, column);
  if (!token) return undefined;
  const word = line.slice(token.from, token.to);
  const find = (category: ReferenceItem["category"], name: string) =>
    data.reference.find((item) => item.category === category && item.name.toLowerCase() === name.toLowerCase());
  switch (token.type) {
    case "keyword":
    case "wordOperator":
      return find("keyword", word);
    case "gcode":
      return find("deviceCommand", normalizeCode(word)) ?? find("deviceCommand", word);
    case "call":
      return (
        find("primitive", word) ??
        find("primitive", word.replace(/_/g, "")) ??
        find("primitive", word.replace(/^P/i, "")) ??
        find("deviceCommand", word)
      );
    case "function":
      return word.startsWith("#") ? find("function", word.slice(1)) : undefined;
    case "text":
      return find("deviceCommand", word) ?? find("primitive", word);
    default:
      return undefined;
  }
}

/** Hover help: what a word does, or what a variable holds right now. */
export function gscriptHover(getData: () => EditorData): Extension {
  return hoverTooltip(
    (view, pos) => {
      const line = view.state.doc.lineAt(pos);
      const column = pos - line.from;
      const token = tokenAt(tokenizeLine(line.text), column);
      if (!token) return null;
      const data = getData();
      const range = { pos: line.from + token.from, end: line.from + token.to, above: true };
      if (token.type === "variable") {
        const word = line.text.slice(token.from, token.to);
        const entry = findVariable(data.vars, word);
        if (!entry) return null;
        return {
          ...range,
          create: () => ({
            dom: docNode(data.text.variable, `#${entry.name} = ${previewValue(entry.value, 120)}`, "", null, data.text.example),
          }),
        };
      }
      const item = referenceAt(data, line.text, column);
      if (!item) return null;
      return {
        ...range,
        create: () => ({
          dom: docNode(kindText(item, data.text), item.signature, item.summary, item.example, data.text.example),
        }),
      };
    },
    { hoverTime: 350 },
  );
}
