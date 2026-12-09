// The labels and the YOLO dataset: pure, tested in `labeler.test.ts`.
//
// A picture's boxes are kept in its pixels. The dataset is the layout Ultralytics YOLO reads:
// `images/train/<n>.jpg`, `labels/train/<n>.txt` (one line per box: class, centre x, centre y,
// width, height, each as a share of the picture) and `data.yaml` naming the classes.

export interface Box {
  /** Class number: an index into `Labels.classes`. */
  c: number;
  /** Top-left corner and size, picture pixels. */
  x: number;
  y: number;
  w: number;
  h: number;
}

export interface Shot {
  /** In the plugin's folder: `images/0001.jpg`. */
  file: string;
  width: number;
  height: number;
  job: string;
  at: number;
  boxes: Box[];
}

export interface Labels {
  classes: string[];
  shots: Shot[];
}

export const EMPTY: Labels = { classes: ["part"], shots: [] };

/** Smaller boxes than this (pixels) are a slip of the mouse. */
export const MIN_BOX = 4;

export function parseLabels(value: unknown): Labels {
  const v = value as Partial<Labels> | null;
  if (!v || !Array.isArray(v.classes) || !Array.isArray(v.shots)) return structuredClone(EMPTY);
  const classes = v.classes.filter((c): c is string => typeof c === "string" && c.trim() !== "").map((c) => c.trim());
  const shots = v.shots
    .filter((s): s is Shot => !!s && typeof s.file === "string" && s.width > 0 && s.height > 0 && Array.isArray(s.boxes))
    .map((s) => ({ ...s, boxes: s.boxes.filter((b) => b.c >= 0 && b.c < classes.length && b.w > 0 && b.h > 0) }));
  return { classes: classes.length ? classes : ["part"], shots };
}

/** A box from two corners a drag gave, kept inside the picture; null when too small. */
export function boxFrom(a: [number, number], b: [number, number], c: number, width: number, height: number): Box | null {
  const clamp = (v: number, max: number) => Math.min(Math.max(v, 0), max);
  const x0 = clamp(Math.min(a[0], b[0]), width);
  const y0 = clamp(Math.min(a[1], b[1]), height);
  const x1 = clamp(Math.max(a[0], b[0]), width);
  const y1 = clamp(Math.max(a[1], b[1]), height);
  if (x1 - x0 < MIN_BOX || y1 - y0 < MIN_BOX) return null;
  const round = (v: number) => Math.round(v * 10) / 10;
  return { c, x: round(x0), y: round(y0), w: round(x1 - x0), h: round(y1 - y0) };
}

/** The YOLO label file of a picture. */
export function yoloLines(shot: Shot): string {
  const f = (v: number) => v.toFixed(6);
  return shot.boxes
    .map((b) => `${b.c} ${f((b.x + b.w / 2) / shot.width)} ${f((b.y + b.h / 2) / shot.height)} ${f(b.w / shot.width)} ${f(b.h / shot.height)}`)
    .join("\n");
}

/** `data.yaml` of the dataset; with few pictures, the same ones check the training. */
export function dataYaml(classes: string[]): string {
  const names = classes.map((name, i) => `  ${i}: ${JSON.stringify(name)}`).join("\n");
  return `# Made by Delta X Label. Train: yolo detect train data=data.yaml model=yolov8n.pt\npath: .\ntrain: images/train\nval: images/train\nnames:\n${names}\n`;
}

/** Dataset files: path in the dataset → where its content comes from. */
export function datasetPlan(labels: Labels): { path: string; from?: string; text?: string }[] {
  const out: { path: string; from?: string; text?: string }[] = [{ path: "data.yaml", text: dataYaml(labels.classes) }];
  for (const shot of labels.shots) {
    if (shot.boxes.length === 0) continue;
    const stem = shot.file.split("/").pop()!.replace(/\.[^.]+$/, "");
    out.push({ path: `images/train/${stem}.jpg`, from: shot.file });
    out.push({ path: `labels/train/${stem}.txt`, text: `${yoloLines(shot)}\n` });
  }
  return out;
}

/** How many boxes of each class. */
export function counts(labels: Labels): number[] {
  const n = labels.classes.map(() => 0);
  for (const shot of labels.shots) for (const b of shot.boxes) n[b.c] = (n[b.c] ?? 0) + 1;
  return n;
}

/** Remove class `c`: its boxes go, the classes after it move down one. */
export function removeClass(labels: Labels, c: number): Labels {
  return {
    classes: labels.classes.filter((_, i) => i !== c),
    shots: labels.shots.map((s) => ({ ...s, boxes: s.boxes.filter((b) => b.c !== c).map((b) => (b.c > c ? { ...b, c: b.c - 1 } : b)) })),
  };
}

/** The next free picture name: `images/0001.jpg`, `images/0002.jpg`… */
export function nextFile(labels: Labels): string {
  const used = new Set(labels.shots.map((s) => s.file));
  for (let n = labels.shots.length + 1; ; n++) {
    const file = `images/${String(n).padStart(4, "0")}.jpg`;
    if (!used.has(file)) return file;
  }
}
