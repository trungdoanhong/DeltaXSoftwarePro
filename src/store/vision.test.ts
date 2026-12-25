import { beforeEach, describe, expect, it, vi } from "vitest";
import { api } from "../api";
import type { VisionState } from "../api/types";
import { useApp } from "./app";
import { patchVision, refreshVision, takeVision } from "./vision";

const state = (name: string) => ({ cameras: [], setups: [], jobs: [{ id: "j", name }] }) as unknown as VisionState;
const name = () => useApp.getState().vision?.jobs[0]?.name;

describe("the one copy of the Vision set-up", () => {
  let answers: ((v: VisionState) => void)[];
  beforeEach(() => {
    answers = [];
    useApp.setState({ vision: null, visionError: null });
    vi.spyOn(api, "visionState").mockImplementation(() => new Promise((r) => answers.push(r)));
  });
  const answer = async (v: VisionState) => {
    await vi.waitFor(() => expect(answers.length).toBeGreaterThan(0));
    answers.shift()!(v);
  };

  it("asks once for many, and once more when asked meanwhile", async () => {
    const first = refreshVision();
    void refreshVision();
    void refreshVision();
    expect(api.visionState).toHaveBeenCalledTimes(1);
    await answer(state("old"));
    await answer(state("new"));
    await first;
    expect(api.visionState).toHaveBeenCalledTimes(2);
    expect(name()).toBe("new");
  });

  it("does not put an older answer over what a save brought", async () => {
    takeVision(state("before"));
    const asked = refreshVision();
    patchVision((v) => ({ ...v, jobs: state("saved").jobs }));
    await answer(state("before"));
    expect(name()).toBe("saved");
    await answer(state("saved"));
    await asked;
    expect(name()).toBe("saved");
  });

  it("is the only place that asks", () => {
    const files = import.meta.glob("../**/*.{ts,tsx}", { eager: true, query: "?raw", import: "default" }) as Record<string, string>;
    const callers = Object.entries(files)
      .filter(([path, text]) => !path.includes(".test.") && !path.startsWith("../api/") && /api\s*\.visionState\(/.test(text))
      .map(([path]) => path);
    expect(callers).toEqual(["./vision.ts"]);
  });
});
