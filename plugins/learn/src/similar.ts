// Telling a new picture from one taken a moment ago: a picture taken every few seconds of a
// still belt is the same picture, and teaches nothing new. Pure, tested.

/** A picture's look: the mean grey of 16 × 12 cells, 0–255. */
export type Look = number[];

export const COLS = 16;
export const ROWS = 12;

/** The look of a grey picture (`grey[y * width + x]`, 0–255). */
export function lookOf(grey: ArrayLike<number>, width: number, height: number): Look {
  const sums = new Array<number>(COLS * ROWS).fill(0);
  const n = new Array<number>(COLS * ROWS).fill(0);
  for (let y = 0; y < height; y++) {
    const row = Math.min(ROWS - 1, Math.floor((y * ROWS) / height));
    for (let x = 0; x < width; x++) {
      const cell = row * COLS + Math.min(COLS - 1, Math.floor((x * COLS) / width));
      sums[cell] += grey[y * width + x];
      n[cell]++;
    }
  }
  return sums.map((s, i) => (n[i] ? s / n[i] : 0));
}

/** How different two looks are, 0 (the same) to 1. */
export function difference(a: Look, b: Look): number {
  if (a.length !== b.length || a.length === 0) return 1;
  let s = 0;
  for (let i = 0; i < a.length; i++) s += Math.abs(a[i] - b[i]);
  return s / a.length / 255;
}

/** Below this, a picture is one of those kept already. */
export const SAME = 0.02;

/** Whether `look` differs from every one of `kept` (the last pictures kept). */
export function isNew(look: Look, kept: readonly Look[], threshold = SAME): boolean {
  return kept.every((k) => difference(look, k) >= threshold);
}
