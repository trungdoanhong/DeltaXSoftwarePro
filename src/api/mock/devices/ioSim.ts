// Mock of a PLC or I/O module: a table of named signals over four banks of registers. Like
// the core's simulated module, every output is wired back to the input of the same number
// (coil n → discrete input n, holding register n → input register n).
// OWNER: lead (contract).
import type { DeviceAction, DeviceIdentity, DeviceState, SignalDef, SignalTable } from "../../types";
import type { Sim, SimError, SimStep } from "./sim";

const NAME = /^[A-Za-z][A-Za-z0-9_]{0,31}$/;
export const MAX_SIGNALS = 256;

const invalid = (message: string): SimError => ({ code: "invalidArgument", message });

/** A table as the core keeps it. Throws a SimError that names what is wrong. */
export function cleanTable(table: SignalTable): SignalTable {
  if (table.signals.length > MAX_SIGNALS) throw invalid(`a device has at most ${MAX_SIGNALS} signals`);
  const seen = new Set<string>();
  const signals = table.signals.map((def): SignalDef => {
    const name = def.name.trim();
    if (!NAME.test(name)) {
      throw invalid(`"${name}" is not a signal name: use a letter, then letters, digits and _ (at most 32)`);
    }
    if (name.toLowerCase() === "connected") {
      throw invalid("a signal cannot be called Connected: that name says whether the device is connected");
    }
    if (name.toLowerCase() === "simulated") {
      throw invalid("a signal cannot be called Simulated: that name says whether the device is a simulator");
    }
    if (seen.has(name.toLowerCase())) throw invalid(`two signals are called ${name}`);
    seen.add(name.toLowerCase());
    if (!Number.isInteger(def.address) || def.address < 0 || def.address > 65535) {
      throw invalid(`${name}: the address must be a whole number from 0 to 65535`);
    }
    const bit = def.area === "coil" || def.area === "discreteInput";
    const data = bit ? "bit" : def.data === "bit" ? "u16" : def.data;
    const scale = bit || def.scale === undefined || def.scale === 1 ? undefined : def.scale;
    if (scale !== undefined && (!Number.isFinite(scale) || scale === 0)) {
      throw invalid(`${name}: the scale must be a number other than 0`);
    }
    return { name, area: def.area, address: def.address, data, ...(scale === undefined ? {} : { scale }) };
  });
  return {
    pollMs: Math.min(10_000, Math.max(20, Math.round(table.pollMs) || 100)),
    lowWordFirst: !!table.lowWordFirst,
    signals,
  };
}

const reply = (text: string, rejected = false): SimStep => ({
  delayMs: 15,
  motion: false,
  finish: () => ({ replies: [text], rejected }),
});

export const welderTable = (): SignalTable => ({
  pollMs: 100,
  lowWordFirst: false,
  signals: [
    { name: "Ready", area: "discreteInput", data: "bit", address: 0 },
    { name: "Fault", area: "discreteInput", data: "bit", address: 1 },
    { name: "ArcOn", area: "discreteInput", data: "bit", address: 2 },
    { name: "TestFault", area: "coil", data: "bit", address: 0 },
  ],
});

export class IoSim implements Sim {
  readonly kind = "io" as const;
  /** What was written, by area and address (the scaled value of the signal). */
  private readonly bits = new Map<number, number>();
  private readonly words = new Map<number, number>();
  private readonly born: number;

  constructor(
    private table: SignalTable,
    private readonly now: () => number = Date.now,
    private readonly welder = false,
  ) {
    this.born = now();
  }

  setTable(table: SignalTable) {
    this.table = table;
  }

  handshake(): string[] {
    return [];
  }

  identity(): DeviceIdentity {
    return { handshake: "", model: "Simulated I/O module", firmware: null, extra: {} };
  }

  precheck(): SimError | null {
    return null;
  }

  private find(name: string): SignalDef | undefined {
    return this.table.signals.find((s) => s.name.toLowerCase() === name.toLowerCase());
  }

  private read(def: SignalDef): number {
    if (this.welder && def.area === "discreteInput") {
      const fault = this.bits.get(0) ?? 0;
      return [1 - fault, fault, 0][def.address];
    }
    const bit = def.area === "coil" || def.area === "discreteInput";
    if (!bit && def.area === "inputRegister" && def.address === 100) {
      return Math.floor((this.now() - this.born) / 1000) % 65536;
    }
    return (bit ? this.bits : this.words).get(def.address) ?? 0;
  }

  exec(line: string): SimStep {
    const text = line.trim();
    const ask = /^([A-Za-z][A-Za-z0-9_]*)\?$/.exec(text);
    if (ask) {
      const def = this.find(ask[1]);
      return def ? reply(`${def.name}=${this.read(def)}`) : reply(`Error: there is no signal ${ask[1]}`, true);
    }
    const write = /^([A-Za-z][A-Za-z0-9_]*)\s*=\s*(-?\d+(?:\.\d+)?)$/.exec(text);
    if (!write) {
      return reply(`Error: "${text}" is not understood: write <signal>=<value> to set a signal, <signal>? to read it`, true);
    }
    const def = this.find(write[1]);
    if (!def) return reply(`Error: there is no signal ${write[1]}`, true);
    if (def.area === "discreteInput" || def.area === "inputRegister") {
      return reply(`Error: ${def.name} is read only`, true);
    }
    const value = Number(write[2]);
    return {
      delayMs: 15,
      motion: false,
      finish: () => {
        if (def.area === "coil") this.bits.set(def.address, value !== 0 ? 1 : 0);
        else this.words.set(def.address, value);
        return { replies: ["Ok"], rejected: false };
      },
    };
  }

  lines(action: DeviceAction): string[] {
    if (action.type !== "writeSignal") {
      const error: SimError = { code: "unsupported", message: `a PLC or I/O module cannot do "${action.type}"` };
      throw error;
    }
    const def = this.find(action.name);
    if (!def) {
      const error: SimError = { code: "notFound", message: `there is no signal ${action.name}` };
      throw error;
    }
    if (def.area === "discreteInput" || def.area === "inputRegister") {
      const error: SimError = { code: "unsupported", message: `${def.name} is read only` };
      throw error;
    }
    return [`${def.name}=${action.value}`];
  }

  stop() {
    return null;
  }

  untrust() {}

  state(): DeviceState {
    const values: Record<string, number> = {};
    for (const def of this.table.signals) values[def.name] = this.read(def);
    return { robot: null, conveyor: null, encoder: null, slider: null, signals: { values } };
  }

  /** The mock announces nothing by itself: the state is read whenever it is published. */
  reportEveryMs() {
    return 0;
  }

  report() {
    return null;
  }
}
