// The ui-core dictionary: both languages complete, and every key the ui-core code uses exists.
import { describe, expect, it } from "vitest";
import { core } from "../i18n/core";
import { shared } from "../i18n/shared";
import { MOTION_KEYS } from "../panels/control/guard";

const sources = import.meta.glob<string>(
  [
    "../screens/start/**/*.{ts,tsx}",
    "../panels/control/**/*.{ts,tsx}",
    "../panels/console/**/*.{ts,tsx}",
    "./**/*.{ts,tsx}",
    "!**/*.test.{ts,tsx}",
  ],
  { query: "?raw", import: "default", eager: true },
);

const known = new Set([...Object.keys(core.en), ...Object.keys(shared.en)]);
const placeholders = (text: string) => [...text.matchAll(/\{(\w+)\}/g)].map((m) => m[1]).sort();

describe("ui-core dictionary", () => {
  it("has the same keys, in the same order, in English and Vietnamese", () => {
    expect(Object.keys(core.vi)).toEqual(Object.keys(core.en));
  });

  it("has no empty text and the same placeholders in both languages", () => {
    for (const key of Object.keys(core.en)) {
      expect(core.en[key].trim(), key).not.toBe("");
      expect(core.vi[key]?.trim(), key).not.toBe("");
      expect(placeholders(core.vi[key] ?? ""), key).toEqual(placeholders(core.en[key]));
    }
  });

  it("does not redefine a shared key", () => {
    expect(Object.keys(core.en).filter((key) => key in shared.en)).toEqual([]);
  });

  it("defines every key written out in the ui-core code", () => {
    const literal = /"((?:core|start|control|console|palette|panel|common|kind|connection|app)\.[A-Za-z0-9_.]+)"/g;
    const missing = new Set<string>();
    let files = 0;
    for (const [path, text] of Object.entries(sources)) {
      files += 1;
      for (const match of text.matchAll(literal)) {
        if (!known.has(match[1])) missing.add(`${match[1]} (${path})`);
      }
    }
    expect(files).toBeGreaterThan(10);
    expect([...missing]).toEqual([]);
  });

  it("defines the keys that are built from a value", () => {
    const built = [
      ...["connecting", "lost", "notConnected", "quarantined", "estopPressed", "estopUnreadable", "lineSetupUnreadable", "projectOpening", "fault", "programRunning", "cellBusy"].flatMap((b) => [
        `control.block.${b}`,
        `control.banner.${b}`,
      ]),
      "control.block.homing",
      "control.block.notHomed",
      ...["none", "vacuum", "gripper", "pen", "laser", "custom"].map((k) => `control.tool.${k}`),
      "control.tool.level.gripper",
      "control.tool.level.laser",
      ...MOTION_KEYS.map((k) => `control.motion.${k}`),
      ...["unknown", "output", "position", "velocity", "input", "manual"].flatMap((m) => [
        `control.conveyor.mode.${m}`,
        `control.conveyor.modeHint.${m}`,
      ]),
      ...["script", "mcp", "api", "system"].map((o) => `console.origin.${o}`),
      ...["disconnected", "connecting", "identifying", "connected", "lost"].map((s) => `connection.${s}`),
      ...["robot", "conveyor", "encoder", "slider", "generic"].map((k) => `kind.${k}`),
      "panel.control.title",
      "panel.console.title",
    ];
    expect(built.filter((key) => !known.has(key))).toEqual([]);
  });
});
