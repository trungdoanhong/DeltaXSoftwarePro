// Command palette (Ctrl/Cmd+K): every registered action, searchable in both languages.
// Shown when ui.paletteOpen. Because this component is always mounted (App.tsx), it also
// installs the shell's global shortcuts and hosts the project dialogs the palette can open.
// OWNER: ui-workspace.
import { useEffect, useMemo, useRef, useState } from "react";
import { Command } from "cmdk";
import { IconSearch } from "@tabler/icons-react";
import { useT } from "../../i18n";
import { ui, useUi } from "../../store/ui";
import { listActions, type Action } from "../../workspace/actions";
import { ProjectDialogs } from "../project/ProjectDialogs";
import { modShortcut } from "../ui/platform";
import { syncPanelActions } from "./actions";
import { filterAndRank, groupRanked } from "./match";
import { installGlobalShortcuts } from "./shortcuts";
import "../ui/ui.css";
import "./palette.css";

const SAFETY_GROUP = "palette.group.safety";

interface Entry {
  action: Action;
  title: string;
  group: string;
  keywords?: string[];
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
  const open = useUi((s) => s.paletteOpen);
  const [query, setQuery] = useState("");
  const [selected, setSelected] = useState("");
  const inputRef = useRef<HTMLInputElement>(null);
  const returnFocus = useRef<HTMLElement | null>(null);

  // Snapshot the applicable actions when opening (`when()` reads the state of that moment).
  const entries = useMemo<Entry[]>(() => {
    if (!open) return [];
    syncPanelActions();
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
    return safetyFirst.map((action) => ({
      action,
      title: t(action.titleKey),
      group: t(action.groupKey),
      keywords: action.keywords,
    }));
  }, [open, t]);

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

  const run = (action: Action) => {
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
            e.preventDefault(); // the input is the only stop: keep the focus inside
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
        </div>
        <Command.List className="pal-list">
          <Command.Empty className="pal-empty">{t("palette.empty")}</Command.Empty>
          {groups.map(([group, items]) => (
            <Command.Group key={group} heading={group} className="pal-group">
              {items.map(({ action, title }) => (
                <Command.Item key={action.id} value={action.id} onSelect={() => run(action)} className="pal-item">
                  <span className="pal-title">{title}</span>
                  {action.shortcut === "Esc" ? (
                    // Here Esc closes the palette; everywhere else it is STOP.
                    <span className="pal-esc">
                      <span className="kbd">Esc</span> {t("palette.esc.outside")}
                    </span>
                  ) : (
                    action.shortcut && <span className="kbd">{action.shortcut}</span>
                  )}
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
