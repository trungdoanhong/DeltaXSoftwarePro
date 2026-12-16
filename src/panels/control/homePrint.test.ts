import { describe, expect, it, vi } from "vitest";
import { maxSquare, papers } from "../../../shared/vision/boards";
import { defaults, saveBoard, withPaper } from "./homePrint";

describe("ChArUco prints", () => {
  it("keeps margins on each paper and respects the size of each mount", () => {
    expect(papers.map((p) => maxSquare("base", p))).toEqual([23, 34, 50, 60]);
    expect(papers.map((p) => maxSquare("wrist", p))).toEqual([23, 31, 31, 31]);
    expect(withPaper(defaults, "base", "A4")).toEqual({
      paper: { base: "A4", wrist: "A3" }, squares: { base: 23, wrist: 31 },
    });
    expect(defaults.squares).toEqual({ base: 60, wrist: 31 });
  });

  it("keeps the selected board, manual size and format through the desktop picker", async () => {
    const api = { pickSaveFile: vi.fn().mockResolvedValue("/tmp/custom.svg"), exportHomeBoard: vi.fn() };
    const request = { board: "wrist", paper: "A4", squares: { base: 60, wrist: 21 }, format: "svg" } as const;
    await saveBoard(api, "elbot", request, "Wrist");
    expect(api.pickSaveFile).toHaveBeenCalledWith({
      title: "Wrist", defaultName: "Elbot-wrist-A4-21mm.svg", extension: "svg",
    });
    expect(api.exportHomeBoard).toHaveBeenCalledWith("elbot", request, "/tmp/custom.svg");
  });

  it("does not export after cancellation", async () => {
    const api = { pickSaveFile: vi.fn().mockResolvedValue(null), exportHomeBoard: vi.fn() };
    const request = { board: "base", paper: "A1", squares: defaults.squares, format: "pdf" } as const;
    expect(await saveBoard(api, "elbot", request, "Base")).toBeNull();
    expect(api.exportHomeBoard).not.toHaveBeenCalled();
  });
});
