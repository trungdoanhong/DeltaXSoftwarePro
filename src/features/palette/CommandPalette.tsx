// Command palette (Ctrl/Cmd+K): every registered action, searchable in both languages.
// Shown when ui.paletteOpen. Because this component is always mounted (App.tsx), it also
// installs the shell's global shortcuts and hosts the project dialogs the palette can open.
// OWNER: ui-workspace.
import { useEffect, useMemo, useRef, useState } from "react";
import { Command } from "cmdk";
import { IconSearch, IconX } from "@tabler/icons-react";
import { useApp } from "../../store/app";
import { pluginSearch } from "../plugins/search";
import { usePanelPlugins } from "../plugins/catalog";
import { useT } from "../../i18n";
import { ui, useUi } from "../../store/ui";
import { listActions, type Action } from "../../workspace/actions";
import { ProjectDialogs } from "../project/ProjectDialogs";
import { modShortcut } from "../../components/platform";
import { syncPanelActions } from "./actions";
import { filterAndRank, groupRanked } from "./match";
import { installGlobalShortcuts } from "./shortcuts";
import "../../components/ui.css";
import "./palette.css";

const SAFETY_GROUP = "palette.group.safety";

interface Entry {
  action: Pick<Action, "id" | "run" | "shortcut">;
  title: string;
  group: string;
  keywords?: string[];
  aliases?: string[];
  safety?: boolean;
}

export function CommandPalette() {
  useEffect(() => installGlobalShortcuts(), []);
  return (
    <>
      <PaletteOverlay />
      <ProjectDialogs />
    </>
  );
}

function PaletteOverlay() {
  const t = useT();
  const lang = useApp((s) => s.settings?.language ?? "en");
  const open = useUi((s) => s.paletteOpen);
  const plugins = usePanelPlugins(open);
  const [query, setQuery] = useState("");
  const [selected, setSelected] = useState("");
  const inputRef = useRef<HTMLInputElement>(null);
  const returnFocus = useRef<HTMLElement | null>(null);

  // Snapshot the applicable actions when opening (`when()` reads the state of that moment).
  const entries = useMemo<Entry[]>(() => {
    if (!open) return [];
    const { commands, managerAliases } = pluginSearch(plugins, lang);
    syncPanelActions({ plugins: managerAliases });
    let actions: Action[] = [];
    try {
      actions = listActions();
    } catch (e) {
      console.error("[palette] an action's when() failed", e);
    }
    // Stopping comes first, whatever was registered before it.
    const safetyFirst = [
      ...actions.filter((a) => a.groupKey === SAFETY_GROUP),
      ...actions.filter((a) => a.groupKey !== SAFETY_GROUP),
    ];
    const all: Entry[] = safetyFirst.map((action) => ({
      action,
      title: t(action.titleKey),
      group: t(action.groupKey),
      safety: action.groupKey === SAFETY_GROUP,
      keywords: action.keywords,
      aliases: action.aliases,
    }));
    for (const entry of commands) all.push({ ...entry, group: t("panel.plugins.title") });
    return all;
  }, [open, t, lang, plugins]);

  const ranked = useMemo(() => filterAndRank(entries, query), [entries, query]);
  const groups = useMemo(() => groupRanked(ranked), [ranked]);

  useEffect(() => {
    if (open) {
      returnFocus.current = document.activeElement as HTMLElement | null;
      inputRef.current?.focus();
    } else {
      setQuery("");
      const previous = returnFocus.current;
      returnFocus.current = null;
      if (previous && document.contains(previous)) previous.focus({ preventScroll: true });
    }
  }, [open]);

  useEffect(() => {
    setSelected(ranked[0]?.action.id ?? "");
  }, [ranked]);

  if (!open) return null;

  const run = (action: Entry["action"]) => {
    ui.closePalette();
    // Let the palette close (and focus return) before the action opens its own UI.
    window.setTimeout(() => {
      Promise.resolve()
        .then(() => action.run())
        .catch(ui.toastError);
    }, 0);
  };

  return (
    <div
      className="pal-backdrop"
      onMouseDown={(e) => {
        if (e.target === e.currentTarget) ui.closePalette();
      }}
    >
      <Command
        className="pal"
        label={t("palette.label")}
        shouldFilter={false}
        loop
        value={selected}
        onValueChange={setSelected}
        onKeyDown={(e) => {
          if (e.key === "Escape") {
            e.preventDefault();
            e.stopPropagation();
            ui.closePalette();
          } else if (e.key === "Tab") {
            e.preventDefault();
            const close = e.currentTarget.querySelector("button");
            if (document.activeElement === close) inputRef.current?.focus();
            else close?.focus();
          }
        }}
      >
        <div className="pal-input">
          <IconSearch size={16} aria-hidden />
          <Command.Input
            ref={inputRef}
            autoFocus
            value={query}
            onValueChange={setQuery}
            placeholder={t("palette.placeholder")}
          />
          <button
            type="button"
            className="btn ghost sm"
            aria-label={t("common.close")}
            onClick={ui.closePalette}
            onKeyDown={(e) => {
              if (e.key === "Enter" || e.key === " ") e.stopPropagation();
            }}
          >
            <IconX size={16} aria-hidden />
          </button>
        </div>
        <Command.List className="pal-list">
          <Command.Empty className="pal-empty">{t("palette.empty")}</Command.Empty>
          {groups.map(([group, items]) => (
            <Command.Group key={group} heading={group} className="pal-group">
              {items.map(({ action, title }) => (
                <Command.Item key={action.id} value={action.id} onSelect={() => run(action)} className="pal-item">
                  <span className="pal-title">{title}</span>
                  {action.shortcut && <span className="kbd">{action.shortcut}</span>}
                </Command.Item>
              ))}
            </Command.Group>
          ))}
        </Command.List>
        <div className="pal-foot">
          <span>
            <span className="kbd">↑</span> <span className="kbd">↓</span> {t("palette.hint.move")}
          </span>
          <span>
            <span className="kbd">↵</span> {t("palette.hint.run")}
          </span>
          <span>
            <span className="kbd">Esc</span> {t("palette.hint.close")}
          </span>
          <span className="pal-foot-right">
            <span className="kbd">{modShortcut("K")}</span> {t("palette.hint.toggle")}
          </span>
        </div>
      </Command>
    </div>
  );
}
