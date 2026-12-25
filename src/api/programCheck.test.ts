import { describe, expect, it } from "vitest";
import cases from "../../fixtures/gscript/program-check.json";
import { namedDevices, textCheck, unchecked, variablesNamed } from "./programCheck";
import type { DeviceInfo } from "./types";

const device = (id: string, type: "simulated" | "tcp", kind = "robot") =>
  ({ config: { id, name: id, kind, link: { type } } }) as unknown as DeviceInfo;

describe("the check a program asks for", () => {
  it.each(cases)("reads like the core: $name", ({ source, check, ids, names }) => {
    expect(textCheck(source)).toBe(check);
    expect([...namedDevices(source).ids].sort()).toEqual(ids);
    expect([...variablesNamed(source)].sort()).toEqual(names);
  });

  it("is due on every real device the program moves", () => {
    const devices = [device("robot0", "tcp"), device("robot1", "tcp"), device("robot2", "simulated"), device("conveyor0", "tcp", "conveyor")];
    const guard = 'assert(#Checked == 1, "check")\n';
    const due = (source: string, on: string | null, checked?: string[]) => unchecked(source, on, checked, devices).map((d) => d.config.id);
    expect(due(guard, "robot0")).toEqual(["robot0"]);
    expect(due(guard, "robot2")).toEqual([]);
    expect(due(`${guard}robot1 G28\nM311 5`, "robot0", ["robot0"])).toEqual(["robot1", "conveyor0"]);
    expect(due("G28", "robot0")).toEqual([]);
  });
});
