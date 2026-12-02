// Token-styled form controls for settings and dialogs. OWNER: ui-workspace.
import type { ReactNode } from "react";
import "./ui.css";

export function Switch({
  checked,
  onChange,
  disabled,
  label,
  warn,
}: {
  checked: boolean;
  onChange(value: boolean): void;
  disabled?: boolean;
  /** Accessible name (the visible label usually sits beside the switch). */
  label: string;
  /** Use the warning colour when on (switches that widen what others may do). */
  warn?: boolean;
}) {
  return (
    <label className={`ws-switch${warn ? " is-warn" : ""}`}>
      <input
        type="checkbox"
        role="switch"
        aria-label={label}
        checked={checked}
        disabled={disabled}
        onChange={(e) => onChange(e.target.checked)}
      />
      <span className="ws-switch-track" aria-hidden>
        <span className="ws-switch-thumb" />
      </span>
    </label>
  );
}

export interface SegOption<V extends string> {
  value: V;
  label: ReactNode;
}

export function Segmented<V extends string>({
  value,
  options,
  onChange,
  label,
}: {
  value: V;
  options: SegOption<V>[];
  onChange(value: V): void;
  label: string;
}) {
  return (
    <div className="ws-seg" role="radiogroup" aria-label={label}>
      {options.map((o) => (
        <button
          key={o.value}
          type="button"
          role="radio"
          aria-checked={value === o.value}
          className={value === o.value ? "is-on" : ""}
          onClick={() => onChange(o.value)}
        >
          {o.label}
        </button>
      ))}
    </div>
  );
}
