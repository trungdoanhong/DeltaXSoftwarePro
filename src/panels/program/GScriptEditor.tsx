// The GScript editor: one CodeMirror view bound to a DocSession. The session owns the text
// (autosave, conflicts, checking); this component shows it, feeds edits back, and draws the
// diagnostics, the running line and the failing line.
// OWNER: ui-program.
import { autocompletion, closeBrackets, closeBracketsKeymap, completionKeymap } from "@codemirror/autocomplete";
import { diagnosticText } from "../../i18n/diagnosticsVi";
import { defaultKeymap, history, historyField, historyKeymap, indentWithTab } from "@codemirror/commands";
import { bracketMatching, indentOnInput, indentUnit } from "@codemirror/language";
import { lintGutter, lintKeymap, setDiagnostics, type Diagnostic as CmDiagnostic } from "@codemirror/lint";
import { highlightSelectionMatches, openSearchPanel, search, searchKeymap } from "@codemirror/search";
import {
  Annotation,
  Compartment,
  EditorSelection,
  EditorState,
  RangeSet,
  StateEffect,
  StateField,
  Transaction,
  type Extension,
  type Text,
} from "@codemirror/state";
import {
  Decoration,
  EditorView,
  GutterMarker,
  drawSelection,
  dropCursor,
  gutterLineClass,
  highlightActiveLine,
  highlightActiveLineGutter,
  highlightSpecialChars,
  keymap,
  lineNumbers,
  placeholder,
  tooltips,
  type DecorationSet,
} from "@codemirror/view";
import { useEffect, useImperativeHandle, useRef, type Ref } from "react";
import type { Diagnostic } from "../../api/types";
import { gscriptCompletions, gscriptHover, type EditorData } from "./completion";
import type { DocSession } from "./docSession";
import { editorLook } from "./editorTheme";
import { gscriptLanguage } from "./gscriptLanguage";

export interface EditorHandle {
  focus(): void;
  /** Put the cursor on a line (1-based) and column (1-based) and show it. */
  jumpTo(line: number, column?: number): void;
  /** Go to the line the program failed on, wherever edits have moved it since. */
  jumpToFailure(): void;
  /** Insert text at the cursor (or replace the selection). */
  insert(text: string): void;
  /**
   * Put a whole line below the cursor's line (or on it when it is blank), leave the cursor
   * after it so the next one goes below, and keep focus where it is.
   */
  insertLine(line: string): void;
  openSearch(): void;
}

export interface EditorText {
  /** Shown in an empty program. */
  placeholder: string;
  /** Accessible name of the text area. */
  label: string;
  /** Translations of CodeMirror's own words (search panel, …). */
  phrases: Record<string, string>;
}

interface Props {
  session: DocSession;
  /** Lock the text (while the program runs or loads). */
  readOnly: boolean;
  /** Line the program is on now (1-based). */
  runLine: number | null;
  /** Line the program failed on (1-based). */
  failLine: number | null;
  getData: () => EditorData;
  text: EditorText;
  /** Right-click on a line number. */
  onLineMenu?: (line: number, x: number, y: number) => void;
  ref?: Ref<EditorHandle>;
}

// ── running line / failing line ──

interface Marks {
  run: number | null;
  fail: number | null;
  lines: DecorationSet;
  gutter: RangeSet<GutterMarker>;
}

const setMarks = StateEffect.define<{ run: number | null; fail: number | null }>();

class ClassMarker extends GutterMarker {
  constructor(readonly elementClass: string) {
    super();
  }
}

const runDecoration = Decoration.line({ class: "pg-run-line" });
const failDecoration = Decoration.line({ class: "pg-fail-line" });
const runMarker = new ClassMarker("pg-run-gutter");
const failMarker = new ClassMarker("pg-fail-gutter");

function lineStart(doc: Text, line: number | null): number | null {
  if (line == null || line < 1 || line > doc.lines) return null;
  return doc.line(line).from;
}

function buildMarks(doc: Text, run: number | null, fail: number | null): Marks {
  const runPos = lineStart(doc, run);
  // The running line wins when both are on the same line.
  const failPos = fail === run ? null : lineStart(doc, fail);
  const spots: { pos: number; decoration: Decoration; marker: GutterMarker }[] = [];
  if (runPos != null) spots.push({ pos: runPos, decoration: runDecoration, marker: runMarker });
  if (failPos != null) spots.push({ pos: failPos, decoration: failDecoration, marker: failMarker });
  spots.sort((a, b) => a.pos - b.pos);
  return {
    run,
    fail,
    lines: Decoration.set(spots.map((spot) => spot.decoration.range(spot.pos))),
    gutter: RangeSet.of(spots.map((spot) => spot.marker.range(spot.pos))),
  };
}

