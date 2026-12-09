// Files that carry work between computers: pure, tested in `learn.test.ts`.
//
//   .dxlearn  a training package: the pictures, their labels and how to train, made where the
//             pictures were collected and opened in Delta X Learn on the computer that trains
//   .dxmodel  a trained version and what is known about it, brought back to where it is used
//
// Both are zip files with their entries stored as they are (JPEG and model files do not
// shrink), so any unzip tool opens them too.

import { parseLabels, type Kind, type Labels } from "./labels";
import type { Version } from "./models";

export const PACKAGE_FORMAT = "deltax-learn-package/1";
export const MODEL_FORMAT = "deltax-learn-model/1";

// ───────────────────────────── zip ─────────────────────────────

const CRC_TABLE = (() => {
  const table = new Uint32Array(256);
  for (let n = 0; n < 256; n++) {
    let c = n;
    for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
    table[n] = c >>> 0;
  }
  return table;
})();

export function crc32(bytes: Uint8Array): number {
  let c = 0xffffffff;
  for (let i = 0; i < bytes.length; i++) c = CRC_TABLE[(c ^ bytes[i]) & 0xff] ^ (c >>> 8);
  return (c ^ 0xffffffff) >>> 0;
}

const MAX_ZIP = 0xffffffff;

/** DOS date and time of a zip entry. */
function dosTime(at: number): [number, number] {
  const d = new Date(at);
  const time = (d.getHours() << 11) | (d.getMinutes() << 5) | Math.floor(d.getSeconds() / 2);
  const date = (Math.max(0, d.getFullYear() - 1980) << 9) | ((d.getMonth() + 1) << 5) | d.getDate();
  return [time, date];
}

/**
 * A zip written in pieces: `add` gives the bytes of one entry to append to the file, `finish`
 * the bytes that close it. Entries are stored, not compressed; names are UTF-8.
 */
export class ZipWriter {
  private offset = 0;
  private central: Uint8Array[] = [];
  private count = 0;

  constructor(private readonly at: number = Date.now()) {}

  add(name: string, data: Uint8Array): Uint8Array {
    const nameBytes = new TextEncoder().encode(name);
    const crc = crc32(data);
    const [time, date] = dosTime(this.at);
    if (this.offset + 30 + nameBytes.length + data.length > MAX_ZIP) throw new Error("a package is at most 4 GB");
    const local = new Uint8Array(30 + nameBytes.length + data.length);
    const l = new DataView(local.buffer);
    l.setUint32(0, 0x04034b50, true);
    l.setUint16(4, 20, true);
    l.setUint16(6, 0x0800, true); // UTF-8 names
    l.setUint16(8, 0, true); // stored
    l.setUint16(10, time, true);
    l.setUint16(12, date, true);
    l.setUint32(14, crc, true);
    l.setUint32(18, data.length, true);
    l.setUint32(22, data.length, true);
    l.setUint16(26, nameBytes.length, true);
    l.setUint16(28, 0, true);
    local.set(nameBytes, 30);
    local.set(data, 30 + nameBytes.length);

    const entry = new Uint8Array(46 + nameBytes.length);
    const c = new DataView(entry.buffer);
    c.setUint32(0, 0x02014b50, true);
    c.setUint16(4, 20, true);
    c.setUint16(6, 20, true);
    c.setUint16(8, 0x0800, true);
    c.setUint16(10, 0, true);
    c.setUint16(12, time, true);
    c.setUint16(14, date, true);
    c.setUint32(16, crc, true);
    c.setUint32(20, data.length, true);
    c.setUint32(24, data.length, true);
    c.setUint16(28, nameBytes.length, true);
    c.setUint32(42, this.offset, true);
    entry.set(nameBytes, 46);
    this.central.push(entry);
    this.count++;
    this.offset += local.length;
    return local;
  }

  finish(): Uint8Array {
    const size = this.central.reduce((n, e) => n + e.length, 0);
    const out = new Uint8Array(size + 22);
    let at = 0;
    for (const e of this.central) {
      out.set(e, at);
      at += e.length;
    }
    const end = new DataView(out.buffer, size);
    end.setUint32(0, 0x06054b50, true);
    end.setUint16(8, this.count, true);
    end.setUint16(10, this.count, true);
    end.setUint32(12, size, true);
    end.setUint32(16, this.offset, true);
    return out;
  }
}

