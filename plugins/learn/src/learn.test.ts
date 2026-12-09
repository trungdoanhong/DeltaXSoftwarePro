import { describe, expect, it } from "vitest";
import { dataYaml, datasetPlan, hashShare, readiness, split, yoloLines } from "./dataset";
import { bestThreshold, evaluate, foundBox, type Tried } from "./evaluate";
import {
  aabb,
  allStraight,
  angleTowards,
  boxAt,
  boxFromDrag,
  corners,
  dragCorner,
  EMPTY,
  foldAngle,
  fromCorners,
  fromFound,
  iou,
  newProposals,
  nextFile,
  parseLabels,
  removeClass,
  straight,
  turnHandle,
  type Box,
  type Labels,
  type Shot,
} from "./labels";
import { nextVersion, parseModels } from "./models";
import { difference, isNew, lookOf } from "./similar";
import { text, TEXT } from "./text";

const box = (over: Partial<Box> = {}): Box => ({ c: 0, cx: 50, cy: 40, w: 20, h: 10, a: 0, ...over });
const shot = (file: string, boxes: Box[] = [box()], more: Partial<Shot> = {}): Shot => ({
  file,
  width: 100,
  height: 80,
  job: "job1",
  at: 1,
  source: "camera",
  boxes,
  ...more,
});
const near = (a: number, b: number, d = 0.05) => expect(Math.abs(a - b)).toBeLessThan(d);

describe("labels", () => {
  it("reads only what makes sense, and folds angles into (−90, 90]", () => {
    expect(parseLabels(null)).toEqual(EMPTY);
    const labels = parseLabels({
      kind: "rotated",
      classes: ["bottle", " ", "cap"],
      shots: [
        { file: "images/0001.jpg", width: 100, height: 80, boxes: [box({ a: 135 }), box({ c: 5 }), box({ w: -1 })], source: "review" },
        { file: "images/0002.jpg", width: 0, height: 80, boxes: [] },
      ],
    });
    expect(labels.kind).toBe("rotated");
    expect(labels.classes).toEqual(["bottle", "cap"]);
    expect(labels.shots).toHaveLength(1);
    expect(labels.shots[0].boxes).toEqual([box({ a: -45 })]);
    expect(labels.shots[0].source).toBe("review");
    expect(foldAngle(90)).toBe(90);
    expect(foldAngle(-90)).toBe(90);
    expect(foldAngle(270)).toBe(90);
  });

  it("turns boxes clockwise on screen", () => {
    expect(corners(box())).toEqual([
      [40, 35],
      [60, 35],
      [60, 45],
      [40, 45],
    ]);
    // A quarter turn clockwise: the long side stands up.
    const r = aabb(box({ a: 90 }));
    near(r.x0, 45);
    near(r.x1, 55);
    near(r.y0, 30);
    near(r.y1, 50);
    const s = straight(box({ w: 10, h: 10, a: 45 }));
    near(s.w, 14.1, 0.1);
    expect(s.a).toBe(0);
    // The handle sits above the top side and turns with the box.
    expect(turnHandle(box(), 5)).toEqual([50, 30]);
    near(angleTowards(box(), [70, 40]), 90);
    near(angleTowards(box(), [50, 10]), 0);
    near(angleTowards(box(), [60, 30]), 45);
  });

  it("draws, picks and reshapes boxes", () => {
    expect(boxFromDrag([10, 10], [12, 40], 0, 100, 80)).toBeNull();
    expect(boxFromDrag([30, 50], [-5, 10], 1, 100, 80)).toEqual({ c: 1, cx: 15, cy: 30, w: 30, h: 40, a: 0 });
    const big = box({ w: 60, h: 40 });
    const small = box();
    expect(boxAt([big, small], [50, 40])).toBe(1);
    expect(boxAt([big, small], [25, 25])).toBe(0);
    expect(boxAt([big, small], [1, 1])).toBe(-1);
    // A corner of a turned box dragged out: the opposite corner stays.
    const turned = box({ a: 30 });
    const opposite = corners(turned)[0];
    const moved = dragCorner(turned, 2, [70, 60], 100, 80);
    const after = corners(moved)[0];
    near(after[0], opposite[0], 0.2);
    near(after[1], opposite[1], 0.2);
    expect(moved.w).toBeGreaterThan(turned.w);
  });

  it("measures how boxes overlap, turned or not", () => {
    near(iou(box(), box()), 1);
    expect(iou(box(), box({ cx: 90 }))).toBe(0);
    near(iou(box(), box({ cx: 60 })), 1 / 3);
    near(iou(box({ a: 45 }), box({ a: 45 })), 1);
    near(iou(box({ w: 10, h: 10 }), box({ w: 10, h: 10, a: 45 })), 0.707, 0.01);
  });

  it("reads boxes from corners and from the app's own finder", () => {
    for (const a of [0, 30, -60, 90]) {
      const b = box({ a });
      const back = fromCorners(0, corners(b));
      near(back.cx, b.cx);
      near(back.w, b.w);
      near(back.h, b.h);
      near(back.a, b.a);
    }
    // The app's angle is counter-clockwise; a round part has none.
    expect(fromFound(1, { cx: 10, cy: 20, length: 30, width: 10, angle: 30 }, "rotated")).toEqual({ c: 1, cx: 10, cy: 20, w: 30, h: 10, a: -30 });
    expect(fromFound(0, { cx: 10, cy: 20, length: 30, width: 12, angle: null }, "rotated")).toEqual({ c: 0, cx: 10, cy: 20, w: 30, h: 30, a: 0 });
    expect(fromFound(0, { cx: 10, cy: 20, length: 30, width: 10, angle: 90 }, "box").a).toBe(0);
    const proposals = [{ ...box(), from: "vision" as const }, { ...box({ cx: 20 }), from: "vision" as const }];
    expect(newProposals([box()], proposals)).toEqual([proposals[1]]);
  });

  it("removes a class, straightens boxes and names pictures", () => {
    const labels: Labels = { ...EMPTY, classes: ["a", "b", "c"], shots: [shot("images/0001.jpg", [box({ c: 0 }), box({ c: 1 }), box({ c: 2, a: 30 })])] };
    expect(removeClass(labels, 1).shots[0].boxes.map((b) => b.c)).toEqual([0, 1]);
    expect(allStraight({ ...labels, kind: "rotated" }).shots[0].boxes.every((b) => b.a === 0)).toBe(true);
    expect(nextFile(labels)).toBe("images/0002.jpg");
  });
});

