// Mock backend slice: the line connection. The setup is kept per project in `localStorage`
// like the core keeps `line.json`; the PLC door only says that it listens (a browser cannot
// open a port), and the buttons are shown as they read but press nothing.
// OWNER: lead (contract).
import type { LineSetup, LineStatus } from "../types";
import { replaceSignals, syncInterlock } from "./devices";
import { lineKey, readSignal, storedLine } from "./interlock";
import { KEYS, writeJson } from "./project/storage";
import { db, emit, fail, type LineApi } from "./state";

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

function status(): LineStatus {
  const { setup: s, problem } = storedLine();
  const line = db.settings.line;
  return {
    plcListening: line.plcDoor,
    plcPort: line.plcPort,
    plcError: null,
    plcClients: [],
    start: readSignal(s.start),
    stop: readSignal(s.stop),
    estop: readSignal(s.estop),
    setupProblem: problem,
    commands: [],
  };
}

export const lineMock: LineApi = {
  async lineSetup() {
    return storedLine().setup;
  },

  async setLineSetup(next) {
    if (db.cell.mode === "autoRunning") {
      fail("busy", "Stop the cell before changing its buttons or its emergency-stop signal.");
    }
    const clean = checked(next);
    writeJson(lineKey(), clean);
    syncInterlock();
    emit({ kind: "line" });
    return clean;
  },

  async lineStatus() {
    return status();
  },

  // The browser keeps its files in `localStorage`: only the line setup can be found damaged
  // there, and the cell says that itself.
  async fileProblems() {
    return [];
  },

  async fileProblemSeen() {},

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