/** Where a zip is read from: a picked file in the page, bytes in the tests. */
export interface Source {
  size: number;
  read(start: number, end: number): Promise<Uint8Array>;
}

export const bytesSource = (bytes: Uint8Array): Source => ({ size: bytes.length, read: async (s, e) => bytes.slice(s, e) });

export interface ZipEntry {
  name: string;
  /** Where its local header starts. */
  header: number;
  size: number;
  crc: number;
}

/** The entries of a zip, from its central directory. Stored entries only. */
export async function readZip(source: Source): Promise<ZipEntry[]> {
  const tail = Math.min(source.size, 22 + 0xffff);
  const end = await source.read(source.size - tail, source.size);
  let at = -1;
  for (let i = end.length - 22; i >= 0; i--) {
    if (end[i] === 0x50 && end[i + 1] === 0x4b && end[i + 2] === 0x05 && end[i + 3] === 0x06) {
      at = i;
      break;
    }
  }
  if (at < 0) throw new Error("not a zip file");
  const e = new DataView(end.buffer, end.byteOffset + at);
  const count = e.getUint16(10, true);
  const size = e.getUint32(12, true);
  const start = e.getUint32(16, true);
  if (start + size > source.size) throw new Error("the zip file is cut short");
  const dir = await source.read(start, start + size);
  const d = new DataView(dir.buffer, dir.byteOffset, dir.byteLength);
  const entries: ZipEntry[] = [];
  let p = 0;
  for (let i = 0; i < count; i++) {
    if (p + 46 > dir.length || d.getUint32(p, true) !== 0x02014b50) throw new Error("the zip file is damaged");
    const method = d.getUint16(p + 10, true);
    const crc = d.getUint32(p + 16, true);
    const packed = d.getUint32(p + 20, true);
    const plain = d.getUint32(p + 24, true);
    const nameLength = d.getUint16(p + 28, true);
    const extra = d.getUint16(p + 30, true);
    const comment = d.getUint16(p + 32, true);
    const header = d.getUint32(p + 42, true);
    const name = new TextDecoder().decode(dir.slice(p + 46, p + 46 + nameLength));
    if (!name.endsWith("/")) {
      if (method !== 0 || packed !== plain) throw new Error(`${name} is compressed: make the file with Delta X Learn`);
      entries.push({ name, header, size: plain, crc });
    }
    p += 46 + nameLength + extra + comment;
  }
  return entries;
}

/** The bytes of one entry, checked against its CRC. */
export async function readEntry(source: Source, entry: ZipEntry): Promise<Uint8Array> {
  const head = await source.read(entry.header, entry.header + 30);
  const h = new DataView(head.buffer, head.byteOffset, head.byteLength);
  if (head.length < 30 || h.getUint32(0, true) !== 0x04034b50) throw new Error(`${entry.name}: the zip file is damaged`);
  const start = entry.header + 30 + h.getUint16(26, true) + h.getUint16(28, true);
  const data = await source.read(start, start + entry.size);
  if (data.length !== entry.size || crc32(data) !== entry.crc) throw new Error(`${entry.name}: the zip file is damaged`);
  return data;
}

// ───────────────────────────── what they carry ─────────────────────────────

/** How to train, carried with the pictures. */
export interface Settings {
  epochs: number;
  imgsz: number;
  size: "n" | "s";
}

export interface PackageAbout {
  format: typeof PACKAGE_FORMAT;
  at: number;
  /** Of the labels it carries: a model trained on them says so when it comes back. */
  fingerprint: string;
  pictures: number;
  boxes: number;
  settings: Settings;
}

/** A version as a `.dxmodel` carries it (its file is `model.pt` beside). */
export type ModelAbout = Omit<Version, "file" | "imported" | "trainedAt" | "fingerprint" | "from"> & {
  format: typeof MODEL_FORMAT;
  fingerprint: string | null;
};

/** A short mark of the labels: the same pictures, classes and boxes give the same mark. */
export function fingerprint(labels: Labels): string {
  const what = JSON.stringify([labels.kind, labels.classes, labels.shots.map((s) => [s.file, s.checked ?? false, s.boxes.map((b) => [b.c, b.cx, b.cy, b.w, b.h, b.a])])]);
  let h = 0x811c9dc5;
  for (let i = 0; i < what.length; i++) {
    h ^= what.charCodeAt(i);
    h = Math.imul(h, 0x01000193) >>> 0;
  }
  return h.toString(16).padStart(8, "0");
}

