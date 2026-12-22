// The jog pad: a cross for X/Y, a column for Z and a row per extra axis. A click is one
// step; holding a button keeps the robot moving until it is released. OWNER: ui-core.
import {
  IconArrowDown,
  IconArrowLeft,
  IconArrowRight,
  IconArrowUp,
  IconMinus,
  IconPlus,
} from "@tabler/icons-react";
import { useRef, type ReactNode } from "react";
import type { Axis, AxisRange } from "../../api/types";
import { formatPlain } from "../../components/format";
import { useT } from "../../i18n";
import { nearLimit } from "./armControl";
import { sameTarget, type JogDirection, type JogTarget } from "./jog";
import { jogPointerHandlers, type JogPointer } from "./jogPointer";
import type { JogControls } from "./useJog";

interface PadProps {
  axes: Axis[];
  jog: JogControls;
  /** Why jogging is not possible right now (tooltip), or null when it is. */
  reason: string | null;
}

interface ButtonProps extends Omit<PadProps, "axes"> {
  axis: Axis;
  direction: JogDirection;
  /** A six-joint arm's joint (1 to 6) instead of the axis. */
  joint?: number;
  className?: string;
  children: ReactNode;
}

function JogButton({ axis, direction, joint, jog, reason, className, children }: ButtonProps) {
  const t = useT();
  const pointer = useRef<JogPointer | null>(null);
  const target: JogTarget = joint != null ? { axis, direction, joint } : { axis, direction };
  const active = sameTarget(jog.pressed?.target, target);
  const name = `${joint != null ? `J${joint}` : axis.toUpperCase()}${direction > 0 ? "+" : "−"}`;
  return (
    <button
      type="button"
      className={`ctl-jog-btn${className ? ` ${className}` : ""}`}
      data-task={joint == null ? name : undefined}
      data-active={active}
      data-holding={active && jog.pressed?.holding}
      disabled={reason != null}
      title={reason ?? (jog.stepOnly ? t("arm.stepOnly") : t("control.jog.buttonHint", { axis: name }))}
      aria-label={t("control.jog.button", { axis: name })}
      {...jogPointerHandlers(jog, target, pointer)}
      onBlur={jog.focusGone}
      onKeyDown={(e) => {
        if (e.key !== " " && e.key !== "Enter") return;
        e.preventDefault();
        if (!e.repeat) jog.down(target, "key");
      }}
      onKeyUp={(e) => {
        if (e.key !== " " && e.key !== "Enter") return;
        e.preventDefault();
        jog.up();
      }}
      onClick={(e) => {
        // Only clicks made without pointer or key events (assistive technology) land here
        // as a plain click: treat them as one step.
        if (e.detail === 0 && !jog.pressed) {
          jog.down(target, "key");
          jog.up();
        }
      }}
    >
      {children}
      <span className="ctl-jog-name">{name}</span>
    </button>
  );
}

export function JogPad({ axes, jog, reason }: PadProps) {
  const common = { jog, reason };
  const hasXY = axes.includes("x") && axes.includes("y");
  const extra = axes.filter((a) => a !== "x" && a !== "y" && a !== "z");
  return (
    <div className="ctl-jog">
      {hasXY ? (
        <div className="ctl-jog-cross">
          <JogButton axis="y" direction={1} className="at-top" {...common}>
            <IconArrowUp size={18} aria-hidden />
          </JogButton>
          <JogButton axis="x" direction={-1} className="at-left" {...common}>
            <IconArrowLeft size={18} aria-hidden />
          </JogButton>
          <span className="ctl-jog-mid" aria-hidden>
            XY
          </span>
          <JogButton axis="x" direction={1} className="at-right" {...common}>
            <IconArrowRight size={18} aria-hidden />
          </JogButton>
          <JogButton axis="y" direction={-1} className="at-bottom" {...common}>
            <IconArrowDown size={18} aria-hidden />
          </JogButton>
        </div>
      ) : null}
      {axes.includes("z") ? (
        <div className="ctl-jog-z">
          <JogButton axis="z" direction={1} {...common}>
            <IconArrowUp size={18} aria-hidden />
          </JogButton>
          <span className="ctl-jog-mid" aria-hidden>
            Z
          </span>
          <JogButton axis="z" direction={-1} {...common}>
            <IconArrowDown size={18} aria-hidden />
          </JogButton>
        </div>
      ) : null}
      {extra.length ? (
        <div className="ctl-jog-extra">
          {extra.map((axis) => (
            <div key={axis} className="ctl-jog-row">
              <span className="ctl-jog-axis">{axis.toUpperCase()}</span>
              <JogButton axis={axis} direction={-1} className="flat" {...common}>
                <IconMinus size={16} aria-hidden />
              </JogButton>
              <JogButton axis={axis} direction={1} className="flat" {...common}>
                <IconPlus size={16} aria-hidden />
              </JogButton>
            </div>
          ))}
        </div>
      ) : null}
    </div>
  );
}

interface JointProps {
  /** Each joint's limits (degrees), joint 1 first. */
  limits: readonly AxisRange[];
  /** Where the joints are (degrees), or null while unknown. */
  angles: readonly number[] | null;
  jog: JogControls;
  reason: string | null;
}

/** A six-joint arm's joints, one row each: its angle, and − + to turn it alone. */
export function JointPad({ limits, angles, jog, reason }: JointProps) {
  const t = useT();
  const why = reason ?? (angles == null ? t("control.joints.unknown") : null);
  const common = { jog, reason: why };
  return (
    <div className="ctl-jog-extra ctl-jog-joints" aria-label={t("control.joints.title")}>
      {limits.map((limit, k) => {
        const joint = k + 1;
        const value = angles?.[k];
        return (
          <div
            key={joint}
            className="ctl-jog-row"
            title={t("control.joints.limits", { joint, min: formatPlain(limit.min), max: formatPlain(limit.max) })}
          >
            <span className="ctl-jog-axis">J{joint}</span>
            <span className="ctl-jog-angle selectable">{value != null ? `${value.toFixed(2)}°` : "—"}</span>
            <span className="arm-range" data-warn={nearLimit(limit, value)}>
              <span>{limit.min}°</span>
              {value != null && <meter aria-label={"J" + joint} min={limit.min} max={limit.max} value={value} />}
              <span>{limit.max}°</span>
            </span>
            <JogButton axis="x" joint={joint} direction={-1} className="flat" {...common}>
              <IconMinus size={16} aria-hidden />
            </JogButton>
            <JogButton axis="x" joint={joint} direction={1} className="flat" {...common}>
              <IconPlus size={16} aria-hidden />
            </JogButton>
          </div>
        );
      })}
    </div>
  );
}
