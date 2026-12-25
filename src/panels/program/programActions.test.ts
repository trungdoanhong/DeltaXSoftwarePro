import { describe, expect, it } from "vitest";
import { programName } from "../../api/programState";
import { blockText, freeName } from "./programActions";

describe("program names", () => {
  it("shows the name the user typed, and the id only when there is none", () => {
    expect(programName({ id: "gap-tha", name: "Gắp thả" })).toBe("Gắp thả");
    expect(programName({ id: "pick-place", name: "Pick & Place" })).toBe("Pick & Place");
    expect(programName({ id: "pick-place", name: "  " })).toBe("pick-place");
  });

  it("finds a name nobody uses yet", () => {
    expect(freeName(null, [])).toMatch(/ 1$/);
    const first = freeName(null, []);
    expect(freeName(null, [first.toUpperCase()])).toBe(first.replace(/1$/, "2"));
    expect(freeName("Counting loop", ["Pick and place"])).toBe("Counting loop");
    expect(freeName("Counting loop", ["counting LOOP", "Counting loop 2"])).toBe("Counting loop 3");
  });

  it("says why a program cannot run", () => {
    expect(blockText({ reason: "errors", count: 1, line: 4 })).toContain("4");
    expect(blockText({ reason: "errors", count: 3, line: 2 })).toContain("3");
    expect(blockText({ reason: "deviceOffline", device: "Belt" })).toContain("Belt");
    for (const reason of ["loading", "running", "cellFaulted", "cellBusy", "conflict", "empty", "noDevice", "chooseDevice"] as const) {
      const text = blockText({ reason });
      expect(text).not.toBe("");
      expect(text.startsWith("program.blocked.")).toBe(false);
    }
  });
});