const num = (v: unknown, fallback: number) => (typeof v === "number" && Number.isFinite(v) ? v : fallback);
const numOrNull = (v: unknown) => (typeof v === "number" && Number.isFinite(v) ? v : null);

export function parseSettings(v: unknown): Settings {
  const s = (v ?? {}) as Partial<Settings>;
  const imgsz = num(s.imgsz, 640);
  return {
    epochs: Math.min(1000, Math.max(1, Math.round(num(s.epochs, 60)))),
    imgsz: [320, 480, 640, 960].includes(imgsz) ? imgsz : 640,
    size: s.size === "s" ? "s" : "n",
  };
}

/** The labels a package carries, with only its own pictures; null when it is not a package. */
export function parsePackage(about: unknown, labels: unknown, names: ReadonlySet<string>): { about: PackageAbout; labels: Labels } | null {
  const a = about as Partial<PackageAbout> | null;
  if (!a || a.format !== PACKAGE_FORMAT) return null;
  const l = parseLabels(labels);
  l.shots = l.shots.filter((s) => names.has(s.file));
  return {
    about: {
      format: PACKAGE_FORMAT,
      at: num(a.at, 0),
      fingerprint: typeof a.fingerprint === "string" ? a.fingerprint : "",
      pictures: l.shots.length,
      boxes: l.shots.reduce((n, s) => n + s.boxes.length, 0),
      settings: parseSettings(a.settings),
    },
    labels: l,
  };
}

export function parseModelAbout(v: unknown): ModelAbout | null {
  const x = v as Partial<ModelAbout> | null;
  if (!x || x.format !== MODEL_FORMAT || !Array.isArray(x.classes) || !x.classes.length) return null;
  return {
    format: MODEL_FORMAT,
    version: typeof x.version === "string" ? x.version : "",
    at: num(x.at, 0),
    kind: (x.kind === "rotated" ? "rotated" : "box") as Kind,
    classes: x.classes.map(String),
    pictures: num(x.pictures, 0),
    boxes: num(x.boxes, 0),
    epochs: num(x.epochs, 0),
    imgsz: num(x.imgsz, 0),
    base: typeof x.base === "string" ? x.base : null,
    map50: numOrNull(x.map50),
    precision: numOrNull(x.precision),
    recall: numOrNull(x.recall),
    seconds: numOrNull(x.seconds),
    threshold: numOrNull(x.threshold),
    fingerprint: typeof x.fingerprint === "string" ? x.fingerprint : null,
  };
}

/** What a version's `.dxmodel` says about it. */
export function modelAbout(v: Version): ModelAbout {
  const { file: _file, imported: _imported, trainedAt: _trainedAt, fingerprint: print, from: _from, ...rest } = v;
  return { ...rest, format: MODEL_FORMAT, fingerprint: print ?? null };
}

/** A file name from the class names and the time: `Red-disc+Blue-bar-2026-12-09-1430`. */
export function fileStem(classes: readonly string[], at: number): string {
  const d = new Date(at);
  const two = (n: number) => String(n).padStart(2, "0");
  const stamp = `${d.getFullYear()}-${two(d.getMonth() + 1)}-${two(d.getDate())}-${two(d.getHours())}${two(d.getMinutes())}`;
  const names = classes
    .map((c) => c.normalize("NFD").replace(/[̀-ͯ]/g, "").replace(/đ/g, "d").replace(/Đ/g, "D").replace(/[^A-Za-z0-9]+/g, "-").replace(/^-|-$/g, ""))
    .filter(Boolean)
    .join("+")
    .slice(0, 40)
    .replace(/[-+]$/, "");
  return `${names || "learn"}-${stamp}`;
}

/** Base64 of bytes, in pieces small enough for the call stack. */
export function toBase64(bytes: Uint8Array): string {
  let s = "";
  for (let i = 0; i < bytes.length; i += 0x8000) s += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
  return btoa(s);
}

export function fromBase64(text: string): Uint8Array {
  const s = atob(text);
  const out = new Uint8Array(s.length);
  for (let i = 0; i < s.length; i++) out[i] = s.charCodeAt(i);
  return out;
}
