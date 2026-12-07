import { describe, expect, it } from "vitest";
import type { SignalTable } from "../../api/types";
import { hasWideSignal, manualAddress, newRow, parsePollMs, rowProblem, toRows, toTable, valueText } from "./signals";

const table: SignalTable = {
  pollMs: 100,
  lowWordFirst: false,
  signals: [
    { name: "PartReady", area: "discreteInput", address: 0, data: "bit" },
    { name: "Weight", area: "inputRegister", address: 4, data: "f32", scale: 0.1 },
  ],
};

describe("signal table editor", () => {
  it("round-trips a table through its rows", () => {
    const rows = toRows(table);
    expect(rows.map((r) => r.name)).toEqual(["PartReady", "Weight"]);
    expect(rows[1].scale).toBe("0.1");
    expect(toTable(rows, "100", false)).toEqual(table);
  });

  it("names what is wrong with a row", () => {
    const rows = toRows(table);
    const check = (patch: Partial<(typeof rows)[number]>) => rowProblem({ ...rows[1], ...patch }, rows);
    expect(check({})).toBeNull();
    expect(check({ name: " " })).toBe("signals.error.name.empty");
    expect(check({ name: "2nd" })).toBe("signals.error.name.invalid");
    expect(check({ name: "connected" })).toBe("signals.error.name.connected");
    expect(check({ name: "Simulated" })).toBe("signals.error.name.simulated");
    expect(check({ name: "partready" })).toBe("signals.error.name.twice");
    expect(check({ address: "65535" })).toBe("signals.error.address");
    expect(check({ address: "x" })).toBe("signals.error.address");
    expect(check({ scale: "0" })).toBe("signals.error.scale");
    expect(check({ scale: "0,5" })).toBeNull();
  });

  it("does not save while something is wrong", () => {
    const rows = toRows(table);
    expect(toTable(rows, "5", false)).toBeNull();
    expect(toTable([{ ...rows[0], name: "" }], "100", false)).toBeNull();
    expect(parsePollMs("20")).toBe(20);
    expect(parsePollMs("10001")).toBeNull();
  });

  it("drops the scale and the data type of a bit signal", () => {
    const rows = toRows(table);
    const saved = toTable([{ ...rows[1], area: "coil" }], "100", false);
    expect(saved?.signals[0]).toEqual({ name: "Weight", area: "coil", address: 4, data: "bit" });
  });

  it("starts a new row after the last one", () => {
    const rows = toRows(table);
    const next = newRow(rows);
    expect(next.area).toBe("inputRegister");
    expect(next.address).toBe("6");
    expect(newRow([]).address).toBe("0");
    expect(hasWideSignal(rows)).toBe(true);
    expect(hasWideSignal(rows.slice(0, 1))).toBe(false);
  });

  it("shows values and manual addresses", () => {
    expect(valueText(undefined)).toBe("—");
    expect(valueText(1)).toBe("1");
    expect(valueText(12.345678)).toBe("12.3457");
    expect(manualAddress("holdingRegister", 0)).toBe("40001");
    expect(manualAddress("coil", 9)).toBe("10");
  });
});
