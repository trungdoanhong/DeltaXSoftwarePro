// Building blocks of the settings pages. OWNER: ui-workspace.
import { useEffect, useId, useRef, useState, type ReactNode } from "react";
import { IconCheck, IconCopy } from "@tabler/icons-react";
import { useT } from "../../i18n";
import { copyText } from "../../components/platform";
import { formatNumber, type Checked } from "./validate";

export function Group({ title, children }: { title: string; children: ReactNode }) {
  return (
    <section className="set-group">
      <h4 className="set-group-title">{title}</h4>
      {children}
    </section>
  );
}

/** One setting: what it is and what it does on the left, the control on the right. */
export function Row({ label, hint, children, htmlFor }: { label: ReactNode; hint?: ReactNode; children: ReactNode; htmlFor?: string }) {
  return (
    <div className="set-row">
      <div className="set-row-text">
        {htmlFor ? (
          <label className="set-row-label" htmlFor={htmlFor}>
            {label}
          </label>
        ) : (
          <div className="set-row-label">{label}</div>
        )}
        {hint && <div className="set-row-hint">{hint}</div>}
      </div>
      <div className="set-row-ctl">{children}</div>
    </div>
  );
}

/** Text of a failed check, e.g. "Enter a number from 200 to 120000." */
export function problemText(t: ReturnType<typeof useT>, problem: Extract<Checked<unknown>, { ok: false }>): string {
  return t(`settings.error.${problem.problem}`, { min: problem.min ?? "", max: problem.max ?? "" });
}

/**
 * A number that is saved when the field is left or Enter is pressed — and only if it is
 * valid. An invalid entry stays in the field with the reason underneath; nothing is sent.
 */
export function NumberField({
  id,
  value,
  check,
  onCommit,
  unit,
  label,
  disabled,
}: {
  id?: string;
  value: number;
  check(text: string): Checked<number>;
  onCommit(value: number): void;
  unit?: string;
  /** Accessible name when no visible <label htmlFor> points at the field. */
  label?: string;
  disabled?: boolean;
}) {
  const t = useT();
  const errorId = useId();
  const [text, setText] = useState(formatNumber(value));
  const [problem, setProblem] = useState<Extract<Checked<number>, { ok: false }> | null>(null);
  const editing = useRef(false);

  useEffect(() => {
    if (!editing.current) {
      setText(formatNumber(value));
      setProblem(null);
    }
  }, [value]);

  const commit = () => {
    const result = check(text);
    if (!result.ok) {
      setProblem(result);
      return;
    }
    setProblem(null);
    setText(formatNumber(result.value));
    if (result.value !== value) onCommit(result.value);
  };

  return (
    <div className="set-number">
      <div className="set-number-box">
        <input
          id={id}
          className="input"
          inputMode="decimal"
          autoComplete="off"
          spellCheck={false}
          aria-label={label}
          aria-invalid={problem !== null}
          aria-describedby={problem ? errorId : undefined}
          disabled={disabled}
          value={text}
          onChange={(e) => {
            setText(e.target.value);
            if (problem) setProblem(null);
          }}
          onFocus={(e) => {
            editing.current = true;
            e.target.select();
          }}
          onBlur={() => {
            editing.current = false;
            commit();
          }}
          onKeyDown={(e) => {
            if (e.key === "Enter") commit();
          }}
        />
        {unit && <span className="set-unit">{unit}</span>}
      </div>
      {problem && (
        <div className="ws-field-error" id={errorId} role="alert">
          {problemText(t, problem)}
        </div>
      )}
    </div>
  );
}

export function CopyButton({ text, label, iconOnly }: { text: string; label?: string; iconOnly?: boolean }) {
  const t = useT();
  const [done, setDone] = useState(false);
  useEffect(() => {
    if (!done) return;
    const id = setTimeout(() => setDone(false), 1500);
    return () => clearTimeout(id);
  }, [done]);
  const title = done ? t("common.copied") : (label ?? t("common.copy"));
  return (
    <button
      type="button"
      className={iconOnly ? "ws-icon-btn" : "btn sm"}
      disabled={!text}
      title={title}
      aria-label={iconOnly ? title : undefined}
      onClick={() => void copyText(text).then((ok) => ok && setDone(true))}
    >
      {done ? <IconCheck size={14} /> : <IconCopy size={14} />}
      {!iconOnly && title}
    </button>
  );
}
