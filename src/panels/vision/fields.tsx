// A text field that keeps what is typed to itself and hands it over once it is finished (Enter
// or leaving the field): a job is saved to the project on every change. And the bin button of
// what cannot be brought back: it asks first. OWNER: ui-vision.
import { IconTrash } from "@tabler/icons-react";
import { useEffect, useState } from "react";
import { ConfirmDialog } from "../../components/ConfirmDialog";
import { useT } from "../../i18n";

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

interface DeleteProps {
  /** What the button does, its tooltip and the question's red button. */
  label: string;
  /** The question, naming what goes. */
  title: string;
  /** What is lost with it. */
  body: string;
  onDelete: () => void;
  /** Written on the button instead of the bin. */
  text?: string;
}

/** Deletes after a question that starts on Cancel. */
export function DeleteButton({ label, title, body, onDelete, text }: DeleteProps) {
  const t = useT();
  const [asking, setAsking] = useState(false);
  return (
    <>
      <button type="button" className={text ? "btn sm ghost" : "btn icon ghost"} title={label} aria-label={label} onClick={() => setAsking(true)}>
        {text ?? <IconTrash size={15} aria-hidden />}
      </button>
      {asking ? (
        <ConfirmDialog
          title={title}
          body={body}
          confirmLabel={label}
          cancelLabel={t("common.cancel")}
          danger
          onCancel={() => setAsking(false)}
          onConfirm={() => {
            setAsking(false);
            onDelete();
          }}
        />
      ) : null}
    </>
  );
}
