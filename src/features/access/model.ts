// Small pure helpers of the Access page. OWNER: ui-access.
import type { DeviceGrant } from "../../api/types";

/** A paired device's extra rights, in the order they are shown and kept. */
export const DEVICE_GRANTS: readonly DeviceGrant[] = ["jog", "outputs", "motors", "teach", "link", "programs"];

/** The rights after one switch: the others need Jog, so they go with it. */
export function withGrant(grants: readonly DeviceGrant[], grant: DeviceGrant, on: boolean): DeviceGrant[] {
  if (grant === "jog" && !on) return [];
  return DEVICE_GRANTS.filter((g) => (g === grant ? on : grants.includes(g)));
}

/** Shortest and longest engineer password, in characters (the core checks the same). */
export const PASSWORD_CHARS = { min: 6, max: 128 };

export type PasswordProblem = "short" | "long" | "different";

/** Why a new password (typed twice) cannot be saved yet; null when it can. */
export function passwordProblem(next: string, again: string): PasswordProblem | null {
  const chars = [...next].length;
  if (chars < PASSWORD_CHARS.min) return "short";
  if (chars > PASSWORD_CHARS.max) return "long";
  return next === again ? null : "different";
}

/** "123456" → "123 456": easier to read across a room and to type. */
export function codeInGroups(code: string): string {
  return code.replace(/(\d{3})(?=\d)/g, "$1 ");
}

/** Digits in a pairing code. */
export const CODE_DIGITS = 6;

/** The code in the link a scanned picture opens (`/?pair#pair=123456`), or null. */
export function codeInLink(hash: string): string | null {
  return /^#pair=(\d{6})$/.exec(hash)?.[1] ?? null;
}

/** The page's address without what the scanned link added, so that a bookmark of it stays good. */
export function withoutPairing(href: string): string {
  const url = new URL(href);
  url.searchParams.delete("pair");
  if (codeInLink(url.hash)) url.hash = "";
  return url.pathname + url.search + url.hash;
}

/** A key of the pairing screen's own number pad: a digit, the last digit off, or all off. */
export type PadKey = "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "back" | "clear";

/** The code after a key of the number pad: a seventh digit is not taken. */
export function pressPadKey(code: string, key: PadKey): string {
  if (key === "back") return code.slice(0, -1);
  if (key === "clear") return "";
  return code.length < CODE_DIGITS ? code + key : code;
}

/** What is left of a pairing code: "4:07". */
export function timeLeft(ms: number): string {
  const seconds = Math.max(0, Math.ceil(ms / 1000));
  return `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, "0")}`;
}

type T = (key: string, vars?: Record<string, string | number>) => string;

/** How long ago something happened, in words: "just now", "5 min ago", "3 days ago". */
export function whenText(ts: number, now: number, t: T): string {
  const minutes = Math.floor(Math.max(0, now - ts) / 60_000);
  if (minutes < 1) return t("access.when.now");
  if (minutes < 60) return t("access.when.minutes", { n: minutes });
  const hours = Math.floor(minutes / 60);
  if (hours < 24) return t("access.when.hours", { n: hours });
  return t("access.when.days", { n: Math.floor(hours / 24) });
}
