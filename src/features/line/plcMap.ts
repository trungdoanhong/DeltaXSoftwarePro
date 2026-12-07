// The register map of the PLC door, as the settings page shows it. It mirrors
// `deltax_core::plc` (crates/deltax-core/src/line.rs): change both together.
// OWNER: ui-line.

export type PlcArea = "coil" | "discreteInput" | "holdingRegister" | "inputRegister";

export interface PlcMapRow {
  area: PlcArea;
  /** Address on the wire, from 0; a range for the free bits and words. */
  address: string;
  /** i18n key suffix: `line.map.<what>`. */
  what: string;
}

export const PLC_MAP: PlcMapRow[] = [
  { area: "coil", address: "0", what: "run" },
  { area: "coil", address: "1", what: "stop" },
  { area: "coil", address: "2", what: "home" },
  { area: "coil", address: "16–31", what: "in" },
  { area: "discreteInput", address: "0", what: "ready" },
  { area: "discreteInput", address: "1", what: "running" },
  { area: "discreteInput", address: "2", what: "fault" },
  { area: "discreteInput", address: "3", what: "needsHome" },
  { area: "discreteInput", address: "4", what: "estop" },
  { area: "discreteInput", address: "16–31", what: "out" },
  { area: "holdingRegister", address: "0", what: "product" },
  { area: "holdingRegister", address: "16–31", what: "inWord" },
  { area: "inputRegister", address: "0", what: "state" },
  { area: "inputRegister", address: "1–2", what: "count" },
  { area: "inputRegister", address: "3", what: "productNow" },
  { area: "inputRegister", address: "6", what: "heartbeat" },
  { area: "inputRegister", address: "16–31", what: "outWord" },
];
