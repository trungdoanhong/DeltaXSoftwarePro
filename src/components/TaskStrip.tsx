// A tool at work beside the panels: its row between the top bar and the panels, in place of a
// dialog that would cover them. Not modal, so Esc is STOP here as everywhere.
// OWNER: ui-workspace.
import type { ReactNode } from "react";
import { createPortal } from "react-dom";
import { useTaskStrip } from "../store/taskStrip";

/** Shows nothing while the workbench is not on screen. */
export function TaskStrip({ label, className, children }: { label: string; className?: string; children: ReactNode }) {
  const row = useTaskStrip((s) => s.el);
  if (!row) return null;
  return createPortal(
    <section className={className} aria-label={label}>
      {children}
    </section>,
    row,
  );
}
