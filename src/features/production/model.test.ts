import { describe, expect, it } from "vitest";
import type { ProductionRun } from "../../api/types";
import {
  countText,
  duration,
  fieldToMinutes,
  minutesToField,
  offsetText,
  periodKinds,
  periodRange,
  periodText,
  runCount,
  when,
} from "./model";

/** A local time on 7 December 2026. */
const at = (hour: number, minute = 0, day = 7) => new Date(2026, 11, day, hour, minute).getTime();
const SHIFTS = [6 * 60, 14 * 60, 22 * 60];

describe("periods", () => {
  it("offers the shift only when the project has shifts", () => {
    expect(periodKinds([])).toEqual(["today", "yesterday", "week", "month"]);
    expect(periodKinds(SHIFTS)[0]).toBe("shift");
  });

  it("finds the shift of now", () => {
    expect(periodRange("shift", SHIFTS, at(9, 30))).toEqual({ kind: "shift", from: at(6), to: at(14), shift: 1 });
    expect(periodRange("shift", SHIFTS, at(14))).toEqual({ kind: "shift", from: at(14), to: at(22), shift: 2 });
    // The night shift runs over midnight, seen from either side of it.
    expect(periodRange("shift", SHIFTS, at(23))).toEqual({ kind: "shift", from: at(22), to: at(6, 0, 8), shift: 3 });
    expect(periodRange("shift", SHIFTS, at(2))).toEqual({ kind: "shift", from: at(22, 0, 6), to: at(6), shift: 3 });
  });

  it("makes one start a day a shift of a whole day", () => {
    expect(periodRange("shift", [7 * 60], at(12))).toEqual({ kind: "shift", from: at(7), to: at(7, 0, 8), shift: 1 });
    expect(periodRange("shift", [7 * 60], at(5))).toEqual({ kind: "shift", from: at(7, 0, 6), to: at(7), shift: 1 });
  });

  it("falls back to today without shifts", () => {
    expect(periodRange("shift", [], at(12))).toEqual({ kind: "today", from: at(0), to: at(0, 0, 8) });
  });

  it("cuts days at local midnight", () => {
    expect(periodRange("today", SHIFTS, at(9))).toEqual({ kind: "today", from: at(0), to: at(0, 0, 8) });
    expect(periodRange("yesterday", SHIFTS, at(9))).toEqual({ kind: "yesterday", from: at(0, 0, 6), to: at(0) });
    expect(periodRange("week", SHIFTS, at(9))).toEqual({ kind: "week", from: at(0, 0, 1), to: at(0, 0, 8) });
    const month = periodRange("month", SHIFTS, at(9));
    expect(month.from).toBe(new Date(2026, 10, 8).getTime());
  });

  it("writes a period the way a clock shows it", () => {
    expect(periodText(periodRange("shift", SHIFTS, at(9)))).toBe("7 Dec 06:00 – 14:00");
    expect(periodText(periodRange("shift", SHIFTS, at(23)))).toBe("7 Dec 22:00 – 8 Dec 06:00");
    expect(periodText(periodRange("today", SHIFTS, at(9)))).toBe("7 Dec");
    expect(periodText(periodRange("week", SHIFTS, at(9)))).toBe("1 Dec – 7 Dec");
  });

  it("shows the day of a moment only when the period has several", () => {
    expect(when(at(9, 5), periodRange("today", [], at(12)))).toBe("09:05:00");
    expect(when(at(9, 5), periodRange("week", [], at(12)))).toBe("7 Dec 09:05:00");
    expect(when(at(9, 5), periodRange("week", [], at(12)), false)).toBe("7 Dec 09:05");
    // A night shift touches two days.
    expect(when(at(23, 5), periodRange("shift", SHIFTS, at(23, 30)))).toBe("7 Dec 23:05:00");
  });
});

describe("texts", () => {
  it("writes a practice offset to a tenth of a millimetre", () => {
    expect(offsetText(5.04)).toBe("5.0");
    expect(offsetText(0.26)).toBe("0.3");
    expect(offsetText(null)).toBe("—");
    expect(offsetText(undefined)).toBe("—");
  });

  it("writes durations", () => {
    expect(duration(0)).toBe("0 s");
    expect(duration(45_400)).toBe("45 s");
    expect(duration(12 * 60_000 + 59_000)).toBe("12 min");
    expect(duration(2 * 3_600_000 + 5 * 60_000)).toBe("2 h 05 min");
  });

  it("writes counts", () => {
    expect(countText(null)).toBe("—");
    expect(countText(0)).toBe("0");
    expect(countText(1240)).toBe("1 240");
    expect(countText(1234567.891)).toBe("1 234 567.89");
    expect(countText(30.5)).toBe("30.5");
  });

  it("shows the whole count of a run only when the period cut it", () => {
    const run = { count: 180, countInRange: 61 } as ProductionRun;
    expect(runCount(run)).toEqual({ text: "61", whole: "180" });
    expect(runCount({ ...run, countInRange: 180 })).toEqual({ text: "180", whole: null });
    expect(runCount({ ...run, count: null, countInRange: null })).toEqual({ text: "—", whole: null });
  });

  it("reads and writes shift starts", () => {
    expect(minutesToField(6 * 60)).toBe("06:00");
    expect(minutesToField(22 * 60 + 30)).toBe("22:30");
    expect(fieldToMinutes("06:00")).toBe(360);
    expect(fieldToMinutes("6:05")).toBe(365);
    expect(fieldToMinutes("24:00")).toBeNull();
    expect(fieldToMinutes("12:60")).toBeNull();
    expect(fieldToMinutes("")).toBeNull();
  });
});
