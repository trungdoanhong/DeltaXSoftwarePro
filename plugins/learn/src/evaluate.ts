// How good a model is on the pictures kept apart: what it found against the boxes a person
// drew, at a confidence the person chooses. Pure, tested.

import { fromCorners, iou, type Box, type Pt } from "./labels";

/** What the helper's `/predict` answers for one object. */
export interface Predicted {
  class: number;
  confidence: number;
  box?: [number, number, number, number];
  corners?: Pt[];
}

export interface Found extends Box {
  confidence: number;
}

/** An object of the helper as a box of the labels. */
export function foundBox(p: Predicted): Found {
  if (p.corners && p.corners.length === 4) return { ...fromCorners(p.class, p.corners), confidence: p.confidence };
  const [x1, y1, x2, y2] = p.box ?? [0, 0, 0, 0];
  const r = (v: number) => Math.round(v * 10) / 10;
  return { c: p.class, cx: r((x1 + x2) / 2), cy: r((y1 + y2) / 2), w: r(Math.abs(x2 - x1)), h: r(Math.abs(y2 - y1)), a: 0, confidence: p.confidence };
}

/** One picture kept apart: the boxes drawn, and all the model found (at a low confidence). */
export interface Tried {
  file: string;
  truth: Box[];
  found: Found[];
  ms: number;
}

export interface Score {
  hits: number;
  /** Found where there is none, or the wrong class. */
  wrong: number;
  /** Drawn but not found. */
  missed: number;
  precision: number;
  recall: number;
  f1: number;
}

export interface Report {
  /** One per class, then all together. */
  classes: Score[];
  all: Score;
  /** The pictures with a mistake: what was missed, what was wrong. */
  mistakes: { file: string; missed: Box[]; wrong: Found[] }[];
  /** Mean time per picture on this computer, ms. */
  ms: number;
}

/** A box counts as found when they overlap this much (the share of their union). */
export const OVERLAP = 0.5;

function score(hits: number, wrong: number, missed: number): Score {
  const precision = hits + wrong ? hits / (hits + wrong) : 1;
  const recall = hits + missed ? hits / (hits + missed) : 1;
  const f1 = precision + recall ? (2 * precision * recall) / (precision + recall) : 0;
  return { hits, wrong, missed, precision, recall, f1 };
}

/** Each drawn box matched to at most one found box of its class, the surest first. */
export function evaluate(tried: readonly Tried[], classes: number, threshold: number): Report {
  const per = Array.from({ length: classes }, () => ({ hits: 0, wrong: 0, missed: 0 }));
  const mistakes: Report["mistakes"] = [];
  for (const t of tried) {
    const found = t.found.filter((f) => f.confidence >= threshold).sort((a, b) => b.confidence - a.confidence);
    const taken = new Set<number>();
    const wrong: Found[] = [];
    for (const f of found) {
      let best = -1;
      let overlap = OVERLAP;
      t.truth.forEach((b, i) => {
        if (taken.has(i) || b.c !== f.c) return;
        const o = iou(b, f);
        if (o >= overlap) {
          overlap = o;
          best = i;
        }
      });
      const row = per[f.c];
      if (best >= 0) {
        taken.add(best);
        if (row) row.hits++;
      } else {
        wrong.push(f);
        if (row) row.wrong++;
      }
    }
    const missed = t.truth.filter((_, i) => !taken.has(i));
    for (const b of missed) if (per[b.c]) per[b.c].missed++;
    if (missed.length || wrong.length) mistakes.push({ file: t.file, missed, wrong });
  }
  const sum = per.reduce((a, r) => ({ hits: a.hits + r.hits, wrong: a.wrong + r.wrong, missed: a.missed + r.missed }), { hits: 0, wrong: 0, missed: 0 });
  const ms = tried.length ? tried.reduce((s, t) => s + t.ms, 0) / tried.length : 0;
  return { classes: per.map((r) => score(r.hits, r.wrong, r.missed)), all: score(sum.hits, sum.wrong, sum.missed), mistakes, ms };
}

/** The confidence with the best balance of found and right (F1), in steps of 0.05. */
export function bestThreshold(tried: readonly Tried[], classes: number): number {
  let best = 0.5;
  let top = -1;
  for (let t = 0.1; t <= 0.9 + 1e-9; t += 0.05) {
    const f1 = evaluate(tried, classes, t).all.f1;
    if (f1 > top + 1e-9) {
      top = f1;
      best = Math.round(t * 100) / 100;
    }
  }
  return best;
}
