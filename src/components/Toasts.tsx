// Toast stack rendering `useUi().toasts`. Every note closes by itself (the store times them),
// but not while the pointer or focus is on it; the technical detail opens on demand.
// OWNER: ui-core.
import { IconAlertTriangle, IconCircleCheck, IconInfoCircle, IconX } from "@tabler/icons-react";
import { useState } from "react";
import { useT } from "../i18n";
import { ui, useUi, type Toast, type ToastKind } from "../store/ui";
import "./components.css";
import "./Toasts.css";

const ICONS: Record<ToastKind, typeof IconInfoCircle> = {
  info: IconInfoCircle,
  success: IconCircleCheck,
  warning: IconAlertTriangle,
  error: IconAlertTriangle,
};

function ToastItem({ toast }: { toast: Toast }) {
  const t = useT();
  const [open, setOpen] = useState(false);
  const Icon = ICONS[toast.kind];
  const urgent = toast.kind === "error" || toast.kind === "warning";
  const hold = () => ui.holdToast(toast.id, true);
  const release = () => {
    if (!open) ui.holdToast(toast.id, false);
  };
  return (
    <div
      className="toast"
      data-kind={toast.kind}
      role={urgent ? "alert" : "status"}
      onPointerEnter={hold}
      onPointerLeave={release}
      onFocus={hold}
      onBlur={release}
    >
      <Icon className="toast-icon" size={18} aria-hidden />
      <div className="toast-body">
        <div className="toast-text selectable">
          {toast.text}
          {toast.count > 1 ? <span className="toast-count"> ×{toast.count}</span> : null}
        </div>
        {toast.detail ? (
          <button
            type="button"
            className="ui-link"
            aria-expanded={open}
            onClick={() => {
              // Open details keep the note until it is closed by hand.
              ui.holdToast(toast.id, !open);
              setOpen(!open);
            }}
          >
            {open ? t("core.hideDetails") : t("core.details")}
          </button>
        ) : null}
        {open && toast.detail ? <div className="toast-detail selectable">{toast.detail}</div> : null}
      </div>
      <button
        type="button"
        className="btn ghost icon sm toast-close"
        aria-label={t("core.dismiss")}
        title={t("core.dismiss")}
        onClick={() => ui.dismissToast(toast.id)}
      >
        <IconX size={14} aria-hidden />
      </button>
    </div>
  );
}

export function Toasts() {
  const toasts = useUi((s) => s.toasts);
  if (!toasts.length) return null;
  return (
    <div className="toasts" aria-live="polite">
      {toasts.map((toast) => (
        <ToastItem key={toast.id} toast={toast} />
      ))}
    </div>
  );
}
