// The mock's emergency-stop watch: what the line setup of the open project says and whether
// anything may move, by the same rules as the core (`line.rs`). Reads only; `devices.ts` acts
// on it. OWNER: lead (contract).
import type { CellInterlock, DeviceInfo, LineInput, LineSetup } from "../types";
import { readRaw } from "./project/storage";
import { db } from "./state";

export const lineKey = () => `dxsp.mock.line:${db.project.path}`;
const EMPTY: LineSetup = { start: null, stop: null, estop: null, estopOkHigh: true };

/** The stored setup, and why it cannot be read when it is damaged. */
export function storedLine(): { setup: LineSetup; problem: string | null } {
  const raw = readRaw(lineKey());
  if (raw === null) return { setup: EMPTY, problem: null };
  try {
    const value: unknown = JSON.parse(raw);
    if (value && typeof value === "object" && !Array.isArray(value)) {
      return { setup: { ...EMPTY, ...(value as Partial<LineSetup>) }, problem: null };
    }
    return { setup: EMPTY, problem: "it is not a line setup" };
  } catch (e) {
    return { setup: EMPTY, problem: (e as Error).message };
  }
}

export function readSignal(signal: string | null): LineInput | null {
  if (!signal) return null;
  const problem = (text: string): LineInput => ({ signal, value: null, problem: text });
  const [id, name] = signal.split(".");
  const device: DeviceInfo | undefined = db.devices.get(id);
  if (!device) return problem(`the project has no device ${id}`);
  if (device.connection !== "connected") return problem(`${device.config.name} is not connected`);
  if (device.state.signals) {
    const found = Object.entries(device.state.signals.values).find(([known]) => known.toLowerCase() === name.toLowerCase());
    return found ? { signal, value: found[1], problem: null } : problem(`${device.config.name} has no signal ${name}`);
  }
  if (device.state.robot) {
    const pin = /^[Ii](\d+)$/.exec(name);
    if (!pin) return problem(`an input of ${device.config.name} is written I0, I1…`);
    const point = device.state.robot.inputs.find((p) => !p.analog && p.index === Number(pin[1]));
    if (!point) return problem(`${device.config.name} has no input I${pin[1]}`);
    return point.value === null ? problem(`I${pin[1]} was not read yet`) : { signal, value: point.value, problem: null };
  }
  return problem(`${device.config.name} has no signals`);
}

/** Why nothing may move now, or null. */
export function interlockNow(): CellInterlock | null {
  const { setup, problem } = storedLine();
  if (problem) {
    return { reason: "lineSetupUnreadable", message: `line.json cannot be read (${problem}). Check the line setup and save it again.`, device: null };
  }
  const input = readSignal(setup.estop);
  if (!input) return null;
  const id = input.signal.split(".")[0];
  const device = db.devices.has(id) ? id : null;
  if (input.value === null) {
    return { reason: "estopUnreadable", message: `The emergency-stop signal ${input.signal} cannot be read: ${input.problem}.`, device };
  }
  return (input.value !== 0) !== setup.estopOkHigh
    ? { reason: "estopPressed", message: `The emergency stop is pressed (${input.signal}).`, device }
    : null;
}
