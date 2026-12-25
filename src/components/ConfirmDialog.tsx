// The one question before something that cannot be taken back: Cancel has the focus, and a
// click beside the box does not answer. OWNER: ui-core.
import type { ReactNode } from "react";
import { Dialog } from "./Dialog";

interface Props {
  title: string;
  body: ReactNode;
  confirmLabel: string;
  cancelLabel: string;
  /** Red confirm button for things that cannot be undone. */
  danger?: boolean;
  onConfirm(): void;
  onCancel(): void;
}

export function ConfirmDialog({ title, body, confirmLabel, cancelLabel, danger, onConfirm, onCancel }: Props) {
  return (
    <Dialog
      open
      strict
      role="alertdialog"
      width={420}
      title={title}
      onClose={onCancel}
      footer={
        <>
          <button type="button" className="btn" data-autofocus onClick={onCancel}>
            {cancelLabel}
          </button>
          <button type="button" className={danger ? "btn danger" : "btn primary"} onClick={onConfirm}>
            {confirmLabel}
          </button>
        </>
      }
    >
      <div className="ws-confirm">{body}</div>
    </Dialog>
  );
}
