// Anchored popover and menu (project menu, device menu, "+ Add panel").
// OWNER: ui-workspace.
import { useEffect, useLayoutEffect, useRef, useState, type KeyboardEvent as ReactKeyboardEvent, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { IconCheck } from "@tabler/icons-react";
import "./ui.css";

export interface PopoverProps {
  open: boolean;
  onClose(): void;
  anchor: HTMLElement | null;
  align?: "start" | "end";
  children: ReactNode;
  className?: string;
  label?: string;
  role?: string;
}

/** Number of popovers currently open (the global STOP shortcut stays out while one is). */
let openPopovers = 0;
export function isPopoverOpen(): boolean {
  return openPopovers > 0;
}

export function Popover({ open, onClose, anchor, align = "start", children, className, label, role = "dialog" }: PopoverProps) {
  const ref = useRef<HTMLDivElement>(null);
  const [pos, setPos] = useState<{ top: number; left: number } | null>(null);
  const closeRef = useRef(onClose);
  closeRef.current = onClose;

  useLayoutEffect(() => {
    if (!open || !anchor || !ref.current) {
      setPos(null);
      return;
    }
    const el = ref.current;
    const w = el.offsetWidth;
    const h = el.offsetHeight;
    const vw = window.innerWidth;
    const vh = window.innerHeight;
    const r = anchor.getBoundingClientRect();
    let top = r.bottom + 4;
    if (top + h > vh - 8 && r.top - h - 4 >= 8) top = r.top - h - 4;
    let left = align === "end" ? r.right - w : r.left;
    left = Math.max(8, Math.min(left, vw - w - 8));
    top = Math.max(8, Math.min(top, vh - h - 8));
    setPos((prev) => (prev && prev.top === top && prev.left === left ? prev : { top, left }));
  }, [open, anchor, align]);

  useEffect(() => {
    if (!open) return;
    openPopovers++;
    const onDown = (e: MouseEvent) => {
      const target = e.target as Node;
      if (ref.current?.contains(target) || anchor?.contains(target)) return;
      closeRef.current();
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.stopPropagation();
        e.preventDefault();
        closeRef.current();
        anchor?.focus();
      } else if (e.key === "Tab") {
        // A menu is a single stop: Tab leaves it and closes it.
        closeRef.current();
      }
    };
    const onResize = () => closeRef.current();
    document.addEventListener("mousedown", onDown, true);
    document.addEventListener("keydown", onKey, true);
    window.addEventListener("resize", onResize);
    return () => {
      openPopovers--;
      document.removeEventListener("mousedown", onDown, true);
      document.removeEventListener("keydown", onKey, true);
      window.removeEventListener("resize", onResize);
    };
  }, [open, anchor]);

  const placed = pos !== null;
  useEffect(() => {
    if (!open || !placed) return;
    ref.current
      ?.querySelector<HTMLElement>('[role="menuitem"]:not([disabled]), [role="menuitemcheckbox"]:not([disabled]), input, button')
      ?.focus({ preventScroll: true });
  }, [open, placed]);

  if (!open) return null;
  return createPortal(
    <div
      ref={ref}
      className={`ws-popover${className ? ` ${className}` : ""}`}
      style={{ top: pos?.top ?? -9999, left: pos?.left ?? -9999, visibility: pos ? "visible" : "hidden" }}
      role={role}
      aria-label={label}
    >
      {children}
    </div>,
    document.body,
  );
}

export interface MenuItem {
  id: string;
  label: ReactNode;
  icon?: ReactNode;
  hint?: ReactNode;
  /** Shows a check mark column; the item becomes a `menuitemcheckbox`. */
  checked?: boolean;
  disabled?: boolean;
  danger?: boolean;
  title?: string;
  onSelect?: () => void;
}
export type MenuEntry = MenuItem | "separator" | { heading: string };

export function Menu({
  items,
  open,
  onClose,
  anchor,
  align,
  label,
}: {
  items: MenuEntry[];
  open: boolean;
  onClose(): void;
  anchor: HTMLElement | null;
  align?: "start" | "end";
  label?: string;
}) {
  const listRef = useRef<HTMLDivElement>(null);
  const hasChecks = items.some((i) => typeof i === "object" && "id" in i && i.checked !== undefined);

  const onKeyDown = (e: ReactKeyboardEvent) => {
    if (!["ArrowDown", "ArrowUp", "Home", "End"].includes(e.key)) return;
    e.preventDefault();
    const els = Array.from(listRef.current?.querySelectorAll<HTMLElement>(".ws-menu-item:not([disabled])") ?? []);
    if (!els.length) return;
    const i = els.indexOf(document.activeElement as HTMLElement);
    let n = 0;
    if (e.key === "ArrowDown") n = (i + 1) % els.length;
    else if (e.key === "ArrowUp") n = (i - 1 + els.length) % els.length;
    else if (e.key === "End") n = els.length - 1;
    els[n].focus();
  };

  return (
    <Popover open={open} onClose={onClose} anchor={anchor} align={align} className="ws-menu" role="menu" label={label}>
      <div ref={listRef} onKeyDown={onKeyDown}>
        {items.map((it, index) => {
          if (it === "separator") return <div key={`sep${index}`} className="ws-menu-sep" role="separator" />;
          if ("heading" in it) {
            return (
              <div key={`h${index}`} className="ws-menu-heading">
                {it.heading}
              </div>
            );
          }
          return (
            <button
              key={it.id}
              type="button"
              role={it.checked !== undefined ? "menuitemcheckbox" : "menuitem"}
              aria-checked={it.checked}
              disabled={it.disabled}
              title={it.title}
              className={`ws-menu-item${it.danger ? " is-danger" : ""}`}
              onClick={() => {
                onClose();
                it.onSelect?.();
              }}
            >
              {hasChecks && <span className="ws-menu-check">{it.checked ? <IconCheck size={14} aria-hidden /> : null}</span>}
              {it.icon && <span className="ws-menu-icon">{it.icon}</span>}
              <span className="ws-menu-label">{it.label}</span>
              {it.hint && <span className="ws-menu-hint">{it.hint}</span>}
            </button>
          );
        })}
      </div>
    </Popover>
  );
}
