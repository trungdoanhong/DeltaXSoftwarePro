import type { PluginInfo, PluginManifest } from "../../api/types";
import { localText } from "./bridge";
import { openPlugin } from "./catalog";
import { previews } from "./remotePreview";

const shipped = previews.map(({ plugin }) => plugin.manifest);

// Existing installations predate keywords. Bundled metadata supplies missing
// terms, but availability and permissions always come from the current catalog.
export function pluginSearch(available: PluginInfo[], lang: string, bundled: PluginManifest[] = shipped) {
  const fallback = new Map(bundled.map((m) => [m.id, m.keywords]));
  const commands = available.map((plugin) => {
    const { id, name, keywords } = plugin.manifest;
    const aliases = keywords ?? fallback.get(id);
    fallback.delete(id);
    return {
      action: { id: `plugin.${id}`, run: () => openPlugin(plugin, lang) },
      title: localText(name, lang),
      keywords: [id, ...Object.values(name)],
      aliases,
    };
  });
  const managerAliases = [...fallback.values()].flatMap((terms) => terms ?? []);
  return { commands, managerAliases };
}
