// The versions of the model kept with the project (`models.json`, the files in `models/`).
// Pure, tested.

import type { Kind } from "./labels";

export interface Version {
  /** `v1`, `v2`… */
  version: string;
  /** In the plugin's folder: `models/v1.pt`. */
  file: string;
  at: number;
  kind: Kind;
  classes: string[];
  /** What it learnt from: pictures, boxes, and how. */
  pictures: number;
  boxes: number;
  epochs: number;
  imgsz: number;
  base: string | null;
  /** On the pictures kept apart, as the training measured it (0–1). */
  map50: number | null;
  precision: number | null;
  recall: number | null;
  seconds: number | null;
  /** The confidence chosen in the Test tab, used when the version finds parts for Vision. */
  threshold: number | null;
  /** Trained elsewhere and brought in as a file. */
  imported?: boolean;
  /** When the helper finished training it (its result's `at`): a result is kept once. */
  trainedAt?: number;
  /** The mark of the labels it learnt from (`fingerprint` in pack.ts). */
  fingerprint?: string;
  /** Trained on another computer and brought in from this .dxmodel file. */
  from?: string;
}

export interface Models {
  format: "deltax-learn-models/1";
  versions: Version[];
  /** The version Vision uses. */
  active: string | null;
}

export const EMPTY_MODELS: Models = { format: "deltax-learn-models/1", versions: [], active: null };

const num = (v: unknown) => (typeof v === "number" && Number.isFinite(v) ? v : null);

export function parseModels(value: unknown): Models {
  const v = value as Partial<Models> | null;
  if (!v || !Array.isArray(v.versions)) return structuredClone(EMPTY_MODELS);
  const versions: Version[] = [];
  for (const raw of v.versions as unknown[]) {
    const x = raw as Partial<Version> | null;
    if (!x || typeof x.version !== "string" || typeof x.file !== "string" || !Array.isArray(x.classes)) continue;
    versions.push({
      version: x.version,
      file: x.file,
      at: num(x.at) ?? 0,
      kind: x.kind === "rotated" ? "rotated" : "box",
      classes: x.classes.map(String),
      pictures: num(x.pictures) ?? 0,
      boxes: num(x.boxes) ?? 0,
      epochs: num(x.epochs) ?? 0,
      imgsz: num(x.imgsz) ?? 0,
      base: typeof x.base === "string" ? x.base : null,
      map50: num(x.map50),
      precision: num(x.precision),
      recall: num(x.recall),
      seconds: num(x.seconds),
      threshold: num(x.threshold),
      ...(x.imported ? { imported: true } : {}),
      ...(num(x.trainedAt) !== null ? { trainedAt: num(x.trainedAt)! } : {}),
      ...(typeof x.fingerprint === "string" ? { fingerprint: x.fingerprint } : {}),
      ...(typeof x.from === "string" ? { from: x.from } : {}),
    });
  }
  const active = typeof v.active === "string" && versions.some((x) => x.version === v.active) ? v.active : null;
  return { format: "deltax-learn-models/1", versions, active };
}

/** The next version's name: one more than the largest so far. */
export function nextVersion(models: Models): string {
  const n = models.versions.reduce((m, x) => Math.max(m, Number(/^v(\d+)$/.exec(x.version)?.[1] ?? 0)), 0);
  return `v${n + 1}`;
}

export const versionOf = (models: Models, version: string | null) => models.versions.find((x) => x.version === version) ?? null;

/** Newest first, for the page. */
export const newestFirst = (models: Models) => [...models.versions].sort((a, b) => b.at - a.at);

/** The classes of a model and of the labels agree (same names, same order). */
export const sameClasses = (a: readonly string[], b: readonly string[]) => a.length === b.length && a.every((x, i) => x === b[i]);
