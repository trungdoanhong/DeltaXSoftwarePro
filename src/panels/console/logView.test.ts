import { describe, expect, it } from "vitest";
import type { CommandOrigin, LogDir, LogLine } from "../../api/types";
import {
  CommandHistory,
  NO_SELECTION,
  driveResetConfirmed,
  filterLog,
  formatLine,
  formatLines,
  selectRow,
  selectedLines,
} from "./logView";

let seq = 0;
function line(text: string, dir: LogDir = "rx", device: string | null = "robot0", origin: CommandOrigin | null = null): LogLine {
  seq += 1;
  return { seq, ts: new Date(2026, 0, 2, 14, 3, 27, 482).getTime(), device, dir, text, origin, command: null };
}

const sample = () => {
  seq = 0;
  return [
    line("IsDelta", "tx", "robot0", { type: "system" }),
    line("YesDelta", "rx", "robot0", { type: "system" }),
    line("G28", "tx", "robot0", { type: "manual" }),
    line("Ok", "rx", "robot0", { type: "manual" }),
    line("M310 2", "tx", "conveyor0", { type: "script", program: "sort" }),
    line("Fault reset by the operator", "info", null),
  ];
};

describe("filterLog", () => {
  it("hides what the app sent on its own unless asked", () => {
    const lines = sample();
    expect(filterLog(lines, { device: null, showSystem: false, text: "" }).map((l) => l.text)).toEqual([
      "G28",
      "Ok",
      "M310 2",
      "Fault reset by the operator",
    ]);
    expect(filterLog(lines, { device: null, showSystem: true, text: "" })).toHaveLength(6);
  });

  it("keeps one device's lines and the lines that belong to no device", () => {
    const shown = filterLog(sample(), { device: "robot0", showSystem: true, text: "" });
    expect(shown.map((l) => l.text)).toEqual(["IsDelta", "YesDelta", "G28", "Ok", "Fault reset by the operator"]);
  });

  it("matches text without caring about case", () => {
    const shown = filterLog(sample(), { device: null, showSystem: true, text: "  delta " });
    expect(shown.map((l) => l.text)).toEqual(["IsDelta", "YesDelta"]);
  });

  it("shows a line once when it arrived twice", () => {
    const lines = sample();
    const twice = [...lines, ...lines.slice(2), line("M03")];
    const shown = filterLog(twice, { device: null, showSystem: true, text: "" });
    expect(shown.map((l) => l.seq)).toEqual([1, 2, 3, 4, 5, 6, 7]);
  });

  it("returns a copy, never the live buffer", () => {
    const lines = sample();
    expect(filterLog(lines, { device: null, showSystem: true, text: "" })).not.toBe(lines);
  });
});

describe("formatLine", () => {
  const names = (id: string) => (id === "robot0" ? "Delta X 3" : id);

  it("writes time, device, direction and text", () => {
    const [tx, rx] = sample().slice(2);
    expect(formatLine(tx, { timestamps: true, deviceName: names })).toBe("14:03:27.482 Delta X 3 > G28");
    expect(formatLine(rx, { timestamps: false, deviceName: null })).toBe("< Ok");
  });

  it("leaves the device out for lines that have none", () => {
    const note = sample()[5];
    expect(formatLine(note, { timestamps: false, deviceName: names })).toBe("· Fault reset by the operator");
  });

  it("joins lines with newlines", () => {
    const lines = sample().slice(2, 4);
    expect(formatLines(lines, { timestamps: false, deviceName: null })).toBe("> G28\n< Ok");
  });
});

describe("row selection", () => {
  it("selects one row, and clears it when clicked again", () => {
    const lines = sample();
    const one = selectRow(NO_SELECTION, lines, 3, "single");
    expect([...one.seqs]).toEqual([3]);
    expect(selectRow(one, lines, 3, "single").seqs.size).toBe(0);
    expect([...selectRow(one, lines, 5, "single").seqs]).toEqual([5]);
  });

  it("extends a range from the anchor in either direction", () => {
    const lines = sample();
    const anchor = selectRow(NO_SELECTION, lines, 4, "single");
    expect([...selectRow(anchor, lines, 6, "range").seqs]).toEqual([4, 5, 6]);
    expect([...selectRow(anchor, lines, 2, "range").seqs]).toEqual([2, 3, 4]);
  });

  it("toggles single rows", () => {
    const lines = sample();
    let selection = selectRow(NO_SELECTION, lines, 1, "toggle");
    selection = selectRow(selection, lines, 4, "toggle");
    selection = selectRow(selection, lines, 1, "toggle");
    expect([...selection.seqs]).toEqual([4]);
  });

  it("returns the selected lines that are still shown, in log order", () => {
    const lines = sample();
    const selection = { seqs: new Set([5, 2, 99]), anchor: 2 };
    expect(selectedLines(lines, selection).map((l) => l.seq)).toEqual([2, 5]);
    expect(selectedLines(lines, NO_SELECTION)).toEqual([]);
  });
});

describe("CommandHistory", () => {
  it("walks back and forward and returns to what was being typed", () => {
    const history = new CommandHistory();
    history.add("G28");
    history.add("Position");
    expect(history.previous("G01 X")).toBe("Position");
    expect(history.previous("ignored")).toBe("G28");
    expect(history.previous("ignored")).toBeNull();
    expect(history.next()).toBe("Position");
    expect(history.next()).toBe("G01 X");
    expect(history.next()).toBeNull();
  });

  it("keeps consecutive repeats once and ignores empty lines", () => {
    const history = new CommandHistory();
    history.add("G28");
    history.add(" G28 ");
    history.add("   ");
    history.add("M03");
    history.add("G28");
    expect(history.list()).toEqual(["G28", "M03", "G28"]);
  });

  it("forgets the oldest commands past its limit", () => {
    const history = new CommandHistory(["a", "b", "c"], 3);
    history.add("d");
    expect(history.list()).toEqual(["b", "c", "d"]);
  });

  it("starts from the newest command again after an edit", () => {
    const history = new CommandHistory(["G28", "Position"]);
    expect(history.previous("")).toBe("Position");
    expect(history.previous("")).toBe("G28");
    history.resetCursor();
    expect(history.previous("typed")).toBe("Position");
  });
});

describe("driveResetConfirmed", () => {
  const record = { device: "arm", text: "M208", state: "done" as const, replies: ["DriveFault:ResetOK"] };

  it("requires a positive reply from the selected drive reset", () => {
    expect(driveResetConfirmed("arm", record)).toBe(true);
    expect(driveResetConfirmed("arm", { ...record, replies: ["DriveFault:None"] })).toBe(true);
    expect(driveResetConfirmed("other", record)).toBe(false);
    expect(driveResetConfirmed("arm", { ...record, text: "M209" })).toBe(false);
    expect(driveResetConfirmed("arm", { ...record, state: "failed" })).toBe(false);
    for (const replies of [[], ["OK"], ["DriveFault:ResetFail"], ["DriveFault:ResetOK", "DriveFault:ResetFail"]]) {
      expect(driveResetConfirmed("arm", { ...record, replies })).toBe(false);
    }
  });
});
