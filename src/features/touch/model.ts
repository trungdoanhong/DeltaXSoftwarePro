// Pure helpers of touch mode and the app's own on-screen keyboard. OWNER: ui-touch.

/** Touch mode as chosen on this screen: follow the screen, always, or never. */
export type TouchChoice = "auto" | "on" | "off";

export const TOUCH_CHOICES: TouchChoice[] = ["auto", "on", "off"];

/** Whether touch mode is on: "auto" follows whether the screen can be touched. */
export function touchActive(choice: TouchChoice, touchScreen: boolean): boolean {
  return choice === "on" || (choice === "auto" && touchScreen);
}

/** A stored choice, or "auto" for anything else (nothing stored, an older value). */
export function parseChoice(stored: string | null | undefined): TouchChoice {
  return TOUCH_CHOICES.includes(stored as TouchChoice) ? (stored as TouchChoice) : "auto";
}

/** Which keys a field needs: numbers (with a sign and a point), whole digits, or the full keyboard. */
export type KeyboardKind = "number" | "digits" | "text";

/** What a field looks like to the keyboard, read off the element. */
export interface FieldTraits {
  tag: string;
  type: string;
  inputMode: string | null;
  readOnly: boolean;
  disabled: boolean;
  /** Inside an element marked data-osk="off" (it brings its own keys). */
  optedOut: boolean;
}

const TEXT_TYPES = ["", "text", "password", "search", "email", "url"];

/** The keys a field needs, or null when the on-screen keyboard leaves it alone. */
export function keyboardFor(field: FieldTraits): KeyboardKind | null {
  if (field.readOnly || field.disabled || field.optedOut) return null;
  const tag = field.tag.toLowerCase();
  if (tag === "textarea") return "text";
  if (tag !== "input") return null;
  const type = field.type.toLowerCase();
  if (type === "number") return "number";
  if (type === "tel") return "digits";
  if (!TEXT_TYPES.includes(type)) return null;
  if (field.inputMode === "decimal") return "number";
  return field.inputMode === "numeric" ? "digits" : "text";
}

/** A field's text and its selection (start = end: the caret). */
export interface FieldState {
  value: string;
  start: number;
  end: number;
}

/** The field after typing `text` over the selection; unchanged when it would pass `maxLength`. */
export function typeText(field: FieldState, text: string, maxLength = -1): FieldState {
  const value = field.value.slice(0, field.start) + text + field.value.slice(field.end);
  if (maxLength >= 0 && [...value].length > maxLength) return field;
  const caret = field.start + text.length;
  return { value, start: caret, end: caret };
}

/** The field after Backspace: the selection goes, or the character before the caret. */
export function deleteBack(field: FieldState): FieldState {
  if (field.start !== field.end) return typeText(field, "");
  if (field.start === 0) return field;
  // A character outside the basic plane is two UTF-16 units: take both.
  const before = field.value.slice(0, field.start);
  const last = [...before].pop() ?? "";
  const at = field.start - last.length;
  return { value: field.value.slice(0, at) + field.value.slice(field.end), start: at, end: at };
}

/** One key of the on-screen keyboard. */
export type OskKey =
  | { kind: "char"; text: string }
  | { kind: "back" }
  | { kind: "shift" }
  | { kind: "symbols" }
  | { kind: "letters" }
  | { kind: "space" }
  | { kind: "enter" }
  | { kind: "hide" };

const chars = (row: string): OskKey[] => [...row].map((text) => ({ kind: "char", text }));

/** The rows of the full keyboard: letters (lower or upper case) or symbols. */
export function textRows(page: "letters" | "symbols", upper: boolean): OskKey[][] {
  if (page === "symbols") {
    return [
      chars("1234567890"),
      chars("!@#$%^&*()"),
      chars("-_=+[]{};:"),
      [...chars("'\"/\\|~`<>?"), { kind: "back" }],
      [{ kind: "letters" }, ...chars(","), { kind: "space" }, ...chars("."), { kind: "enter" }, { kind: "hide" }],
    ];
  }
  const letters = (row: string) => chars(upper ? row.toUpperCase() : row);
  return [
    chars("1234567890"),
    letters("qwertyuiop"),
    letters("asdfghjkl"),
    [{ kind: "shift" }, ...letters("zxcvbnm"), { kind: "back" }],
    [{ kind: "symbols" }, ...chars(","), { kind: "space" }, ...chars("."), { kind: "enter" }, { kind: "hide" }],
  ];
}

/**
 * The rows of the number pad (four columns). A field of whole numbers (a code, a PIN) gets no
 * minus sign and no decimal point.
 */
export function numberRows(decimal: boolean): OskKey[][] {
  return [
    [...chars("789"), { kind: "back" }],
    [...chars("456"), ...(decimal ? chars("-") : [])],
    [...chars("123"), ...(decimal ? chars(".") : [])],
    [{ kind: "hide" }, ...chars("0"), { kind: "enter" }],
  ];
}
