// Pure helpers for the signal table of a PLC or I/O module: the rows of its editor, the
// checks before saving (the core checks the same again) and how values are shown.
// OWNER: ui-line.
import type { DeviceInfo, ProfileInfo, SignalArea, SignalData, SignalDef, SignalTable } from "../../api/types";

export const POLL_MS = { min: 20, max: 10_000, usual: 100 };
export const MAX_SIGNALS = 256;

export const AREAS: SignalArea[] = ["coil", "discreteInput", "holdingRegister", "inputRegister"];
export const REGISTER_DATA: SignalData[] = ["u16", "i16", "u32", "i32", "f32"];

const NAME = /^[A-Za-z][A-Za-z0-9_]{0,31}$/;

export const isBitArea = (area: SignalArea) => area === "coil" || area === "discreteInput";
/** Coils and holding registers can be written; the two input areas are read only. */
export const isWritable = (area: SignalArea) => area === "coil" || area === "holdingRegister";
const words = (data: SignalData) => (data === "u32" || data === "i32" || data === "f32" ? 2 : 1);

/** One row of the editor: what the user typed, not yet a signal. */
export interface SignalRow {
  key: number;
  name: string;
  area: SignalArea;
  address: string;
  data: SignalData;
  scale: string;
}

let nextKey = 1;

export function toRows(table: SignalTable | undefined): SignalRow[] {
  return (table?.signals ?? []).map((def) => ({
    key: nextKey++,
    name: def.name,
    area: def.area,
    address: String(def.address),
    data: isBitArea(def.area) ? "u16" : def.data === "bit" ? "u16" : def.data,
    scale: def.scale === undefined || def.scale === 1 ? "" : String(def.scale),
  }));
}

/** A new row after `rows`: the same area as the last one, at the next free address. */
export function newRow(rows: SignalRow[]): SignalRow {
  const last = rows[rows.length - 1];
  const area = last?.area ?? "discreteInput";
  const lastAddress = last ? parseAddress(last.address) : null;
  const step = last && !isBitArea(last.area) ? words(last.data) : 1;
  return {
    key: nextKey++,
    name: "",
    area,
    address: lastAddress === null ? "0" : String(Math.min(65535, lastAddress + step)),
    data: last?.data ?? "u16",
    scale: "",
  };
}

function parseAddress(text: string): number | null {
  const trimmed = text.trim();
  if (!/^\d{1,5}$/.test(trimmed)) return null;
  const value = Number(trimmed);
  return value <= 65535 ? value : null;
}

function parseScale(text: string): number | null {
  const cleaned = text.trim().replace(",", ".");
  if (cleaned === "") return 1;
  if (!/^[+-]?(\d+\.?\d*|\.\d+)$/.test(cleaned)) return null;
  const value = Number(cleaned);
  return Number.isFinite(value) && value !== 0 ? value : null;
}

/** What is wrong with a row, as an i18n key (`signals.error.<problem>`); null when fine. */
export function rowProblem(row: SignalRow, rows: SignalRow[]): string | null {
  const name = row.name.trim();
  if (!name) return "signals.error.name.empty";
  if (!NAME.test(name)) return "signals.error.name.invalid";
  if (name.toLowerCase() === "connected") return "signals.error.name.connected";
  if (name.toLowerCase() === "simulated") return "signals.error.name.simulated";
  if (rows.some((other) => other.key !== row.key && other.name.trim().toLowerCase() === name.toLowerCase())) {
    return "signals.error.name.twice";
  }
  const address = parseAddress(row.address);
  if (address === null) return "signals.error.address";
  if (!isBitArea(row.area) && address + words(row.data) > 65536) return "signals.error.address";
  if (!isBitArea(row.area) && parseScale(row.scale) === null) return "signals.error.scale";
  return null;
}

export function parsePollMs(text: string): number | null {
  const trimmed = text.trim();
  if (!/^\d{1,6}$/.test(trimmed)) return null;
  const value = Number(trimmed);
  return value >= POLL_MS.min && value <= POLL_MS.max ? value : null;
}

/** The table to save, or null while a row or the poll time is wrong. */
export function toTable(rows: SignalRow[], pollText: string, lowWordFirst: boolean): SignalTable | null {
  const pollMs = parsePollMs(pollText);
  if (pollMs === null || rows.length > MAX_SIGNALS) return null;
  const signals: SignalDef[] = [];
  for (const row of rows) {
    if (rowProblem(row, rows) !== null) return null;
    const bit = isBitArea(row.area);
    const scale = bit ? 1 : (parseScale(row.scale) ?? 1);
    signals.push({
      name: row.name.trim(),
      area: row.area,
      address: parseAddress(row.address) ?? 0,
      data: bit ? "bit" : row.data,
      ...(scale === 1 ? {} : { scale }),
    });
  }
  return { pollMs, lowWordFirst, signals };
}

/** True when some signal is 32 bits wide (only then the word order matters). */
export function hasWideSignal(rows: SignalRow[]): boolean {
  return rows.some((row) => !isBitArea(row.area) && words(row.data) === 2);
}

/** A value as it is shown: whole numbers plain, others with at most four decimals. */
export function valueText(value: number | undefined): string {
  if (value === undefined) return "—";
  if (Number.isInteger(value)) return String(value);
  return String(Math.round(value * 10_000) / 10_000);
}

/** A number typed for a register signal ("12", "0,5"); null when it is not a number. */
export function parseValue(text: string): number | null {
  const cleaned = text.trim().replace(",", ".");
  if (!/^[+-]?(\d+\.?\d*|\.\d+)$/.test(cleaned)) return null;
  const value = Number(cleaned);
  return Number.isFinite(value) ? value : null;
}

/** The address as PLC manuals often print it (holding register 0 = 40001). */
export function manualAddress(area: SignalArea, address: number): string {
  const base: Record<SignalArea, number> = { coil: 1, discreteInput: 10001, inputRegister: 30001, holdingRegister: 40001 };
  return String(base[area] + address);
}

/** Every signal of the project a button or the emergency stop can be wired to:
 *  the signals of its PLCs and I/O modules, and the digital inputs of its robots. */
export function knownSignals(devices: DeviceInfo[], profiles: ProfileInfo[]): string[] {
  const out: string[] = [];
  for (const device of devices) {
    const id = device.config.id;
    if (device.config.kind === "io") {
      for (const def of device.config.options.signals?.signals ?? []) out.push(`${id}.${def.name}`);
    } else if (device.config.kind === "robot") {
      const seen = device.state.robot?.inputs.filter((p) => !p.analog).map((p) => p.index);
      const count = profiles.find((p) => p.id === device.config.profile)?.digitalInputs ?? 0;
      const declared = Array.from({ length: count }, (_, index) => index);
      for (const index of seen && seen.length > 0 ? seen : declared) out.push(`${id}.I${index}`);
    }
  }
  return out;
}
