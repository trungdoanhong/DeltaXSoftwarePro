// Building blocks of the settings pages. OWNER: ui-workspace.
import { useEffect, useState, type ReactNode } from "react";
import { IconCheck, IconCopy } from "@tabler/icons-react";
import { useT } from "../../i18n";
import { copyText } from "../../components/platform";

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
