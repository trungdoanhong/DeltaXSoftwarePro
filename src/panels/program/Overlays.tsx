// Small overlays of the Program and Variables panels: a confirm dialog and a popup menu.
// They use the roles the shell looks for, so Esc closes them instead of stopping the cell.
// OWNER: ui-program.
import { useEffect, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { createPortal } from "react-dom";
import "./Overlays.css";

interface ConfirmProps {
  title: string;
  body: ReactNode;
  confirmLabel: string;
  cancelLabel: string;
  /** Red confirm button for things that cannot be undone. */
  danger?: boolean;
  onConfirm: () => void;
  onCancel: () => void;
}

export function ConfirmDialog({ title, body, confirmLabel, cancelLabel, danger, onConfirm, onCancel }: ConfirmProps) {
  const cancel = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    const previous = document.activeElement as HTMLElement | null;
    cancel.current?.focus();
    return () => previous?.focus?.();
  }, []);
  return createPortal(
    <div
      className="modal-backdrop"
      onMouseDown={(e) => {
        if (e.target === e.currentTarget) onCancel();
      }}
      onKeyDown={(e) => {
        if (e.key === "Escape") {
          e.preventDefault();
          e.stopPropagation();
          onCancel();
        }
      }}
    >
      <div className="modal ov-confirm" role="alertdialog" aria-modal="true" aria-label={title}>
        <h2 className="ov-confirm-title">{title}</h2>
        <div className="ov-confirm-body">{body}</div>
        <div className="ov-confirm-actions">
          <button type="button" className="btn" ref={cancel} onClick={onCancel}>
            {cancelLabel}
          </button>
          <button type="button" className={danger ? "btn danger" : "btn primary"} onClick={onConfirm}>
            {confirmLabel}
          </button>
        </div>
      </div>
    </div>,
    document.body,
  );
}

export interface MenuItem {
  id: string;
  label: string;
  icon?: ReactNode;
  /** Shortcut or other hint at the right. */
  hint?: string;
  disabled?: boolean;
  danger?: boolean;
  /** Draw a line above this item. */
  separated?: boolean;
  /** A small heading above this item (a line too, unless it is the first). */
  section?: string;
  run: () => void;
}

interface MenuProps {
  /** Where the menu opens (viewport coordinates). */
  x: number;
  y: number;
  label: string;
  items: MenuItem[];
  onClose: () => void;
}

export function PopMenu({ x, y, label, items, onClose }: MenuProps) {
  const root = useRef<HTMLDivElement>(null);
  const [position, setPosition] = useState({ left: x, top: y });
  // The latest onClose, so the listeners below are attached once.
  const close = useRef(onClose);
  close.current = onClose;

  useLayoutEffect(() => {
    const node = root.current;
    if (!node) return;
    // Keep the menu inside the window.
    const box = node.getBoundingClientRect();
    setPosition({
      left: Math.max(4, Math.min(x, window.innerWidth - box.width - 4)),
      top: Math.max(4, Math.min(y, window.innerHeight - box.height - 4)),
    });
  }, [x, y]);

  useEffect(() => {
    const previous = document.activeElement as HTMLElement | null;
    const first = root.current?.querySelector<HTMLButtonElement>("button:not(:disabled)");
    first?.focus();
    const onDown = (e: MouseEvent) => {
      if (root.current && !root.current.contains(e.target as Node)) close.current();
    };
    const onBlur = () => close.current();
    window.addEventListener("mousedown", onDown, true);
    window.addEventListener("blur", onBlur);
    window.addEventListener("resize", onBlur);
    return () => {
      window.removeEventListener("mousedown", onDown, true);
      window.removeEventListener("blur", onBlur);
      window.removeEventListener("resize", onBlur);
      if (previous && document.contains(previous)) previous.focus?.();
    };
  }, []);

  const move = (step: number) => {
    const buttons = [...(root.current?.querySelectorAll<HTMLButtonElement>("button:not(:disabled)") ?? [])];
    if (buttons.length === 0) return;
    const index = buttons.indexOf(document.activeElement as HTMLButtonElement);
    buttons[(index + step + buttons.length) % buttons.length].focus();
  };

  return createPortal(
    <div
      className="ov-menu"
      role="menu"
      aria-label={label}
      ref={root}
      style={{ left: position.left, top: position.top }}
      onKeyDown={(e) => {
        if (e.key === "Escape" || e.key === "Tab") {
          e.preventDefault();
          e.stopPropagation();
          onClose();
        } else if (e.key === "ArrowDown") {
          e.preventDefault();
          move(1);
        } else if (e.key === "ArrowUp") {
          e.preventDefault();
          move(-1);
        }
      }}
      onContextMenu={(e) => e.preventDefault()}
    >
      {items.map((item, index) => [
        item.section ? (
          <div key={`${item.id}:section`} className={`ov-menu-section${index > 0 ? " separated" : ""}`} role="presentation">
            {item.section}
          </div>
        ) : null,
        <button
          key={item.id}
          type="button"
          role="menuitem"
          className={`ov-menu-item${item.danger ? " danger" : ""}${item.separated ? " separated" : ""}`}
          disabled={item.disabled}
          onClick={() => {
            onClose();
            // After the menu is gone and the focus is back, so the action may move it.
            setTimeout(item.run, 0);
          }}
        >
          <span className="ov-menu-icon" aria-hidden>
            {item.icon}
          </span>
          <span className="ov-menu-label">{item.label}</span>
          {item.hint ? <span className="ov-menu-hint">{item.hint}</span> : null}
        </button>,
      ])}
    </div>,
    document.body,
  );
}
