import { expect, it, vi } from "vitest";
import type { PluginInfo, PluginManifest } from "../../api/types";
import { filterAndRank } from "../palette/match";
import { openPlugin } from "./catalog";
import { pluginSearch } from "./search";

vi.mock("./catalog", () => ({ openPlugin: vi.fn() }));

const manifest = (id: string, keywords?: string[]) =>
  ({ id, name: { en: "Tool", vi: "Dụng cụ" }, keywords,
    version: "1.0.0", sdk: 3, description: { en: "Example" }, author: "Test",
    namespace: "Test", permissions: [] } satisfies PluginManifest);
const installed = (manifest: PluginManifest) => ({ manifest, enabled: true } as PluginInfo);

it("uses the current catalog for launch and falls back to bundled terms for older installations", () => {
  const bundled = [manifest("torch", ["hàn"]), manifest("spray", ["sơn"])];
  const plugin = installed(manifest("torch"));
  const { commands, managerAliases } = pluginSearch([plugin], "vi", bundled);
  expect(managerAliases).toEqual(["sơn"]);
  expect(commands).toHaveLength(1);
  const [match] = filterAndRank([...commands, { title: "Vận hành" }], "han");
  expect(match.title).toBe("Dụng cụ");
  commands[0].action.run();
  expect(openPlugin).toHaveBeenCalledWith(plugin, "vi");
  expect(pluginSearch([], "en", bundled).commands).toEqual([]);
});

it("supports new plugins and keeps exact STOP requests ahead of plugin aliases and titles", () => {
  const plugin = installed(manifest("custom", ["scan", "dừng"]));
  plugin.manifest.name.en = "Stop";
  const { commands } = pluginSearch([plugin], "en", [manifest("custom", ["old"])]);
  const stop = { title: "Stop everything", safety: true, keywords: ["stop", "dừng"] };
  expect(filterAndRank(commands, "old")).toEqual([]);
  expect(filterAndRank(commands, "scan")).toEqual(commands);
  for (const query of ["STOP", "dung"]) expect(filterAndRank([...commands, stop], query)[0]).toBe(stop);
});
