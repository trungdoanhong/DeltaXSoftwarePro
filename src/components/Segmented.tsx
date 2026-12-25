// A compact one-of-many choice (jog step, tool, conveyor mode). OWNER: ui-core.
import "./components.css";

export interface SegmentedOption<T> {
  value: T;
  label: string;
  title?: string;
  task?: string;
  /** This one choice is not available; `title` says why. */
  disabled?: boolean;
}

interface Props<T> {
  options: SegmentedOption<T>[];
  value: T | null;
  onChange: (value: T) => void;
  /** Accessible name of the group. */
  label: string;
  disabled?: boolean;
  /** Why the group is disabled (tooltip). */
  title?: string;
}

export function Segmented<T extends string | number>({ options, value, onChange, label, disabled, title }: Props<T>) {
  return (
    <div className="ui-segmented" role="group" aria-label={label} title={title}>
      {options.map((option) => (
        <button
          data-task={option.task}
          key={option.value}
          type="button"
          aria-pressed={option.value === value}
          disabled={disabled || option.disabled}
          title={option.title}
          onClick={() => {
            if (option.value !== value) onChange(option.value);
          }}
        >
          {option.label}
        </button>
      ))}
    </div>
  );
}