describe("dataset", () => {
  const many = (n: number) => Array.from({ length: n }, (_, i) => shot(`images/${String(i + 1).padStart(4, "0")}.jpg`));

  it("keeps about one picture in five apart, always the same ones", () => {
    expect(split({ ...EMPTY, shots: many(4) }).test).toHaveLength(0);
    const five = split({ ...EMPTY, shots: many(5) });
    expect(five.test.length).toBeGreaterThanOrEqual(1);
    const hundred = split({ ...EMPTY, shots: many(100) });
    expect(hundred.test.length).toBeGreaterThan(8);
    expect(hundred.test.length).toBeLessThan(35);
    expect(split({ ...EMPTY, shots: many(100) }).test.map((s) => s.file)).toEqual(hundred.test.map((s) => s.file));
    expect(hashShare("images/0001.jpg")).toBe(hashShare("images/0001.jpg"));
    // A picture nobody labelled is not in the dataset; one checked with no part is.
    const labels = { ...EMPTY, shots: [shot("images/0001.jpg", []), shot("images/0002.jpg", [], { checked: true })] };
    expect(split(labels).train.map((s) => s.file)).toEqual(["images/0002.jpg"]);
  });

  it("writes plain and turned boxes as YOLO reads them", () => {
    expect(yoloLines(shot("a.jpg", [box()]), "box")).toBe("0 0.500000 0.500000 0.200000 0.125000");
    expect(yoloLines(shot("a.jpg", [box()]), "rotated")).toBe("0 0.400000 0.437500 0.600000 0.437500 0.600000 0.562500 0.400000 0.562500");
    // A turned box in a plain dataset: the box around it.
    expect(yoloLines(shot("a.jpg", [box({ w: 10, h: 10, a: 45 })]), "box")).toMatch(/^0 0\.500000 0\.500000 0\.14/);
    expect(dataYaml(["bottle", 'cap "x"'], true)).toContain('  1: "cap \\"x\\""');
    expect(dataYaml(["a"], false)).toContain("val: images/train");
    const plan = datasetPlan({ ...EMPTY, shots: many(10) });
    expect(plan[0].path).toBe("data.yaml");
    expect(plan.some((f) => f.path.startsWith("images/val/"))).toBe(true);
    expect(plan.filter((f) => f.path.startsWith("labels/")).length).toBe(10);
    expect(datasetPlan(EMPTY)).toEqual([]);
  });

  it("says what is missing before training", () => {
    const r = readiness({ ...EMPTY, classes: ["a", "b"], shots: [...many(6), shot("images/0099.jpg", [])] });
    expect(r.ready).toBe(true);
    expect(r.notes.map((n) => n.key)).toEqual(["few.pictures", "few.boxes", "few.boxes", "unlabelled"]);
    expect(readiness(EMPTY).ready).toBe(false);
  });
});