const marksField = StateField.define<Marks>({
  create: (state) => buildMarks(state.doc, null, null),
  update(value, tr) {
    let next = value;
    if (tr.docChanged && (value.run != null || value.fail != null)) {
      // Keep the marks on their lines while the text around them changes.
      const follow = (line: number | null) => {
        const pos = lineStart(tr.startState.doc, line);
        return pos == null ? null : tr.state.doc.lineAt(tr.changes.mapPos(pos, 1)).number;
      };
      next = buildMarks(tr.state.doc, follow(value.run), follow(value.fail));
    }
    for (const effect of tr.effects) {
      if (effect.is(setMarks)) next = buildMarks(tr.state.doc, effect.value.run, effect.value.fail);
    }
    return next;
  },
  provide: (field) => [
    EditorView.decorations.from(field, (marks) => marks.lines),
    gutterLineClass.from(field, (marks) => marks.gutter),
  ],
});

// ── text that did not come from the keyboard ──

/** Marks a change that came from the session (load, reload), not from typing. */
const fromSession = Annotation.define<boolean>();

function replaceText(view: EditorView, text: string) {
  const current = view.state.doc.toString();
  if (current === text) return;
  // Replace only the part that differs, so the cursor and the scroll position survive.
  let start = 0;
  const limit = Math.min(current.length, text.length);
  while (start < limit && current.charCodeAt(start) === text.charCodeAt(start)) start++;
  let endCurrent = current.length;
  let endText = text.length;
  while (endCurrent > start && endText > start && current.charCodeAt(endCurrent - 1) === text.charCodeAt(endText - 1)) {
    endCurrent--;
    endText--;
  }
  view.dispatch({
    changes: { from: start, to: endCurrent, insert: text.slice(start, endText) },
    annotations: [fromSession.of(true), Transaction.addToHistory.of(false)],
  });
}

function toCmDiagnostics(doc: Text, diagnostics: readonly Diagnostic[]): CmDiagnostic[] {
  const out: CmDiagnostic[] = [];
  for (const diagnostic of diagnostics) {
    const line = doc.line(Math.min(Math.max(diagnostic.line, 1), doc.lines));
    let from = line.from + Math.min(Math.max(diagnostic.column - 1, 0), line.length);
    let to = diagnostic.endColumn == null ? line.to : line.from + Math.min(Math.max(diagnostic.endColumn - 1, 0), line.length);
    if (to <= from) {
      // No usable range: underline the whole statement on that line.
      const indent = line.text.length - line.text.trimStart().length;
      from = line.from + indent;
      to = line.from + line.text.trimEnd().length;
      if (to < from) to = from;
    }
    out.push({ from, to, severity: diagnostic.severity, message: diagnosticText(diagnostic), source: diagnostic.code });
  }
  return out.sort((a, b) => a.from - b.from || a.to - b.to);
}

// ── remembered editor states (undo history, cursor, scroll) per open program ──

interface Remembered {
  json: unknown;
  scrollTop: number;
}

const remembered = new WeakMap<DocSession, Remembered>();
let nextEditor = 1;

