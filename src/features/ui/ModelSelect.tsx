// A device model picker: one line per robot, and a size beside it for a robot made in
// several sizes (Delta X S: 400, 600 or 800 mm). The value is always a profile id.
// OWNER: ui-workspace.
import { useMemo, type ReactNode } from "react";
import type { ProfileInfo } from "../../api/types";
import { useT } from "../../i18n";
import { choiceOf, modelPicks, profileFor, type ModelChoice } from "./modelPicks";
import "./ui.css";

export function ModelSelect({
  profiles,
  value,
  onChange,
  id,
  className,
  label,
  disabled,
  placeholder,
  byKind,
  current,
  before,
  autoFocus,
}: {
  profiles: readonly ProfileInfo[];
  /** The chosen profile, or "" for none. */
  value: string;
  onChange(profile: string): void;
  id?: string;
  /** Classes of the wrapper ("grow", a width). */
  className?: string;
  /** Accessible name of the model select. */
  label?: string;
  disabled?: boolean;
  /** Text of an empty first choice (value ""). */
  placeholder?: string;
  /** The models in groups by kind (robots, conveyors…). */
  byKind?: boolean;
  /** The device's model now: marked "(now)". */
  current?: string;
  /** Options put before the models. */
  before?: ReactNode;
  /** The select a dialog focuses first. */
  autoFocus?: boolean;
}) {
  const t = useT();
  const choices = useMemo(() => modelPicks(profiles), [profiles]);
  const chosen = choiceOf(choices, value);
  const sized = chosen && chosen.sizes.length > 1 ? chosen : null;
  const nameOf = (choice: ModelChoice) =>
    choice.sizes.length === 1 && choice.sizes[0].id === current ? t("device.model.current", { model: choice.name }) : choice.name;
  const option = (choice: ModelChoice) => (
    <option key={choice.key} value={choice.key}>
      {nameOf(choice)}
    </option>
  );
  const groups: { kind: ProfileInfo["kind"]; items: ModelChoice[] }[] = [];
  if (byKind) {
    for (const choice of choices) {
      const group = groups.find((g) => g.kind === choice.kind);
      if (group) group.items.push(choice);
      else groups.push({ kind: choice.kind, items: [choice] });
    }
  }
  return (
    <span className={`model-select ${className ?? ""}`}>
      <select
        id={id}
        className="select model-select-name"
        aria-label={label}
        value={chosen?.key ?? value}
        disabled={disabled}
        data-autofocus={autoFocus ? true : undefined}
        onChange={(e) => onChange(e.target.value === "" ? "" : profileFor(choices, e.target.value, value))}
      >
        {placeholder != null && <option value="">{placeholder}</option>}
        {before}
        {byKind
          ? groups.map((group) => (
              <optgroup key={group.kind} label={t(`kind.${group.kind}`)}>
                {group.items.map(option)}
              </optgroup>
            ))
          : choices.map(option)}
      </select>
      {sized && (
        <select
          className="select model-select-size"
          aria-label={t("model.size.of", { name: sized.name })}
          title={t("model.size.hint")}
          value={value}
          disabled={disabled}
          onChange={(e) => onChange(e.target.value)}
        >
          {sized.sizes.map((size) => (
            <option key={size.id} value={size.id}>
              {size.id === current
                ? t("device.model.current", { model: t("model.size.mm", { mm: size.mm }) })
                : t("model.size.mm", { mm: size.mm })}
            </option>
          ))}
        </select>
      )}
    </span>
  );
}