describe("similar pictures", () => {
  const picture = (shift: number) => Array.from({ length: 64 * 48 }, (_, i) => ((i % 64) + shift > 32 ? 200 : 30));
  it("tells a new picture from the same one again", () => {
    const a = lookOf(picture(0), 64, 48);
    expect(difference(a, lookOf(picture(0), 64, 48))).toBe(0);
    expect(isNew(lookOf(picture(0), 64, 48), [a])).toBe(false);
    expect(isNew(lookOf(picture(16), 64, 48), [a])).toBe(true);
    expect(isNew(a, [])).toBe(true);
  });
});

describe("evaluate", () => {
  const found = (b: Box, confidence: number) => ({ ...b, confidence });
  const tried: Tried[] = [
    { file: "a", truth: [box(), box({ cx: 20, c: 1 })], found: [found(box({ cx: 51 }), 0.9), found(box({ cx: 20, c: 1 }), 0.3)], ms: 10 },
    { file: "b", truth: [box()], found: [found(box({ cx: 90 }), 0.8)], ms: 30 },
  ];

  it("counts hits, wrong finds and misses at a confidence", () => {
    const low = evaluate(tried, 2, 0.25);
    expect(low.all).toMatchObject({ hits: 2, wrong: 1, missed: 1 });
    expect(low.classes[1]).toMatchObject({ hits: 1, wrong: 0, missed: 0 });
    expect(low.mistakes.map((m) => m.file)).toEqual(["b"]);
    expect(low.ms).toBe(20);
    const high = evaluate(tried, 2, 0.5);
    expect(high.all).toMatchObject({ hits: 1, wrong: 1, missed: 2 });
    // The wrong class is a wrong find and a miss.
    const wrongClass = evaluate([{ file: "c", truth: [box()], found: [found(box({ c: 1 }), 0.9)], ms: 1 }], 2, 0.5);
    expect(wrongClass.all).toMatchObject({ hits: 0, wrong: 1, missed: 1 });
    expect(bestThreshold(tried, 2)).toBeLessThanOrEqual(0.3);
  });

  it("reads the helper's plain and turned boxes", () => {
    expect(foundBox({ class: 1, confidence: 0.7, box: [10, 20, 30, 60] })).toEqual({ c: 1, cx: 20, cy: 40, w: 20, h: 40, a: 0, confidence: 0.7 });
    const turned = foundBox({ class: 0, confidence: 0.6, corners: corners(box({ a: 20 })) });
    near(turned.a, 20);
  });
});

describe("models", () => {
  it("keeps versions and names the next one", () => {
    const models = parseModels({
      versions: [{ version: "v2", file: "models/v2.pt", classes: ["a"], kind: "rotated", map50: 0.8 }, { version: 3 }],
      active: "v9",
    });
    expect(models.versions).toHaveLength(1);
    expect(models.versions[0].kind).toBe("rotated");
    expect(models.active).toBeNull();
    expect(nextVersion(models)).toBe("v3");
    expect(nextVersion(parseModels(null))).toBe("v1");
  });
});

describe("words", () => {
  it("has every key in English and Vietnamese, in the same order", () => {
    expect(Object.keys(TEXT.vi)).toEqual(Object.keys(TEXT.en));
    for (const lang of ["en", "vi"] as const) for (const value of Object.values(TEXT[lang])) expect(value.trim()).not.toBe("");
    expect(text("vi", "tab.label")).not.toBe(text("en", "tab.label"));
  });
});
