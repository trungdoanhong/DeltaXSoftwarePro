// Modal dialog used by the workbench shell and the global overlays: focus is trapped, Esc
// closes the top-most dialog only, and focus returns to where it was.
// OWNER: ui-workspace.
import { useEffect, useId, useRef, type ReactNode } from "react";
import { programsHoldCell } from "../api/motionReadiness";
import { createPortal } from "react-dom";
import { IconX } from "@tabler/icons-react";
import { useApp } from "../store/app";
import { stopNow } from "../store/stopAction";
import { useT } from "../i18n";
import "./ui.css";

export interface DialogProps {
  open: boolean;
  title: ReactNode;
  onClose(): void;
  /** Keep STOP reachable on touch screens during a device review. */
  onStop?(): void;
  children: ReactNode;
  footer?: ReactNode;
  /** CSS width in px (clamped to the viewport). Default 460. */
  width?: number;
  className?: string;
  /** Body without padding (the content brings its own layout). */
  flush?: boolean;
  /** Ignore Esc, the close button and backdrop clicks while an operation runs. */
  busy?: boolean;
  /** Keep the dialog open on backdrop clicks (confirmations). */
  strict?: boolean;
  /** `alertdialog` for a question that must be answered (see ConfirmDialog). */
  role?: "dialog" | "alertdialog";
}

/** Open dialogs, bottom to top: only the last one reacts to the keyboard. */
const stack: object[] = [];

const FOCUSABLE =
  'button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled]), a[href], [tabindex]:not([tabindex="-1"])';

function StopHint({ onStop }: Pick<DialogProps, "onStop">) {
  const t = useT();
  const active = useApp((s) => programsHoldCell(s.cell) || Object.values(s.devices).some((d) => d.connection === "connected"));
  if (!active) return null;
  if (onStop) {
    return (
      <button type="button" className="btn danger" aria-keyshortcuts="Escape" onClick={onStop}>
        <span className="kbd">Esc</span> {t("common.stopAll")}
      </button>
    );
  }
  // A finger has no Esc, and the dialog covers the top bar's STOP: there it is a button.
  return <>
    <span className="ws-esc"><span className="kbd">Esc</span> {t("common.stopAll")}</span>
    <button type="button" className="btn danger ws-stop" onClick={stopNow}>{t("common.stopAll")}</button>
  </>;
}

export function Dialog({ open, title, onClose, onStop, children, footer, width = 460, className, flush, busy, strict, role = "dialog" }: DialogProps) {
  const t = useT();
  const titleId = useId();
  const boxRef = useRef<HTMLDivElement>(null);
  const escapeRef = useRef(onClose);
  escapeRef.current = onClose;
  const busyRef = useRef(busy);
  busyRef.current = busy;

  useEffect(() => {
    if (!open) return;
    const token = {};
    stack.push(token);
    const previous = document.activeElement as HTMLElement | null;
    const box = boxRef.current;
    const first =
      box?.querySelector<HTMLElement>("[data-autofocus]") ??
      box?.querySelector<HTMLElement>(".ws-dialog-body input, .ws-dialog-body select, .ws-dialog-body textarea") ??
      box?.querySelector<HTMLElement>(".ws-dialog-body button:not([disabled]), .ws-dialog-foot button:not([disabled])") ??
      box;
    first?.focus({ preventScroll: true });

    const onKey = (e: KeyboardEvent) => {
      if (stack[stack.length - 1] !== token) return;
      if (e.key === "Escape") {
        e.stopPropagation();
        e.preventDefault();
        if (!busyRef.current) escapeRef.current();
      } else if (e.key === "Tab" && box) {
        const items = Array.from(box.querySelectorAll<HTMLElement>(FOCUSABLE)).filter((el) => el.offsetParent !== null);
        if (items.length === 0) {
          e.preventDefault();
          return;
        }
        const firstEl = items[0];
        const lastEl = items[items.length - 1];
        const active = document.activeElement;
        if (!box.contains(active)) {
          e.preventDefault();
          firstEl.focus();
        } else if (e.shiftKey && active === firstEl) {
          e.preventDefault();
          lastEl.focus();
        } else if (!e.shiftKey && active === lastEl) {
          e.preventDefault();
          firstEl.focus();
        }
      }
    };
    window.addEventListener("keydown", onKey, true);
    return () => {
      window.removeEventListener("keydown", onKey, true);
      const at = stack.indexOf(token);
      if (at >= 0) stack.splice(at, 1);
      if (previous && document.contains(previous)) previous.focus({ preventScroll: true });
    };
  }, [open]);

  if (!open) return null;
  return createPortal(
    <div
      className="modal-backdrop ws-dialog-backdrop"
      onMouseDown={(e) => {
        if (e.target === e.currentTarget && !strict && !busy) onClose();
      }}
    >
      <div
        ref={boxRef}
        className={`modal ws-dialog${className ? ` ${className}` : ""}`}
        style={{ maxWidth: `min(${width}px, calc(100vw - 32px))` }}
        role={role}
        aria-modal="true"
        aria-labelledby={titleId}
        tabIndex={-1}
      >
        <div className="ws-dialog-head">
          <h2 className="ws-dialog-title" id={titleId}>
            {title}
          </h2>
          <StopHint onStop={onStop} />
          <button
            type="button"
            className="ws-icon-btn"
            onClick={onClose}
            disabled={busy}
            aria-label={t("common.close")}
            title={t("common.close")}
          >
            <IconX size={16} />
          </button>
        </div>
        <div className={`ws-dialog-body${flush ? " flush" : ""}`}>{children}</div>
        {footer && <div className="ws-dialog-foot">{footer}</div>}
      </div>
    </div>,
    document.body,
  );
}
