// Pure helpers of the Production panel and the operator screen's totals: which period a
// choice means on the clock of this computer, and how times and counts read.
// OWNER: ui-production.
import type { Door, ProductionRun, RunEnd } from "../../api/types";
import { getLanguage } from "../../i18n";

export type PeriodKind = "shift" | "today" | "yesterday" | "week" | "month";

export interface Period {
  kind: PeriodKind;
  /** Included, ms since the epoch. */
  from: number;
  /** Excluded. */
  to: number;
  /** For a shift: its number in the day, from 1. */
  shift?: number;
}

const MINUTE = 60_000;

/** Midnight of the local day `days` after the day of `at`. */
function dayStart(at: number, days = 0): number {
  const d = new Date(at);
  return new Date(d.getFullYear(), d.getMonth(), d.getDate() + days).getTime();
}

/** A local time of the day `days` after the day of `at` (right over a clock change too). */
function timeOfDay(at: number, days: number, minutes: number): number {
  const d = new Date(at);
  return new Date(d.getFullYear(), d.getMonth(), d.getDate() + days, Math.floor(minutes / 60), minutes % 60).getTime();
}

/** The periods offered, in order. The shift comes first when the project has shifts. */
export function periodKinds(shifts: number[]): PeriodKind[] {
  const kinds: PeriodKind[] = ["today", "yesterday", "week", "month"];
  return shifts.length > 0 ? ["shift", ...kinds] : kinds;
}

/**
 * What `kind` means at `now`. `shifts` are the starts in minutes after midnight, in order.
 * The shift of now runs from its start to the next start (with one start a day: 24 hours);
 * before the first start of the day it is the last shift, which began yesterday.
 */
export function periodRange(kind: PeriodKind, shifts: number[], now: number): Period {
  switch (kind) {
    case "shift": {
      if (shifts.length === 0) return periodRange("today", shifts, now);
      const starts = shifts.map((m) => timeOfDay(now, 0, m));
      let index = -1;
      for (let i = 0; i < starts.length; i++) if (starts[i] <= now) index = i;
      if (index < 0) {
        // Before the first start today: the last shift of yesterday.
        const last = shifts.length - 1;
        return { kind, from: timeOfDay(now, -1, shifts[last]), to: starts[0], shift: last + 1 };
      }
      const to = index + 1 < starts.length ? starts[index + 1] : timeOfDay(now, 1, shifts[0]);
      return { kind, from: starts[index], to, shift: index + 1 };
    }
    case "today":
      return { kind, from: dayStart(now), to: dayStart(now, 1) };
    case "yesterday":
      return { kind, from: dayStart(now, -1), to: dayStart(now) };
    case "week":
      return { kind, from: dayStart(now, -6), to: dayStart(now, 1) };
    case "month":
      return { kind, from: dayStart(now, -29), to: dayStart(now, 1) };
  }
}

const pad = (n: number) => String(n).padStart(2, "0");

