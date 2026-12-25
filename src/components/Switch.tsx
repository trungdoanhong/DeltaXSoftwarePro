// The on/off switch of settings and dialogs. OWNER: ui-workspace.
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
