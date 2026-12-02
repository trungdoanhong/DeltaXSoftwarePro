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
import type { ReactNode } from "react";
import type { Axis } from "../../api/types";
import { useT } from "../../i18n";
import type { JogDirection, JogTarget } from "./jog";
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
  className?: string;
  children: ReactNode;
}

function JogButton({ axis, direction, jog, reason, className, children }: ButtonProps) {
  const t = useT();
  const target: JogTarget = { axis, direction };
  const active = jog.pressed?.target.axis === axis && jog.pressed.target.direction === direction;
  const name = `${axis.toUpperCase()}${direction > 0 ? "+" : "−"}`;
  return (
    <button
      type="button"
      className={`ctl-jog-btn${className ? ` ${className}` : ""}`}
      data-active={active}
      data-holding={active && jog.pressed?.holding}
      disabled={reason != null}
      title={reason ?? t("control.jog.buttonHint", { axis: name })}
      aria-label={t("control.jog.button", { axis: name })}
      onPointerDown={(e) => {
        if (e.button === 0) jog.down(target, "pointer");
      }}
      onPointerUp={(e) => {
        if (e.button === 0) jog.up();
      }}
      onPointerLeave={jog.pointerGone}
      onPointerCancel={jog.cancel}
      onBlur={jog.focusGone}
      onContextMenu={(e) => {
        e.preventDefault();
        jog.cancel();
      }}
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
