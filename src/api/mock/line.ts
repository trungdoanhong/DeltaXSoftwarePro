// Mock backend slice: the line connection. The setup is kept per project in `localStorage`
// like the core keeps `line.json`; the PLC door only says that it listens (a browser cannot
// open a port), and the buttons are shown as they read but press nothing.
// OWNER: lead (contract).
import type { DeviceInfo, LineInput, LineSetup, LineStatus } from "../types";
import { replaceSignals } from "./devices";
import { KEYS, readJson, writeJson } from "./project/storage";
import { db, emit, fail, type LineApi } from "./state";

const key = () => `dxsp.mock.line:${db.project.path}`;
const EMPTY: LineSetup = { start: null, stop: null, estop: null, estopOkHigh: true };

function setup(): LineSetup {
  return { ...EMPTY, ...(readJson<Partial<LineSetup>>(key()) ?? {}) };
}

/** A setup as the core keeps it: empty names are none, no signal does two jobs. */
function checked(next: LineSetup): LineSetup {
  const tidy = (signal: string | null, what: string): string | null => {
    const text = (signal ?? "").trim().replace(/^#/, "");
    if (!text) return null;
    const dot = text.indexOf(".");
    const device = text.slice(0, Math.max(dot, 0)).trim().toLowerCase();
    const name = text.slice(dot + 1).trim();
    if (dot < 0 || !device || !name) {
      return fail("invalidArgument", `The ${what} signal "${text}" must be written as device.signal, for example io0.Start.`);
    }
    return `${device}.${name}`;
  };
  const clean: LineSetup = {
    start: tidy(next.start, "Start"),
    stop: tidy(next.stop, "Stop"),
    estop: tidy(next.estop, "emergency-stop"),
    estopOkHigh: next.estopOkHigh !== false,
  };
  const used = [clean.start, clean.stop, clean.estop].filter((s): s is string => !!s).map((s) => s.toLowerCase());
  const twice = used.find((s, i) => used.indexOf(s) !== i);
  if (twice) {
    fail("invalidArgument", `${twice} is used twice: Start, Stop and the emergency stop each need a signal of their own.`);
  }
  return clean;
}

function read(signal: string | null): LineInput | null {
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

function status(): LineStatus {
  const s = setup();
  const estop = read(s.estop);
  const line = db.settings.line;
  return {
    plcListening: line.plcDoor,
    plcPort: line.plcPort,
    plcError: null,
    plcClients: [],
    start: read(s.start),
    stop: read(s.stop),
    estop,
    estopActive: estop !== null && (estop.value === null || (estop.value !== 0) !== s.estopOkHigh),
    commands: [],
  };
}

export const lineMock: LineApi = {
  async lineSetup() {
    return setup();
  },

  async setLineSetup(next) {
    if (db.cell.mode === "autoRunning") {
      fail("busy", "Stop the cell before changing its buttons or its emergency-stop signal.");
    }
    const clean = checked(next);
    writeJson(key(), clean);
    emit({ kind: "line" });
    return clean;
  },

  async lineStatus() {
    return status();
  },

  async setLineSettings(line) {
    if (!Number.isInteger(line.plcPort) || line.plcPort < 1024 || line.plcPort > 65535) {
      fail("invalidArgument", `The PLC door's port must be 1024 or higher, got ${line.plcPort} (ports below need administrator rights)`);
    }
    const only = (line.plcOnlyFrom ?? "").trim();
    if (only && !/^\d{1,3}(\.\d{1,3}){3}$/.test(only) && !only.includes(":")) {
      fail("invalidArgument", `"${only}" is not an IP address (for example 192.168.1.10)`);
    }
    db.settings = { ...db.settings, line: { plcDoor: !!line.plcDoor, plcPort: line.plcPort, plcOnlyFrom: only || null } };
    writeJson(KEYS.settings, db.settings);
    emit({ kind: "settings", settings: db.settings });
    emit({ kind: "line" });
    return db.settings;
  },

  async setDeviceSignals(id, table) {
    return replaceSignals(id, table);
  },
};
