// A number input that lets people type freely ("-", "1.", "1,5") and reports the parsed
// value (or null) on every change. Out-of-range values are shown as invalid, not altered.
// `CommitNumber` is the same field for values that are saved: it hands over only what is
// finished and valid. OWNER: ui-core.
import { useEffect, useId, useRef, useState, type KeyboardEvent } from "react";
import { useT } from "../i18n";
import { checkNumber, formatPlain, inRange, parseNumber, problemText, type Checked } from "./format";
import "./components.css";

interface Props {
  value: number | null;
  onChange: (value: number | null) => void;
  /** Called on Enter with a valid value in the field. */
  onEnter?: () => void;
  onBlur?: () => void;
  integer?: boolean;
  min?: number;
  max?: number;
  unit?: string;
  placeholder?: string;
  disabled?: boolean;
  /** Accessible name (the visible label is rendered by the caller). */
  label: string;
  title?: string;
  /** CSS width of the whole field, e.g. "88px". */
  width?: string;
  id?: string;
}

const show = (value: number | null) => (value == null ? "" : formatPlain(value));

export function NumberField(props: Props) {
  const { value, onChange, onEnter, onBlur, min, max, unit, placeholder, disabled, label, title, width, id } = props;
  const [text, setText] = useState(() => show(value));
  const parsed = parseNumber(text);

  // Follow the value when it changes from outside (not as an echo of what was typed).
  useEffect(() => {
    if (value !== parseNumber(text)) setText(show(value));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [value]);

  const invalid = text.trim() !== "" && (parsed == null || (props.integer && !Number.isInteger(parsed)) || !inRange(parsed, min, max));

  const onKeyDown = (e: KeyboardEvent<HTMLInputElement>) => {
    if (e.key === "Enter" && onEnter && parsed != null && !invalid) {
      e.preventDefault();
      onEnter();
    }
  };

  return (
    <span className="ui-number" data-invalid={invalid} data-disabled={disabled} style={width ? { width } : undefined}>
      <input
        id={id}
        type="text"
        inputMode="decimal"
        autoComplete="off"
        spellCheck={false}
        value={text}
        placeholder={placeholder}
        disabled={disabled}
        aria-label={label}
        aria-invalid={invalid}
        title={title}
        onChange={(e) => {
          setText(e.target.value);
          onChange(parseNumber(e.target.value));
        }}
        onKeyDown={onKeyDown}
        onBlur={onBlur}
      />
      {unit ? <span className="ui-unit">{unit}</span> : null}
    </span>
  );
}

type CommitProps = CommitBase &
  (
    | { optional?: false; onCommit: (value: number) => void }
    /** The field may be left empty (commits null). */
    | { optional: true; onCommit: (value: number | null) => void }
  );

interface CommitBase {
  value: number | null;
  integer?: boolean;
  min?: number;
  max?: number;
  unit?: string;
  placeholder?: string;
  /** Accessible name; leave it out when a visible <label htmlFor> points at the field. */
  label?: string;
  title?: string;
  width?: string;
  id?: string;
  disabled?: boolean;
}

/**
 * A number that is saved when the field is left or Enter is pressed, and only if it is valid.
 * A wrong text stays in the field with the reason under it; nothing is sent, and the saved
 * value stays. Only emptying an `optional` field clears it.
 */
export function CommitNumber(props: CommitProps) {
  const { value, integer, min, max, unit, placeholder, label, title, width, id, disabled } = props;
  const t = useT();
  const errorId = useId();
  const [text, setText] = useState(() => show(value));
  const [problem, setProblem] = useState<Extract<Checked<number>, { ok: false }> | null>(null);
  const editing = useRef(false);
  /** The text when the field was entered (or last saved): the same text means "untouched". */
  const start = useRef(text);

  useEffect(() => {
    if (editing.current) return;
    setText(show(value));
    setProblem(null);
  }, [value]);

  const commit = () => {
    if (props.optional && text.trim() === "") {
      setProblem(null);
      if (value !== null) props.onCommit(null);
      return;
    }
    // Untouched: show what is saved now. It may be finer than shown, or changed elsewhere since.
    if (text === start.current) {
      setText(show(value));
      return setProblem(null);
    }
    const result = checkNumber(text, { min, max }, integer);
    if (!result.ok) return setProblem(result);
    setProblem(null);
    start.current = show(result.value);
    setText(start.current);
    if (result.value !== value) props.onCommit(result.value);
  };

  return (
    <span className="ui-commit">
      <span className="ui-number" data-invalid={problem !== null} data-disabled={disabled} style={width ? { width } : undefined}>
        <input
          id={id}
          type="text"
          inputMode="decimal"
          autoComplete="off"
          spellCheck={false}
          value={text}
          placeholder={placeholder}
          disabled={disabled}
          aria-label={label}
          aria-invalid={problem !== null}
          aria-describedby={problem ? errorId : undefined}
          title={title}
          onChange={(e) => {
            setText(e.target.value);
            setProblem(null);
          }}
          onFocus={() => {
            editing.current = true;
            if (problem === null) start.current = text;
          }}
          onBlur={() => {
            editing.current = false;
            commit();
          }}
          onKeyDown={(e) => {
            if (e.key !== "Enter") return;
            e.preventDefault();
            commit();
          }}
        />
        {unit ? <span className="ui-unit">{unit}</span> : null}
      </span>
      {problem ? (
        <span className="ws-field-error" id={errorId} role="alert">
          {problemText(t, problem)}
        </span>
      ) : null}
    </span>
  );
}
