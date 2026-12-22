// A number input that lets people type freely ("-", "1.", "1,5") and reports the parsed
// value (or null) on every change. Out-of-range values are shown as invalid, not altered.
// OWNER: ui-core.
import { useEffect, useState, type KeyboardEvent } from "react";
import { formatPlain, inRange, parseNumber } from "./format";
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