/** 06:00 */
export function clock(at: number): string {
  const d = new Date(at);
  return `${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

const MONTHS = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/** 7 Dec (English) or 7 thg 12 (Vietnamese): a month by name, so day and month cannot be swapped. */
export function dayMonth(at: number): string {
  const d = new Date(at);
  return getLanguage() === "vi" ? `${d.getDate()} thg ${d.getMonth() + 1}` : `${d.getDate()} ${MONTHS[d.getMonth()]}`;
}

/** When something happened: the time alone inside a one-day period, else with its day. */
export function when(at: number, period: Period, seconds = true): string {
  const d = new Date(at);
  const time = seconds ? `${clock(at)}:${pad(d.getSeconds())}` : clock(at);
  const oneDay = dayStart(period.from) === dayStart(period.to - 1);
  return oneDay ? time : `${dayMonth(at)} ${time}`;
}

/** The period in words of the clock: "07/12 06:00 – 14:00" or "01/12 – 07/12". */
export function periodText(period: Period): string {
  const lastDay = period.to - 1;
  if (period.kind === "shift") {
    const sameDay = dayStart(period.from) === dayStart(period.to);
    const end = sameDay ? clock(period.to) : `${dayMonth(period.to)} ${clock(period.to)}`;
    return `${dayMonth(period.from)} ${clock(period.from)} – ${end}`;
  }
  if (dayStart(period.from) === dayStart(lastDay)) return dayMonth(period.from);
  return `${dayMonth(period.from)} – ${dayMonth(lastDay)}`;
}

/** 45 s, 12 min, 2 h 05 min. */
export function duration(ms: number): string {
  const seconds = Math.max(0, Math.round(ms / 1000));
  if (seconds < 60) return `${seconds} s`;
  const minutes = Math.floor(seconds / 60);
  if (minutes < 60) return `${minutes} min`;
  return `${Math.floor(minutes / 60)} h ${pad(minutes % 60)} min`;
}

/** A count with thin spaces between thousands; at most two decimals. */
export function countText(value: number | null): string {
  if (value === null) return "—";
  const rounded = Math.round(value * 100) / 100;
  const [whole, fraction] = String(Math.abs(rounded)).split(".");
  const grouped = whole.replace(/\B(?=(\d{3})+(?!\d))/g, " ");
  return `${rounded < 0 ? "-" : ""}${grouped}${fraction ? `.${fraction}` : ""}`;
}

/** A practice run's mean offset is worth a look from this far off the parts' centres, mm. */
export const PRACTICE_OFFSET_WARN_MM = 2;

/** A mean offset, mm, to one decimal ("—": no part taken). */
export function offsetText(mm: number | null | undefined): string {
  return mm === null || mm === undefined ? "—" : (Math.round(mm * 10) / 10).toFixed(1);
}

/** What a run's count cell shows: the part made in the period, and the whole when it differs. */
export function runCount(run: ProductionRun): { text: string; whole: string | null } {
  if (run.count === null) return { text: "—", whole: null };
  const inRange = run.countInRange ?? run.count;
  const differs = Math.abs(inRange - run.count) > 1e-9;
  return { text: countText(inRange), whole: differs ? countText(run.count) : null };
}

/** How long a run has run (to `now` while it runs). */
export function runTime(run: ProductionRun, now: number): number {
  return Math.max(0, (run.endedAt ?? now) - run.startedAt);
}

/** i18n key of how a run ended. */
export function endKey(end: RunEnd | null): string {
  return END_KEYS[end ?? "running"];
}

const END_KEYS: Record<RunEnd | "running", string> = {
  running: "production.end.running",
  finished: "production.end.finished",
  stopped: "production.end.stopped",
  halted: "production.end.halted",
  failed: "production.end.failed",
  fault: "production.end.fault",
  interrupted: "production.end.interrupted",
  changeover: "production.end.changeover",
};

/** Colour tone of that ending. */
export function endTone(end: RunEnd | null): "run" | "ok" | "idle" | "warn" | "bad" {
  switch (end) {
    case null:
      return "run";
    case "finished":
      return "ok";
    case "stopped":
    case "interrupted":
    case "changeover":
      return "idle";
    case "halted":
      return "warn";
    case "failed":
    case "fault":
      return "bad";
  }
}

/** i18n key of a door. */
export function doorKey(door: Door): string {
  return DOOR_KEYS[door];
}

const DOOR_KEYS: Record<Door, string> = {
  operator: "production.door.operator",
  app: "production.door.app",
  ai: "production.door.ai",
  remote: "production.door.remote",
  system: "production.door.system",
  plc: "production.door.plc",
  button: "production.door.button",
  plugin: "production.door.plugin",
};

/** Minutes after midnight ↔ the text of a time field ("06:00"). */
export function minutesToField(minutes: number): string {
  return `${pad(Math.floor(minutes / 60))}:${pad(minutes % 60)}`;
}

export function fieldToMinutes(text: string): number | null {
  const match = /^(\d{1,2}):(\d{2})$/.exec(text.trim());
  if (!match) return null;
  const minutes = Number(match[1]) * 60 + Number(match[2]);
  return Number(match[1]) < 24 && Number(match[2]) < 60 ? minutes : null;
}

/** Offset of this computer's clock from UTC at `at`, minutes east. */
export function utcOffsetMin(at: number): number {
  return -new Date(at).getTimezoneOffset();
}

export { MINUTE };
