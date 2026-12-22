import { describe, expect, it } from "vitest";
import { ioBank, pinAddress, updateLabels } from "./ioBank";

const digital = { index: 0, value: null, analog: false };
const analog = { index: 0, value: 0, analog: true };
const flange = { ...digital, value: 1 };
const robot = {
  outputs: [digital, analog],
  inputs: [digital, analog],
  flangeOutputs: [flange],
  flangeInputs: [flange],
};

describe("Elbot I/O banks", () => {
  it("keeps unknown digital states distinct from zero levels and the flange", () => {
    const main = ioBank(robot, false);
    const tool = ioBank(robot, true);
    expect(main).toEqual({ flange: false, digital: [digital], levels: [analog], inputs: [digital], analog: [analog] });
    expect(tool).toEqual({ flange: true, digital: [flange], levels: [], inputs: [flange], analog: [] });
  });

  it("never substitutes controller channels when the requested flange is missing", () => {
    const bank = ioBank({ inputs: robot.inputs, outputs: robot.outputs }, true);
    expect(bank).toEqual({ flange: true, digital: [], levels: [], inputs: [], analog: [] });
  });

  it("uses the same project keys for the label editor and the live controls", () => {
    expect([digital, analog].map(p => pinAddress(p, false))).toEqual(["D0", "P0"]);
    expect([digital, analog].map(p => pinAddress(p, true))).toEqual(["I0", "A0"]);
    expect(pinAddress(flange, false, true)).toBe("D0 T1");
    expect(pinAddress(flange, true, true)).toBe("TI0");
  });

  it("saves a batch of edits without renaming the matching T0 output or dropping other labels", () => {
    const names = { D0: "Vacuum", "D0 T1": "Old", TI0: "Sensor", A1: "Gauge" };
    const edited = updateLabels(names, { "D0 T1": "  Grip  ", TI0: "  ", TI1: "Closed" });
    expect(edited).toEqual({ D0: "Vacuum", "D0 T1": "Grip", TI1: "Closed", A1: "Gauge" });
    expect(names["D0 T1"]).toBe("Old");
  });
});
