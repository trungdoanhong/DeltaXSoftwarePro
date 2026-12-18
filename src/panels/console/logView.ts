// Pure helpers of the console: which lines are shown, how a line is written out for the
// clipboard, row selection and the command history. OWNER: ui-core.
import type { CommandRecord, DeviceId, LogDir, LogLine } from "../../api/types";
import { formatTime } from "../../components/format";

export interface LogFilter {
  /** Only this device (plus lines that belong to no device); null = every device. */
  device: DeviceId | null;
  /** Lines the app sent on its own (handshakes, polling) are hidden unless asked for. */
  showSystem: boolean;
  /** Case-insensitive text to look for; empty = no filter. */
  text: string;
}

export function filterLog(lines: readonly LogLine[], filter: LogFilter): LogLine[] {
  const needle = filter.text.trim().toLowerCase();
  // Sequence numbers only grow. A line that does not is a repeat (it arrived both in the
  // first snapshot and as an event) and is shown once.
  let last = -Infinity;
  return lines.filter((line) => {
    if (line.seq <= last) return false;
    last = line.seq;
    if (filter.device != null && line.device != null && line.device !== filter.device) return false;
    if (!filter.showSystem && line.origin?.type === "system") return false;
    if (needle && !line.text.toLowerCase().includes(needle)) return false;
    return true;
  });
}

/** The sign in front of a line: sent, received, note, problem. */
export const DIR_MARK: Record<LogDir, string> = {
  tx: ">",
  rx: "<",
  info: "·",
  error: "!",
};

export interface LineFormat {
  timestamps: boolean;
  /** Name to print for a device, or null to leave the device out. */
  deviceName: ((id: DeviceId) => string) | null;
}

/** One log line as plain text (for the clipboard). */
export function formatLine(line: LogLine, format: LineFormat): string {
  const parts: string[] = [];
  if (format.timestamps) parts.push(formatTime(line.ts));
  if (format.deviceName && line.device != null) parts.push(format.deviceName(line.device));
  parts.push(DIR_MARK[line.dir]);
  parts.push(line.text);
  return parts.join(" ");
}

export function formatLines(lines: readonly LogLine[], format: LineFormat): string {
  return lines.map((line) => formatLine(line, format)).join("\n");
}

// ── row selection (by line sequence number, so it survives new lines arriving) ──

export interface RowSelection {
  seqs: ReadonlySet<number>;
  /** Where a shift-click range starts. */
  anchor: number | null;
}

export const NO_SELECTION: RowSelection = { seqs: new Set(), anchor: null };

export type SelectMode = "single" | "toggle" | "range";

export function selectRow(
  selection: RowSelection,
  lines: readonly LogLine[],
  seq: number,
  mode: SelectMode,
): RowSelection {
  if (mode === "toggle") {
    const seqs = new Set(selection.seqs);
    if (seqs.has(seq)) seqs.delete(seq);
    else seqs.add(seq);
    return { seqs, anchor: seq };
  }
  if (mode === "range" && selection.anchor != null) {
    const from = lines.findIndex((l) => l.seq === selection.anchor);
    const to = lines.findIndex((l) => l.seq === seq);
    if (from >= 0 && to >= 0) {
      const [start, end] = from <= to ? [from, to] : [to, from];
      return { seqs: new Set(lines.slice(start, end + 1).map((l) => l.seq)), anchor: selection.anchor };
    }
  }
  // A plain click selects just that row; clicking the only selected row clears it.
  if (selection.seqs.size === 1 && selection.seqs.has(seq)) return NO_SELECTION;
  return { seqs: new Set([seq]), anchor: seq };
}

/** The selected lines that are still shown, in log order. */
export function selectedLines(lines: readonly LogLine[], selection: RowSelection): LogLine[] {
  if (selection.seqs.size === 0) return [];
  return lines.filter((l) => selection.seqs.has(l.seq));
}

// ── command history (↑ / ↓ in the command line) ──

export class CommandHistory {
  private items: string[];
  /** Index of the entry being shown; `items.length` means "the line being typed". */
  private cursor: number;
  private draft = "";

  constructor(
    initial: string[] = [],
    private readonly limit = 200,
  ) {
    this.items = initial.slice(-limit);
    this.cursor = this.items.length;
  }

  list(): readonly string[] {
    return this.items;
  }

  /** Remember a sent command (consecutive repeats are kept once). */
  add(text: string) {
    const line = text.trim();
    if (line && this.items[this.items.length - 1] !== line) {
      this.items.push(line);
      if (this.items.length > this.limit) this.items.splice(0, this.items.length - this.limit);
    }
    this.cursor = this.items.length;
    this.draft = "";
  }

  /** ↑: the previous command, or null when there is none. `current` is what is typed now. */
  previous(current: string): string | null {
    if (this.cursor === 0) return null;
    if (this.cursor === this.items.length) this.draft = current;
    this.cursor -= 1;
    return this.items[this.cursor];
  }

  /** ↓: the next command; past the newest one, back to what was being typed. Null when already there. */
  next(): string | null {
    if (this.cursor >= this.items.length) return null;
    this.cursor += 1;
    return this.cursor === this.items.length ? this.draft : this.items[this.cursor];
  }

  /** The user edited the line: ↑ starts again from the newest command. */
  resetCursor() {
    this.cursor = this.items.length;
  }
}

/** A completed request alone is not evidence that the drive cleared its fault. */
export function driveResetConfirmed(device: DeviceId, record: Pick<CommandRecord, "device" | "state" | "text" | "replies">): boolean {
  return record.device === device && record.state === "done" && record.text === "M208" &&
    record.replies.some((line) => /^DriveFault:(ResetOK|None)$/.test(line.trim())) &&
    !record.replies.some((line) => line.trim() === "DriveFault:ResetFail");
}
