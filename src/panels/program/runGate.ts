// May this program run now, and if not, why? Pure logic, so the reason shown next to the
// Run button and the check made when Run is pressed are the same code.
// OWNER: ui-program.
import { isActive } from "../../api/programState";
import { modeBlock } from "../../api/motionReadiness";
import { unchecked } from "../../api/programCheck";
import type { CellMode, DeviceConfig, Diagnostic, WorkerState } from "../../api/types";
import { Routing } from "../../api/gscriptRoute";
import type { SaveStatus } from "./docSession";
import { tokenizeLine } from "./gscriptTokens";
export { isActive };

export interface DeviceUse {
  /** Some line goes to "the" device: it has no device name in front of it. */
  needsDefault: boolean;
  /** Device names written in the program (`robot0 G28`, `SELECT conveyor0`). */
  named: string[];
  /** There is at least one line that does something. */
  hasStatements: boolean;
}

const SENDERS = new Set(["send", "sendgcode", "psend", "psendgcode"]);

/** Which devices a program run on `target` talks to, read from its text from top to bottom. */
export function deviceUse(source: string, target: string | null = null): DeviceUse {
  const named = new Set<string>();
  const routing = new Routing(target);
  let needsDefault = false;
  let hasStatements = false;
  for (const line of source.split("\n")) {
    if (!line.trim()) continue;
    const tokens = tokenizeLine(line).filter((token) => token.type !== "comment" && token.type !== "lineNumber");
    if (tokens.length === 0) continue;
    hasStatements = true;
    const sent = (from: number) => {
      const to = routing.route(line.slice(from));
      if (to === null || to === target?.toLowerCase()) needsDefault = true;
      else named.add(to);
    };
    tokens.forEach((token, index) => {
      const word = line.slice(token.from, token.to);
      const previous = index > 0 ? tokens[index - 1] : undefined;
      if (token.type === "device") {
        named.add(word);
        // `SELECT robot1`, or a device word in front of its line; `send(robot1, …)` changes nothing.
        const selects = previous?.type === "keyword" && line.slice(previous.from, previous.to).toUpperCase() !== "SYNC";
        if (!previous || selects) routing.select(word);
        return;
      }
      if (token.type === "gcode") {
        if (previous?.type !== "device") sent(token.from);
        return;
      }
      // send(robot0, …) names its device itself; a missing one is the checker's business.
      if (token.type === "call" && SENDERS.has(word.toLowerCase())) return;
      // A bare word the language does not know goes to the device as it is ("Position").
      if (token.type === "text" && index === 0 && tokens.length === 1 && /^[A-Za-z]\w*$/.test(word)) sent(token.from);
    });
  }
  return { needsDefault, named: [...named], hasStatements };
}

export interface GateDevice {
  id: string;
  name: string;
  connected: boolean;
  config?: DeviceConfig;
}

export interface GateInput {
  status: SaveStatus;
  source: string;
  diagnostics: readonly Diagnostic[];
  workerState: WorkerState | undefined | null;
  cellMode: CellMode;
  /** The device chosen for this program (null: follow the active device). */
  defaultDevice: string | null;
  /** The device selected in the app. */
  activeDevice: string | null;
  devices: readonly GateDevice[];
  /** The real devices a person checked the saved program on. */
  checkedOn?: readonly string[];
}

export type RunBlock =
  | { reason: "loading" }
  | { reason: "running" }
  | { reason: "cellFaulted" }
  | { reason: "cellBusy" }
  | { reason: "conflict" }
  | { reason: "errors"; count: number; line: number }
  | { reason: "empty" }
  | { reason: "noDevice" }
  | { reason: "chooseDevice" }
  | { reason: "deviceMissing"; device: string }
  | { reason: "deviceOffline"; device: string }
  | { reason: "notChecked"; device: string };

function findNamed(word: string, devices: readonly GateDevice[]): GateDevice | undefined {
  const wanted = word.toLowerCase();
  return devices.find((device) => device.id.toLowerCase() === wanted || device.name.toLowerCase() === wanted);
}

/** The device lines without a device name go to. */
export function targetDevice(input: Pick<GateInput, "defaultDevice" | "activeDevice">): string | null {
  return input.defaultDevice ?? input.activeDevice;
}

/** Null when the program may run; otherwise the first thing in the way. */
export function runBlock(input: GateInput): RunBlock | null {
  if (input.status === "loading" || input.status === "failed") return { reason: "loading" };
  if (isActive(input.workerState)) return { reason: "running" };
  // Another program may be running: they run side by side.
  const held = modeBlock({ mode: input.cellMode, running: [] });
  if (held === "fault") return { reason: "cellFaulted" };
  if (held === "cellBusy") return { reason: "cellBusy" };
  if (input.status === "conflict") return { reason: "conflict" };

  const errors = input.diagnostics.filter((d) => d.severity === "error");
  if (errors.length > 0) {
    const first = errors.reduce((a, b) => (b.line < a.line ? b : a));
    return { reason: "errors", count: errors.length, line: first.line };
  }

  const use = deviceUse(input.source, targetDevice(input));
  if (!use.hasStatements) return { reason: "empty" };

  if (use.needsDefault) {
    if (input.devices.length === 0) return { reason: "noDevice" };
    const target = targetDevice(input);
    if (target == null) return { reason: "chooseDevice" };
    const device = input.devices.find((d) => d.id === target);
    if (!device) return { reason: "deviceMissing", device: target };
    if (!device.connected) return { reason: "deviceOffline", device: device.name };
  }
  for (const word of use.named) {
    const device = findNamed(word, input.devices);
    // A name that matches nothing is left to the core (it may mean "the first robot").
    if (device && !device.connected) return { reason: "deviceOffline", device: device.name };
  }
  const [open] = unchecked(input.source, targetDevice(input), input.checkedOn, withConfig(input.devices));
  if (open) return { reason: "notChecked", device: open.name };
  return null;
}

function withConfig(devices: readonly GateDevice[]) {
  return devices.flatMap((d) => (d.config ? [{ ...d, config: d.config }] : []));
}
