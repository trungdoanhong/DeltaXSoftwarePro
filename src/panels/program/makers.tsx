// The tools that write a program for the user, as menu entries. "Make from" and the + menu of
// the program tabs both show this list, so a tool is never in one and missing in the other.
// OWNER: ui-program.
import { IconFileVector, IconGridDots, IconPuzzle } from "@tabler/icons-react";
import type { MenuEntry } from "../../components/Menu";
import { useT } from "../../i18n";
import { useApp } from "../../store/app";
import { localText } from "../../features/plugins/bridge";
import { openPlugin, usePanelPlugins } from "../../features/plugins/catalog";
import { pathsUi } from "../../features/paths/pathsUi";

export function useMakers(): MenuEntry[] {
  const t = useT();
  const lang = useApp((s) => s.settings?.language ?? "en");
  const writers = usePanelPlugins().filter((p) => p.manifest.permissions.includes("programs.write"));
  return [
    { id: "tray", label: t("paths.menu.tray"), icon: <IconGridDots size={15} />, onSelect: () => pathsUi.open("tray") },
    { id: "drawing", label: t("paths.menu.draw"), icon: <IconFileVector size={15} />, onSelect: () => pathsUi.open("drawing") },
    ...writers.map((p) => ({
      id: `plugin-${p.manifest.id}`,
      label: localText(p.manifest.name, lang),
      icon: <IconPuzzle size={15} />,
      onSelect: () => openPlugin(p, lang),
    })),
  ];
}
