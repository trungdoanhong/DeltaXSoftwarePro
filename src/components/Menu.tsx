// Popover and menu, opened under a button or at the pointer (right-click).
// OWNER: ui-workspace.
import { useEffect, useLayoutEffect, useRef, useState, type KeyboardEvent as ReactKeyboardEvent, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { IconCheck } from "@tabler/icons-react";
import "./ui.css";

/** The button a menu hangs from, or where the pointer was (keep the point in state). */
export type MenuAnchor = HTMLElement | { x: number; y: number };

const boxOf = (anchor: MenuAnchor) =>
  anchor instanceof HTMLElement
    ? anchor.getBoundingClientRect()
    : { left: anchor.x, right: anchor.x, top: anchor.y, bottom: anchor.y };

export interface PopoverProps {
  open: boolean;
  onClose(): void;
  anchor: MenuAnchor | null;
  align?: "start" | "end";
  children: ReactNode;
  className?: string;
  label?: string;
  role?: string;
}

/** What had the focus when the menu opened. */
function useFocusBefore(open: boolean) {
  const before = useRef<HTMLElement | null>(null);
  useLayoutEffect(() => {
    before.current = open ? (document.activeElement as HTMLElement | null) : null;
  }, [open]);
  return before;
}

/** Where the focus goes when a menu closes: its button, or what had it before. */
function backTo(anchor: MenuAnchor | null, before: HTMLElement | null): HTMLElement | null {
  if (anchor instanceof HTMLElement) return anchor;
  return before && document.contains(before) ? before : null;
}

export function Popover({ open, onClose, anchor, align = "start", children, className, label, role = "dialog" }: PopoverProps) {
  const ref = useRef<HTMLDivElement>(null);
  const [pos, setPos] = useState<{ top: number; left: number } | null>(null);
  const closeRef = useRef(onClose);
  closeRef.current = onClose;
  const before = useFocusBefore(open);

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
    const r = boxOf(anchor);
    const gap = anchor instanceof HTMLElement ? 4 : 0;
    let top = r.bottom + gap;
    if (top + h > vh - 8 && r.top - h - gap >= 8) top = r.top - h - gap;
    let left = align === "end" ? r.right - w : r.left;
    left = Math.max(8, Math.min(left, vw - w - 8));
    top = Math.max(8, Math.min(top, vh - h - 8));
    setPos((prev) => (prev && prev.top === top && prev.left === left ? prev : { top, left }));
  }, [open, anchor, align]);

  useEffect(() => {
    if (!open) return;
    const button = anchor instanceof HTMLElement ? anchor : null;
    const onDown = (e: MouseEvent) => {
      const target = e.target as Node;
      if (ref.current?.contains(target) || button?.contains(target)) return;
      closeRef.current();
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.stopPropagation();
        e.preventDefault();
        const back = backTo(anchor, before.current);
        closeRef.current();
        back?.focus();
      } else if (e.key === "Tab") {
        // A menu is a single stop: Tab leaves it and closes it.
        closeRef.current();
      }
    };
    const onResize = () => closeRef.current();
    document.addEventListener("mousedown", onDown, true);
    document.addEventListener("keydown", onKey, true);
    window.addEventListener("resize", onResize);
    if (role === "menu") window.addEventListener("blur", onResize);
    return () => {
      document.removeEventListener("mousedown", onDown, true);
      document.removeEventListener("keydown", onKey, true);
      window.removeEventListener("resize", onResize);
      window.removeEventListener("blur", onResize);
    };
  }, [open, anchor, role]);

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
      onContextMenu={role === "menu" ? (e) => e.preventDefault() : undefined}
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
  anchor: MenuAnchor | null;
  align?: "start" | "end";
  label?: string;
}) {
  const listRef = useRef<HTMLDivElement>(null);
  const before = useFocusBefore(open);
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
                const back = backTo(anchor, before.current);
                onClose();
                back?.focus({ preventScroll: true });
                // After the menu is gone and the focus is back, so the action may move it.
                if (it.onSelect) setTimeout(it.onSelect, 0);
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
