// Look of the GScript editor. Every color is a design token (a CSS variable), so the one
// theme follows the app's light and dark modes without being rebuilt.
// OWNER: ui-program.
import { HighlightStyle, syntaxHighlighting } from "@codemirror/language";
import type { Extension } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { tags } from "@lezer/highlight";
import { gscriptTags } from "./gscriptLanguage";

const highlight = HighlightStyle.define([
  { tag: tags.lineComment, color: "var(--text-3)", fontStyle: "italic" },
  { tag: tags.string, color: "var(--success)" },
  { tag: tags.variableName, color: "var(--teal)" },
  { tag: tags.function(tags.variableName), color: "var(--warning)" },
  { tag: tags.controlKeyword, color: "var(--purple)", fontWeight: "600" },
  { tag: tags.operatorKeyword, color: "var(--purple)" },
  { tag: gscriptTags.gcode, color: "var(--accent)", fontWeight: "600" },
  { tag: gscriptTags.param, color: "var(--text-2)", fontWeight: "600" },
  { tag: gscriptTags.call, color: "var(--warning)" },
  { tag: gscriptTags.device, color: "var(--pink)", fontWeight: "600" },
  { tag: tags.labelName, color: "var(--pink)" },
  { tag: gscriptTags.lineNumber, color: "var(--text-3)" },
  { tag: tags.operator, color: "var(--text-2)" },
  { tag: tags.bracket, color: "var(--text-2)" },
]);

