import { describe, expect, it } from "vitest";
import { placeLabels } from "../../api/geometry";

describe("names of the taught points", () => {
  it("puts a lone name above right of its diamond", () => {
    expect(placeLabels([{ name: "P1", at: [100, 100] }])[0].label).toEqual({ x: 106, y: 95, anchor: "start" });
  });

  it("moves a name that would cover another one, and leaves it out when no place is free", () => {
    const same = (name: string) => ({ name, at: [100, 100] as [number, number] });
    const placed = placeLabels([same("Bin1"), same("Bin2"), same("Bin3"), same("Bin4"), same("Wait")]);
    const spots = placed.map((p) => (p.label ? `${p.label.anchor}:${p.label.y}` : null));
    expect(spots).toEqual(["start:95", "start:113", "end:95", "end:113", null]);
  });

  it("keeps names of points far apart where they are", () => {
    const placed = placeLabels([
      { name: "Pick", at: [50, 50] },
      { name: "Place", at: [200, 50] },
    ]);
    expect(placed.map((p) => p.label?.anchor)).toEqual(["start", "start"]);
  });
});
