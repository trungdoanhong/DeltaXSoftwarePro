import type { IoPoint, RobotState } from "../../api/types";

export function pinAddress(point: IoPoint, input: boolean, flange = false) {
  if (input) return (flange ? "TI" : point.analog ? "A" : "I") + point.index;
  return (point.analog ? "P" : "D") + point.index + (flange ? " T1" : "");
}

export function ioBank(robot: Pick<RobotState, "inputs" | "outputs" | "flangeInputs" | "flangeOutputs">, flange: boolean) {
  const inputs = flange ? robot.flangeInputs ?? [] : robot.inputs;
  const outputs = flange ? robot.flangeOutputs ?? [] : robot.outputs;
  return {
    flange,
    digital: outputs.filter(p => !p.analog),
    levels: flange ? [] : outputs.filter(p => p.analog),
    inputs: inputs.filter(p => !p.analog),
    analog: inputs.filter(p => p.analog),
  };
}

export type IoBank = ReturnType<typeof ioBank>;

// Only patch edited addresses. The project may also have labels for pins not currently shown.
export function updateLabels(names: Record<string, string>, edits: Record<string, string>) {
  const result = { ...names };
  for (const [pin, value] of Object.entries(edits)) {
    const label = value.trim();
    if (label) result[pin] = label;
    else delete result[pin];
  }
  return result;
}