export function GScriptEditor({ session, readOnly, runLine, failLine, getData, text, onLineMenu, ref }: Props) {
  const host = useRef<HTMLDivElement>(null);
  const viewRef = useRef<EditorView | null>(null);
  const lock = useRef(new Compartment()).current;
  const words = useRef(new Compartment()).current;
  // Latest props for the long-lived CodeMirror callbacks.
  const live = useRef({ getData, onLineMenu, readOnly, text });
  live.current = { getData, onLineMenu, readOnly, text };

  useImperativeHandle(
    ref,
    () => ({
      focus: () => viewRef.current?.focus(),
      jumpTo(line, column = 1) {
        const view = viewRef.current;
        if (!view) return;
        const target = view.state.doc.line(Math.min(Math.max(line, 1), view.state.doc.lines));
        const pos = target.from + Math.min(Math.max(column - 1, 0), target.length);
        view.dispatch({
          selection: EditorSelection.cursor(pos),
          effects: EditorView.scrollIntoView(pos, { y: "center" }),
        });
        view.focus();
      },
      jumpToFailure() {
        const view = viewRef.current;
        const line = view?.state.field(marksField).fail;
        if (line != null) this.jumpTo(line);
      },
      insert(snippet) {
        const view = viewRef.current;
        if (!view) return;
        view.dispatch(view.state.replaceSelection(snippet), { scrollIntoView: true, userEvent: "input" });
        view.focus();
      },
      insertLine(text) {
        const view = viewRef.current;
        if (!view) return;
        const current = view.state.doc.lineAt(view.state.selection.main.head);
        const blank = current.text.trim() === "";
        const from = blank ? current.from : current.to;
        const insert = blank ? text : `\n${text}`;
        view.dispatch({
          changes: { from, to: current.to, insert },
          selection: { anchor: from + insert.length },
          scrollIntoView: true,
          userEvent: "input",
        });
      },
      openSearch() {
        const view = viewRef.current;
        if (view) openSearchPanel(view);
      },
    }),
    [],
  );

  // One view per session: created when the program is opened, kept until it is closed.
  useEffect(() => {
    const parent = host.current;
    if (!parent) return;
    const origin = `editor-${nextEditor++}`;
    let seenVersion = -1;
    let shown: readonly Diagnostic[] | null = null;

    const lockExtension = (locked: boolean): Extension => EditorState.readOnly.of(locked);
    const wordsExtension = (value: EditorText): Extension => [
      placeholder(value.placeholder),
      EditorState.phrases.of(value.phrases),
      EditorView.contentAttributes.of({ "aria-label": value.label }),
    ];

    const extensions: Extension[] = [
      lineNumbers({
        domEventHandlers: {
          contextmenu(view, line, event) {
            const handler = live.current.onLineMenu;
            if (!handler) return false;
            const mouse = event as MouseEvent;
            mouse.preventDefault();
            handler(view.state.doc.lineAt(line.from).number, mouse.clientX, mouse.clientY);
            return true;
          },
        },
      }),
      lintGutter(),
      highlightActiveLineGutter(),
      highlightSpecialChars(),
      history(),
      drawSelection(),
      dropCursor(),
      indentOnInput(),
      bracketMatching(),
      closeBrackets(),
      autocompletion({
        override: [gscriptCompletions(() => live.current.getData())],
        icons: false,
        maxRenderedOptions: 80,
      }),
      highlightActiveLine(),
      highlightSelectionMatches(),
      search({ top: true }),
      indentUnit.of("    "),
      EditorState.tabSize.of(4),
      keymap.of([
        ...closeBracketsKeymap,
        ...defaultKeymap,
        ...searchKeymap,
        ...historyKeymap,
        ...completionKeymap,
        ...lintKeymap,
        indentWithTab,
      ]),
      gscriptLanguage,
      editorLook,
      marksField,
      gscriptHover(() => live.current.getData()),
      tooltips({ parent: document.body }),
      EditorView.contentAttributes.of({ spellcheck: "false", autocapitalize: "off", autocorrect: "off" }),
      lock.of(lockExtension(live.current.readOnly)),
      words.of(wordsExtension(live.current.text)),
      EditorView.updateListener.of((update) => {
        if (update.docChanged && !update.transactions.some((tr) => tr.annotation(fromSession))) {
          session.edit(update.state.doc.toString(), origin);
          seenVersion = session.getSnapshot().sourceVersion;
        }
        if (update.focusChanged && !update.view.hasFocus) void session.flush();
      }),
    ];

    const snapshot = session.getSnapshot();
    const memory = remembered.get(session);
    let state: EditorState | null = null;
    if (memory) {
      try {
        const restored = EditorState.fromJSON(memory.json, { extensions }, { history: historyField });
        if (restored.doc.toString() === snapshot.source) state = restored;
      } catch {
        state = null;
      }
    }
    state ??= EditorState.create({ doc: snapshot.source, extensions });
    seenVersion = snapshot.sourceVersion;

    const view = new EditorView({ state, parent });
    viewRef.current = view;
    if (memory && state.doc.toString() === snapshot.source) {
      requestAnimationFrame(() => {
        if (viewRef.current === view) view.scrollDOM.scrollTop = memory.scrollTop;
      });
    }

    const sync = () => {
      const now = session.getSnapshot();
      if (now.sourceVersion !== seenVersion) {
        seenVersion = now.sourceVersion;
        if (now.origin !== origin) replaceText(view, now.source);
      }
      if (now.diagnostics !== shown) {
        shown = now.diagnostics;
        view.dispatch(setDiagnostics(view.state, toCmDiagnostics(view.state.doc, now.diagnostics)));
      }
    };
    sync();
    const unsubscribe = session.subscribe(sync);

    return () => {
      unsubscribe();
      remembered.set(session, {
        json: view.state.toJSON({ history: historyField }),
        scrollTop: view.scrollDOM.scrollTop,
      });
      void session.flush();
      viewRef.current = null;
      view.destroy();
    };
  }, [session, lock, words]);

  useEffect(() => {
    viewRef.current?.dispatch({ effects: lock.reconfigure(EditorState.readOnly.of(readOnly)) });
  }, [readOnly, lock, session]);

  useEffect(() => {
    viewRef.current?.dispatch({
      effects: words.reconfigure([
        placeholder(text.placeholder),
        EditorState.phrases.of(text.phrases),
        EditorView.contentAttributes.of({ "aria-label": text.label }),
      ]),
    });
  }, [text, words, session]);

  useEffect(() => {
    const view = viewRef.current;
    if (!view) return;
    const effects: StateEffect<unknown>[] = [setMarks.of({ run: runLine, fail: failLine })];
    const pos = lineStart(view.state.doc, runLine);
    // Follow the program: the line it is on stays in view.
    if (pos != null) effects.push(EditorView.scrollIntoView(pos, { y: "nearest", yMargin: 60 }));
    view.dispatch({ effects });
  }, [runLine, failLine, session]);

  return <div className="pg-editor" ref={host} />;
}
