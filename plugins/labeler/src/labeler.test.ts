import { describe, expect, it } from "vitest";
import { boxFrom, datasetPlan, dataYaml, nextFile, parseLabels, removeClass, yoloLines, type Labels } from "./dataset";

const labels: Labels = {
  classes: ["red", "blue"],
  shots: [
    { file: "images/0001.jpg", width: 640, height: 480, job: "j", at: 1, boxes: [{ c: 0, x: 100, y: 100, w: 64, h: 48 }, { c: 1, x: 0, y: 0, w: 640, h: 480 }] },
    { file: "images/0002.jpg", width: 640, height: 480, job: "j", at: 2, boxes: [] },
  ],
};

describe("labels to a YOLO dataset", () => {
  it("writes boxes as centre and size shares of the picture", () => {
    expect(yoloLines(labels.shots[0])).toBe("0 0.206250 0.258333 0.100000 0.100000\n1 0.500000 0.500000 1.000000 1.000000");
  });

  it("names the classes in data.yaml and leaves out pictures without a box", () => {
    expect(dataYaml(["red", "blue"])).toContain('names:\n  0: "red"\n  1: "blue"\n');
    expect(datasetPlan(labels).map((f) => f.path)).toEqual(["data.yaml", "images/train/0001.jpg", "labels/train/0001.txt"]);
  });

  it("keeps a dragged box inside the picture and drops a slip", () => {
    expect(boxFrom([700, 500], [600, 400], 1, 640, 480)).toEqual({ c: 1, x: 600, y: 400, w: 40, h: 80 });
    expect(boxFrom([10, 10], [12, 40], 0, 640, 480)).toBeNull();
  });

  it("renumbers the boxes when a class goes", () => {
    const after = removeClass(labels, 0);
    expect(after.classes).toEqual(["blue"]);
    expect(after.shots[0].boxes).toEqual([{ c: 0, x: 0, y: 0, w: 640, h: 480 }]);
  });

  it("reads what it kept, and nothing broken", () => {
    expect(parseLabels(null).classes).toEqual(["part"]);
    expect(parseLabels({ classes: ["a"], shots: [{ ...labels.shots[0] }] }).shots[0].boxes).toHaveLength(1);
    expect(nextFile(labels)).toBe("images/0003.jpg");
  });
});
