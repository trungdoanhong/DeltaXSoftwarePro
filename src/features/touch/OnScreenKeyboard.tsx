// The app's own on-screen keyboard, in touch mode: a touch panel types into any field of the
// app without the system's keyboard (which a browser on a board computer may never show).
// Numbers get a number pad, text the full keyboard. Its keys never take the focus from the
// field, and it has no Esc key: Esc is STOP. OWNER: ui-touch.
import { useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import {
  IconArrowBigUp,
  IconArrowBigUpFilled,
  IconArrowBigUpLines,
  IconBackspace,
  IconCornerDownLeft,
  IconKeyboardHide,
} from "@tabler/icons-react";
import { useT } from "../../i18n";
import { deleteBack, keyboardFor, numberRows, textRows, typeText, type FieldState, type KeyboardKind, type OskKey } from "./model";
import { useTouch } from "./touchStore";
import "./touch.css";

type Field = HTMLInputElement | HTMLTextAreaElement;
type Shift = "off" | "once" | "lock";

/** Two taps on Shift this close together lock the capitals. */
const SHIFT_LOCK_MS = 400;
/** The field's own inputmode while the system keyboard is told to stay away. */
const SAVED_MODE = "oskInputmode";

function isField(el: Element | null): el is Field {
  return el instanceof HTMLInputElement || el instanceof HTMLTextAreaElement;
}

function kindOf(el: Field): KeyboardKind | null {
  const saved = el.dataset[SAVED_MODE];
  return keyboardFor({
    tag: el.tagName,
    type: el instanceof HTMLInputElement ? el.type : "",
    inputMode: saved !== undefined ? saved || null : el.getAttribute("inputmode"),
    readOnly: el.readOnly,
    disabled: el.disabled,
    optedOut: el.closest('[data-osk="off"]') !== null,
  });
}

/** inputmode="none" keeps a phone's or a tablet's own keyboard from covering this one. */
function silenceSystemKeyboard(el: Field) {
  if (el.dataset[SAVED_MODE] !== undefined) return;
  el.dataset[SAVED_MODE] = el.getAttribute("inputmode") ?? "";
  el.setAttribute("inputmode", "none");
}

function restoreSystemKeyboard(el: Element) {
  if (!isField(el)) return;
  const saved = el.dataset[SAVED_MODE];
  if (saved === undefined) return;
  if (saved === "") el.removeAttribute("inputmode");
  else el.setAttribute("inputmode", saved);
  delete el.dataset[SAVED_MODE];
}

/** The nearest box around `el` that scrolls up and down, if any. */
function scroller(el: Element): HTMLElement | null {
  for (let at = el.parentElement; at; at = at.parentElement) {
    const overflow = getComputedStyle(at).overflowY;
    if (overflow === "auto" || overflow === "scroll") return at;
  }
  return null;
}

/** Changes the field as typing would, so React's onChange sees it like any other input. */
function write(el: Field, edit: (field: FieldState) => FieldState) {
  const value = el.value;
  let start = value.length;
  let end = value.length;
  try {
    if (el.selectionStart !== null) {
      start = el.selectionStart;
      end = el.selectionEnd ?? start;
    }
  } catch {
    // A number field has no selection: type at the end.
  }
  const next = edit({ value, start, end });
  if (next.value === value) return;
  const proto = el instanceof HTMLTextAreaElement ? HTMLTextAreaElement.prototype : HTMLInputElement.prototype;
  Object.getOwnPropertyDescriptor(proto, "value")?.set?.call(el, next.value);
  el.dispatchEvent(new Event("input", { bubbles: true }));
  try {
    el.setSelectionRange(next.start, next.end);
  } catch {
    // No selection to put back on a number field.
  }
}

/** Enter as a keyboard's: the field's own handler first, then its form, else the keys go away. */
function enter(el: Field): boolean {
  const event = new KeyboardEvent("keydown", { key: "Enter", code: "Enter", bubbles: true, cancelable: true });
  if (!el.dispatchEvent(event)) return true;
  if (el instanceof HTMLTextAreaElement) {
    write(el, (f) => typeText(f, "\n", el.maxLength));
    return true;
  }
  if (el.form) {
    el.form.requestSubmit();
    return true;
  }
  return false;
}

export function OnScreenKeyboard() {
  const t = useT();
  const active = useTouch((s) => s.active);
  const [target, setTarget] = useState<Field | null>(null);
  const [kind, setKind] = useState<KeyboardKind | null>(null);
  const [hidden, setHidden] = useState(false);
  const [page, setPage] = useState<"letters" | "symbols">("letters");
  const [shift, setShift] = useState<Shift>("off");
  const lastShift = useRef(0);
  const box = useRef<HTMLDivElement>(null);

  // Follow the focus: a field that takes it brings the keyboard up.
  useEffect(() => {
    if (!active) {
      setTarget(null);
      return;
    }
    const show = (el: Element | null) => {
      if (!isField(el)) return setTarget(null);
      const needs = kindOf(el);
      if (!needs) return setTarget(null);
      silenceSystemKeyboard(el);
      setTarget(el);
      setKind(needs);
      setHidden(false);
      setPage("letters");
      setShift("off");
    };
    const onFocusIn = (e: FocusEvent) => show(e.target as Element | null);
    const onFocusOut = (e: FocusEvent) => {
      const el = e.target as Element;
      const next = e.relatedTarget as Node | null;
      // A key that took the focus after all gives it straight back.
      if (next && box.current?.contains(next) && isField(el)) {
        el.focus({ preventScroll: true });
        return;
      }
      restoreSystemKeyboard(el);
      setTimeout(() => {
        if (!isField(document.activeElement)) setTarget(null);
      }, 0);
    };
    // Tapping the field again brings hidden keys back.
    const onPointerDown = (e: PointerEvent) => {
      if (e.target === document.activeElement && isField(e.target as Element)) setHidden(false);
    };
    document.addEventListener("focusin", onFocusIn);
    document.addEventListener("focusout", onFocusOut);
    document.addEventListener("pointerdown", onPointerDown, true);
    show(document.activeElement);
    return () => {
      document.removeEventListener("focusin", onFocusIn);
      document.removeEventListener("focusout", onFocusOut);
      document.removeEventListener("pointerdown", onPointerDown, true);
      if (document.activeElement) restoreSystemKeyboard(document.activeElement);
    };
  }, [active]);

  // A field taken off the page (its dialog closed) may not say so with a focusout.
  useEffect(() => {
    if (!target) return;
    const observer = new MutationObserver(() => {
      if (!target.isConnected) setTarget(null);
    });
    observer.observe(document.body, { childList: true, subtree: true });
    return () => observer.disconnect();
  }, [target]);

  const shown = active && target !== null && kind !== null && !hidden;

  // Room for the keys: dialogs centre above them, and the field stays in sight.
  useEffect(() => {
    const root = document.documentElement;
    const el = box.current;
    if (!shown || !el || !target) return;
    // The box the field scrolls in gets room below its end, so a field low on the page can
    // come up above the keys.
    const scroll = scroller(target);
    const padding = scroll?.style.paddingBottom ?? "";
    const base = scroll ? parseFloat(getComputedStyle(scroll).paddingBottom) || 0 : 0;
    const place = () => {
      const height = Math.ceil(el.getBoundingClientRect().height);
      root.style.setProperty("--osk-h", `${height}px`);
      if (scroll) scroll.style.paddingBottom = `${base + height}px`;
      const field = target.getBoundingClientRect();
      if (field.bottom > window.innerHeight - height) target.scrollIntoView({ block: "center" });
    };
    root.dataset.osk = "";
    place();
    const observer = new ResizeObserver(place);
    observer.observe(el);
    return () => {
      observer.disconnect();
      delete root.dataset.osk;
      root.style.removeProperty("--osk-h");
      if (scroll) scroll.style.paddingBottom = padding;
    };
  }, [shown, target, kind]);

  if (!shown || !target || !kind) return null;

  const press = (key: OskKey) => {
    switch (key.kind) {
      case "char":
        write(target, (f) => typeText(f, key.text, target.maxLength));
        if (shift === "once") setShift("off");
        break;
      case "space":
        write(target, (f) => typeText(f, " ", target.maxLength));
        break;
      case "back":
        write(target, deleteBack);
        break;
      case "shift": {
        const now = Date.now();
        if (shift === "once" && now - lastShift.current < SHIFT_LOCK_MS) setShift("lock");
        else setShift(shift === "off" ? "once" : "off");
        lastShift.current = now;
        break;
      }
      case "symbols":
        setPage("symbols");
        break;
      case "letters":
        setPage("letters");
        break;
      case "enter":
        if (!enter(target)) setHidden(true);
        break;
      case "hide":
        setHidden(true);
        break;
    }
  };

  const rows = kind === "text" ? textRows(page, shift !== "off") : numberRows(kind === "number");

  const label = (key: OskKey) => {
    switch (key.kind) {
      case "char":
        return key.text;
      case "back":
        return <IconBackspace size={24} aria-hidden />;
      case "shift":
        return shift === "lock" ? (
          <IconArrowBigUpLines size={24} aria-hidden />
        ) : shift === "once" ? (
          <IconArrowBigUpFilled size={24} aria-hidden />
        ) : (
          <IconArrowBigUp size={24} aria-hidden />
        );
      case "symbols":
        return "?123";
      case "letters":
        return "ABC";
      case "space":
        return t("touch.key.space");
      case "enter":
        return <IconCornerDownLeft size={24} aria-hidden />;
      case "hide":
        return <IconKeyboardHide size={24} aria-hidden />;
    }
  };

  const name = (key: OskKey): string | undefined => {
    switch (key.kind) {
      case "back":
        return t("touch.key.back");
      case "shift":
        return t(shift === "lock" ? "touch.key.capsOn" : "touch.key.shift");
      case "symbols":
        return t("touch.key.symbols");
      case "letters":
        return t("touch.key.letters");
      case "enter":
        return t("touch.key.enter");
      case "hide":
        return t("touch.key.hide");
      default:
        return undefined;
    }
  };

  return createPortal(
    <div
      ref={box}
      className={`osk osk-${kind === "text" ? "text" : "number"}`}
      role="group"
      aria-label={t("touch.keyboard")}
      // The field keeps the focus: no key of this keyboard takes it.
      onPointerDown={(e) => e.preventDefault()}
      onMouseDown={(e) => e.preventDefault()}
    >
      {rows.map((row, r) => (
        <div key={r} className="osk-row">
          {row.map((key, k) => (
            <button
              key={`${r}-${k}`}
              type="button"
              tabIndex={-1}
              className={`osk-key osk-${key.kind}${key.kind === "shift" && shift !== "off" ? " is-on" : ""}`}
              aria-label={name(key)}
              title={name(key)}
              onClick={() => press(key)}
            >
              {label(key)}
            </button>
          ))}
        </div>
      ))}
    </div>,
    document.body,
  );
}
