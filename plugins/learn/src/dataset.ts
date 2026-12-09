// The YOLO dataset of the labels, and the pictures kept apart to test a model: pure, tested.
//
// Layout Ultralytics reads: `images/{train,val}/<n>.jpg`, `labels/{train,val}/<n>.txt` and
// `data.yaml` naming the classes. A plain box is `class cx cy w h`; a turned box (OBB) is
// `class x1 y1 x2 y2 x3 y3 x4 y4`; every number a share of the picture's width or height.

import { corners, labelled, straight, type Labels, type Shot } from "./labels";

/** About one picture in five is kept apart to test the model; the same ones every time. */
export const HOLD_OUT = 0.2;

/** A number 0–1 from a name, the same on every computer (FNV-1a). */
export function hashShare(name: string): number {
  let h = 0x811c9dc5;
  for (let i = 0; i < name.length; i++) {
    h ^= name.charCodeAt(i);
    h = Math.imul(h, 0x01000193) >>> 0;
  }
  return h / 0x100000000;
}

/**
 * The labelled pictures split into those it learns from and those kept to test it. Below five
 * pictures none are kept apart (the training then checks itself on what it learns from); from
 * five, at least one is.
 */
export function split(labels: Labels): { train: Shot[]; test: Shot[] } {
  const ready = labels.shots.filter(labelled);
  if (ready.length < 5) return { train: ready, test: [] };
  const test = ready.filter((s) => hashShare(s.file) < HOLD_OUT);
  if (test.length === 0) {
    const first = [...ready].sort((a, b) => hashShare(a.file) - hashShare(b.file))[0];
    test.push(first);
  }
  const kept = new Set(test.map((s) => s.file));
  return { train: ready.filter((s) => !kept.has(s.file)), test };
}

const f = (v: number) => Math.min(1, Math.max(0, v)).toFixed(6);

/** The label file of a picture. */
export function yoloLines(shot: Shot, kind: Labels["kind"]): string {
  return shot.boxes
    .map((b) => {
      if (kind === "rotated") {
        const p = corners(b).flatMap(([x, y]) => [f(x / shot.width), f(y / shot.height)]);
        return `${b.c} ${p.join(" ")}`;
      }
      const s = straight(b);
      return `${s.c} ${f(s.cx / shot.width)} ${f(s.cy / shot.height)} ${f(s.w / shot.width)} ${f(s.h / shot.height)}`;
    })
    .join("\n");
}

export function dataYaml(classes: string[], testing: boolean): string {
  const names = classes.map((name, i) => `  ${i}: ${JSON.stringify(name)}`).join("\n");
  return `# Made by Delta X Learn.\npath: .\ntrain: images/train\nval: images/${testing ? "val" : "train"}\nnames:\n${names}\n`;
}

export interface DatasetFile {
  path: string;
  /** A picture of the plugin's folder, or the text of the file. */
  from?: string;
  text?: string;
}

/** Every file of the dataset; empty when nothing is labelled. */
export function datasetPlan(labels: Labels): DatasetFile[] {
  const { train, test } = split(labels);
  if (train.length === 0) return [];
  const out: DatasetFile[] = [{ path: "data.yaml", text: dataYaml(labels.classes, test.length > 0) }];
  for (const [part, shots] of [["train", train], ["val", test]] as const) {
    for (const shot of shots) {
      const stem = shot.file.split("/").pop()!.replace(/\.[^.]+$/, "");
      out.push({ path: `images/${part}/${stem}.jpg`, from: shot.file });
      out.push({ path: `labels/${part}/${stem}.txt`, text: `${yoloLines(shot, labels.kind)}\n` });
    }
  }
  return out;
}

export interface Readiness {
  pictures: number;
  boxes: number;
  test: number;
  /** What to fix or know before training, as text keys with values. */
  notes: { key: "few.pictures" | "few.boxes" | "unlabelled" | "no.test"; vars?: Record<string, string | number> }[];
  ready: boolean;
}

/** Whether there is enough to train on, and what would make it better. */
export function readiness(labels: Labels): Readiness {
  const { train, test } = split(labels);
  const ready = [...train, ...test];
  const boxes = ready.reduce((n, s) => n + s.boxes.length, 0);
  const notes: Readiness["notes"] = [];
  if (ready.length < 20) notes.push({ key: "few.pictures", vars: { n: ready.length } });
  const perClass = labels.classes.map((_, c) => ready.reduce((n, s) => n + s.boxes.filter((b) => b.c === c).length, 0));
  perClass.forEach((n, c) => {
    if (n < 10) notes.push({ key: "few.boxes", vars: { name: labels.classes[c], n } });
  });
  const waiting = labels.shots.length - ready.length;
  if (waiting > 0) notes.push({ key: "unlabelled", vars: { n: waiting } });
  if (test.length === 0 && ready.length > 0) notes.push({ key: "no.test" });
  return { pictures: ready.length, boxes, test: test.length, notes, ready: train.length > 0 && boxes > 0 };
}
