// A text field that keeps what is typed to itself and hands it over once it is finished (Enter
// or leaving the field): a job is saved to the project on every change. OWNER: ui-vision.
import { useEffect, useState } from "react";

interface TextProps {
  value: string;
  onCommit: (value: string) => void;
  /** Says whether a text may be saved; what is not goes back to the old value. */
  valid?: (text: string) => boolean;
  label: string;
  className?: string;
  width?: string;
}

export function CommitText({ value, onCommit, valid, label, className, width }: TextProps) {
  const [draft, setDraft] = useState(value);
  useEffect(() => setDraft(value), [value]);
  const ok = draft.trim() !== "" && (valid ? valid(draft.trim()) : true);
  const commit = () => {
    const text = draft.trim();
    if (text === value) return setDraft(value);
    if (ok) onCommit(text);
    else setDraft(value);
  };
  return (
    <input
      className={className ?? "input"}
      style={width ? { width } : undefined}
      type="text"
      autoComplete="off"
      spellCheck={false}
      value={draft}
      aria-label={label}
      aria-invalid={!ok}
      onChange={(e) => setDraft(e.target.value)}
      onBlur={commit}
      onKeyDown={(e) => {
        if (e.key === "Enter") e.currentTarget.blur();
        if (e.key === "Escape") setDraft(value);
      }}
    />
  );
}
