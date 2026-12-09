import { describe, expect, it } from "vitest";
import type { ProfileInfo } from "../../api/types";
import { choiceOf, modelPicks, profileFor } from "./modelPicks";

const profile = (id: string, name: string, family: string, kind: ProfileInfo["kind"] = "robot") =>
  ({ id, name, family, kind }) as ProfileInfo;

const profiles = [
  profile("delta-x-3", "Delta X 3", "delta-x3"),
  profile("delta-x-s-d600", "Delta X S D600", "delta-xs"),
  profile("delta-x-s-d400", "Delta X S D400", "delta-xs"),
  profile("delta-x-s-d800", "Delta X S D800", "delta-xs"),
  profile("x-conveyor", "X Conveyor", "x-conveyor", "conveyor"),
];

describe("the models of a model picker", () => {
  it("are one line per robot, its sizes smallest first", () => {
    const picks = modelPicks(profiles);
    expect(picks.map((p) => p.name)).toEqual(["Delta X 3", "Delta X S", "X Conveyor"]);
    const xs = picks[1];
    expect(xs.sizes).toEqual([
      { id: "delta-x-s-d400", mm: 400 },
      { id: "delta-x-s-d600", mm: 600 },
      { id: "delta-x-s-d800", mm: 800 },
    ]);
    expect(xs.key).toBe("delta-x-s-d400");
    expect(choiceOf(picks, "delta-x-s-d800")).toBe(xs);
  });

  it("keep a lone size's whole name", () => {
    const picks = modelPicks([profile("delta-x-s-d600", "Delta X S D600", "delta-xs")]);
    expect(picks).toEqual([{ key: "delta-x-s-d600", name: "Delta X S D600", kind: "robot", sizes: [{ id: "delta-x-s-d600", mm: 0 }] }]);
  });

  it("keep the size picked when the robot is chosen again, else take its smallest", () => {
    const picks = modelPicks(profiles);
    expect(profileFor(picks, "delta-x-s-d400", "delta-x-s-d800")).toBe("delta-x-s-d800");
    expect(profileFor(picks, "delta-x-s-d400", "delta-x-3")).toBe("delta-x-s-d400");
    expect(profileFor(picks, "delta-x-3", "delta-x-s-d800")).toBe("delta-x-3");
  });
});