const theme = EditorView.theme({
  // Only the editor itself fills its panel: CodeMirror also gives these classes to the
  // tooltip box it keeps in <body>, which at 100% made the whole window scroll.
  "&.cm-editor": { height: "100%" },
  "&": {
    color: "var(--text)",
    backgroundColor: "var(--bg)",
    fontSize: "var(--font-size-log, 13px)",
  },
  "&.cm-focused": { outline: "none" },
  ".cm-scroller": {
    fontFamily: "var(--font-mono)",
    lineHeight: "1.55",
    overflow: "auto",
  },
  ".cm-content": {
    padding: "6px 0",
    caretColor: "var(--text)",
    userSelect: "text",
  },
  ".cm-line": { padding: "0 10px 0 6px" },
  ".cm-placeholder": { color: "var(--text-3)", fontStyle: "italic" },
  ".cm-cursor, .cm-dropCursor": { borderLeftColor: "var(--text)", borderLeftWidth: "1.5px" },
  "&.cm-focused > .cm-scroller > .cm-selectionLayer .cm-selectionBackground, .cm-selectionBackground, .cm-content ::selection":
    { backgroundColor: "var(--accent-bg)" },
  ".cm-selectionMatch": { backgroundColor: "var(--bg-selected)" },
  ".cm-activeLine": { backgroundColor: "var(--bg-hover)" },

  // gutters
  ".cm-gutters": {
    backgroundColor: "var(--bg)",
    color: "var(--text-3)",
    border: "none",
    borderRight: "1px solid var(--border)",
    userSelect: "none",
  },
  ".cm-lineNumbers .cm-gutterElement": { padding: "0 8px 0 6px", minWidth: "30px", cursor: "default" },
  ".cm-activeLineGutter": { backgroundColor: "var(--bg-hover)", color: "var(--text)" },
  ".cm-gutter-lint": { width: "14px" },
  ".cm-gutter-lint .cm-gutterElement": { padding: "0", display: "flex", alignItems: "center", justifyContent: "center" },
  ".cm-lint-marker": { content: "normal", width: "8px", height: "8px", borderRadius: "50%", cursor: "default" },
  ".cm-lint-marker-error": { content: "normal", backgroundColor: "var(--danger)" },
  ".cm-lint-marker-warning": { content: "normal", backgroundColor: "var(--warning)", borderRadius: "2px" },
  ".cm-lint-marker-info": { content: "normal", backgroundColor: "var(--accent)" },

  // brackets
  "&.cm-focused .cm-matchingBracket": { backgroundColor: "var(--accent-bg)", outline: "1px solid var(--border-strong)" },
  "&.cm-focused .cm-nonmatchingBracket": { backgroundColor: "var(--danger-bg)" },

  // the line the program is on, and the line it failed on
  ".cm-line.pg-run-line": { backgroundColor: "var(--accent-bg)", boxShadow: "inset 3px 0 0 var(--accent)" },
  ".cm-line.pg-fail-line": { backgroundColor: "var(--danger-bg)", boxShadow: "inset 3px 0 0 var(--danger)" },
  ".cm-gutterElement.pg-run-gutter": { color: "var(--accent)", fontWeight: "700", backgroundColor: "var(--accent-bg)" },
  ".cm-gutterElement.pg-fail-gutter": { color: "var(--danger)", fontWeight: "700", backgroundColor: "var(--danger-bg)" },

  // diagnostics
  ".cm-lintRange": { backgroundImage: "none", paddingBottom: "0" },
  ".cm-lintRange-error": {
    backgroundImage: "none",
    textDecoration: "underline wavy var(--danger)",
    textDecorationSkipInk: "none",
    textUnderlineOffset: "3px",
  },
  ".cm-lintRange-warning": {
    backgroundImage: "none",
    textDecoration: "underline wavy var(--warning)",
    textDecorationSkipInk: "none",
    textUnderlineOffset: "3px",
  },
  ".cm-lintRange-info": {
    backgroundImage: "none",
    textDecoration: "underline dotted var(--accent)",
    textUnderlineOffset: "3px",
  },
  ".cm-lintRange-active": { backgroundColor: "var(--bg-selected)" },
  ".cm-lintPoint:after": { borderBottomColor: "var(--danger)" },
  ".cm-lintPoint-warning:after": { borderBottomColor: "var(--warning)" },
  ".cm-diagnostic": {
    padding: "6px 10px",
    marginLeft: "0",
    fontFamily: "var(--font-ui)",
    fontSize: "var(--font-size-sm)",
    lineHeight: "1.45",
    userSelect: "text",
  },
  ".cm-diagnostic-error": { borderLeft: "3px solid var(--danger)" },
  ".cm-diagnostic-warning": { borderLeft: "3px solid var(--warning)" },
  ".cm-diagnostic-info": { borderLeft: "3px solid var(--accent)" },
  ".cm-diagnosticSource": {
    fontFamily: "var(--font-mono)",
    fontSize: "var(--font-size-xs)",
    color: "var(--text-3)",
    opacity: "1",
    marginTop: "2px",
  },

  // popups
  ".cm-tooltip": {
    backgroundColor: "var(--bg-elev)",
    color: "var(--text)",
    border: "1px solid var(--border-strong)",
    borderRadius: "var(--radius)",
    boxShadow: "var(--shadow)",
  },
  ".cm-tooltip.cm-tooltip-autocomplete > ul": {
    borderRadius: "var(--radius)",
    fontFamily: "var(--font-mono)",
    fontSize: "var(--font-size-sm)",
    maxHeight: "14em",
    minWidth: "220px",
    maxWidth: "min(460px, 92vw)",
  },
  ".cm-tooltip.cm-tooltip-autocomplete > ul > li": { padding: "3px 8px", lineHeight: "1.5" },
  ".cm-tooltip-autocomplete ul li[aria-selected]": { background: "var(--accent-bg)", color: "var(--text)" },
  ".cm-tooltip-autocomplete-disabled ul li[aria-selected]": { background: "var(--bg-selected)" },
  ".cm-tooltip.cm-tooltip-autocomplete > ul > completion-section": {
    borderBottom: "1px solid var(--border)",
    padding: "3px 8px",
    fontFamily: "var(--font-ui)",
    fontSize: "var(--font-size-xs)",
    color: "var(--text-3)",
    opacity: "1",
  },
  ".cm-completionMatchedText": { textDecoration: "none", fontWeight: "700", color: "var(--accent)" },
  ".cm-completionDetail": {
    fontFamily: "var(--font-ui)",
    fontStyle: "normal",
    color: "var(--text-3)",
    marginLeft: "1em",
  },
  ".cm-completionIcon": { display: "none" },
  ".cm-tooltip.cm-completionInfo": {
    padding: "8px 10px",
    maxWidth: "min(340px, 80vw)",
    whiteSpace: "normal",
    fontFamily: "var(--font-ui)",
    fontSize: "var(--font-size-sm)",
    lineHeight: "1.45",
  },
  ".cm-snippetField": { backgroundColor: "var(--bg-selected)" },
  ".cm-snippetFieldPosition": { borderLeftColor: "var(--text-3)" },
  ".pg-doc": {
    padding: "8px 10px",
    maxWidth: "min(380px, 86vw)",
    fontFamily: "var(--font-ui)",
    fontSize: "var(--font-size-sm)",
    lineHeight: "1.45",
    userSelect: "text",
  },
  ".cm-completionInfo .pg-doc": { padding: "0", maxWidth: "none" },
  ".pg-doc-signature": {
    fontFamily: "var(--font-mono)",
    color: "var(--text)",
    whiteSpace: "pre-wrap",
    wordBreak: "break-word",
  },
  ".pg-doc-summary": { color: "var(--text-2)", marginTop: "4px" },
  ".pg-doc-example": {
    fontFamily: "var(--font-mono)",
    color: "var(--text-2)",
    backgroundColor: "var(--bg-hover)",
    borderRadius: "4px",
    padding: "4px 6px",
    marginTop: "6px",
    whiteSpace: "pre-wrap",
    wordBreak: "break-word",
  },
  ".pg-doc-kind": { color: "var(--text-3)", fontSize: "var(--font-size-xs)", marginBottom: "2px" },

  // search panel
  ".cm-panels": { backgroundColor: "var(--bg-sunken)", color: "var(--text)" },
  ".cm-panels.cm-panels-top": { borderBottom: "1px solid var(--border)" },
  ".cm-panels.cm-panels-bottom": { borderTop: "1px solid var(--border)" },
  ".cm-panel.cm-search": {
    padding: "6px 28px 6px 8px",
    display: "flex",
    flexWrap: "wrap",
    alignItems: "center",
    gap: "4px 6px",
    fontFamily: "var(--font-ui)",
    fontSize: "var(--font-size-sm)",
  },
  ".cm-panel.cm-search br": { display: "none" },
  ".cm-panel.cm-search label": { display: "inline-flex", alignItems: "center", gap: "3px", color: "var(--text-2)", fontSize: "inherit" },
  ".cm-panel.cm-search [name=close]": { color: "var(--text-2)", fontSize: "16px", top: "4px", right: "6px", cursor: "pointer" },
  ".cm-textfield": {
    backgroundColor: "var(--bg)",
    color: "var(--text)",
    border: "1px solid var(--border-strong)",
    borderRadius: "var(--radius)",
    padding: "2px 6px",
    margin: "0",
    fontSize: "inherit",
    width: "150px",
    maxWidth: "100%",
  },
  ".cm-button": {
    backgroundImage: "none",
    backgroundColor: "var(--bg)",
    color: "var(--text)",
    border: "1px solid var(--border-strong)",
    borderRadius: "var(--radius)",
    padding: "2px 8px",
    margin: "0",
    fontSize: "inherit",
  },
  ".cm-button:hover": { backgroundColor: "var(--bg-hover)" },
  ".cm-button:active": { backgroundImage: "none", backgroundColor: "var(--bg-selected)" },
  ".cm-searchMatch": { backgroundColor: "var(--warning-bg)", outline: "1px solid var(--border-strong)" },
  ".cm-searchMatch.cm-searchMatch-selected": { backgroundColor: "var(--accent-bg)", outline: "1px solid var(--accent)" },
});

export const editorLook: Extension = [theme, syntaxHighlighting(highlight)];
