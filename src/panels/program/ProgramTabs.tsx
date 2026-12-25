// The open programs of the project as a row of tabs. A tab closes with its × (shown on
// hover): the program stays in the project and comes back from the + menu, which also
// makes a new program or imports one. The … menu renames, deletes, inserts examples, finds.
// OWNER: ui-program.
import {
  IconDots,
  IconFileImport,
  IconFileVector,
  IconGridDots,
  IconPencil,
  IconPlus,
  IconSearch,
  IconFileCode,
  IconSparkles,
  IconTrash,
  IconX,
} from "@tabler/icons-react";
import { useEffect, useRef, useState } from "react";
import type { ProgramId, ProgramMeta, WorkerInfo } from "../../api/types";
import { pathsUi } from "../../features/paths/pathsUi";
import { useT } from "../../i18n";
import { EXAMPLES, type ExampleId } from "./examples";
import { Menu, type MenuAnchor, type MenuEntry } from "../../components/Menu";
import { programName } from "../../api/programState";
import { isActive } from "./runGate";

interface Props {
  /** The programs with a tab, in tab order. */
  programs: ProgramMeta[];
  /** The programs whose tab is closed: the + menu opens them again. */
  closed: ProgramMeta[];
  workers: Record<ProgramId, WorkerInfo>;
  active: ProgramId | null;
  /** The program whose name is being edited in place. */
  renaming: ProgramId | null;
  onSelect: (id: ProgramId) => void;
  onNew: () => void;
  onImport: () => void;
  onRenameStart: (id: ProgramId) => void;
  onRenameCommit: (id: ProgramId, name: string) => void;
  onRenameCancel: () => void;
  onDelete: (id: ProgramId) => void;
  onCloseTab: (id: ProgramId) => void;
  onReopen: (id: ProgramId) => void;
  onInsertExample: (example: ExampleId) => void;
  onFind: () => void;
  /** Shown as the shortcut of "Find". */
  findShortcut: string;
}

interface OpenMenu {
  anchor: MenuAnchor;
  /** The program a right-click was on; null for the "more" button. */
  program: ProgramId | null;
  /** The + menu: new, import, and the closed programs. */
  add?: boolean;
}

function RenameInput({ initial, label, onCommit, onCancel }: { initial: string; label: string; onCommit: (name: string) => void; onCancel: () => void }) {
  const [value, setValue] = useState(initial);
  const input = useRef<HTMLInputElement>(null);
  const done = useRef(false);
  useEffect(() => {
    input.current?.focus();
    input.current?.select();
  }, []);
  const finish = (commit: boolean) => {
    if (done.current) return;
    done.current = true;
    if (commit) onCommit(value);
    else onCancel();
  };
  return (
    <input
      ref={input}
      className="pg-tab-rename"
      aria-label={label}
      value={value}
      spellCheck={false}
      size={Math.max(6, value.length + 1)}
      onChange={(e) => setValue(e.target.value)}
      onBlur={() => finish(true)}
      onKeyDown={(e) => {
        e.stopPropagation();
        if (e.key === "Enter") {
          e.preventDefault();
          finish(true);
        } else if (e.key === "Escape") {
          e.preventDefault();
          finish(false);
        }
      }}
    />
  );
}

export function ProgramTabs(props: Props) {
  const t = useT();
  const { programs, workers, active, renaming } = props;
  const [menu, setMenu] = useState<OpenMenu | null>(null);
  const strip = useRef<HTMLDivElement>(null);

  // Keep the open program's tab in view when there are more tabs than fit.
  useEffect(() => {
    const tab = strip.current?.querySelector<HTMLElement>('[aria-selected="true"]');
    tab?.scrollIntoView({ block: "nearest", inline: "nearest" });
  }, [active, programs.length]);

  const target = menu?.program ?? active;
  const items: MenuEntry[] = [];
  if (menu?.add) {
    items.push(
      { id: "new", label: t("program.new"), icon: <IconPlus size={15} />, onSelect: props.onNew },
      { id: "import", label: t("program.import"), icon: <IconFileImport size={15} />, onSelect: props.onImport },
      "separator",
      { id: "tray", label: t("paths.menu.tray"), icon: <IconGridDots size={15} />, onSelect: () => pathsUi.open("tray") },
      { id: "drawing", label: t("paths.menu.draw"), icon: <IconFileVector size={15} />, onSelect: () => pathsUi.open("drawing") },
    );
    if (props.closed.length > 0) items.push("separator", { heading: t("program.closedTabs") });
    for (const meta of props.closed) {
      items.push({
        id: `reopen-${meta.id}`,
        label: programName(meta),
        icon: <IconFileCode size={15} />,
        onSelect: () => props.onReopen(meta.id),
      });
    }
  } else if (menu) {
    if (target) {
      items.push(
        { id: "rename", label: t("common.rename"), icon: <IconPencil size={15} />, onSelect: () => props.onRenameStart(target) },
        { id: "delete", label: t("program.delete"), icon: <IconTrash size={15} />, danger: true, onSelect: () => props.onDelete(target) },
      );
    }
    if (menu.program === null && active) {
      items.push("separator");
      for (const example of EXAMPLES) {
        items.push({
          id: `example-${example.id}`,
          label: t("program.insertExample", { name: t(example.titleKey) }),
          icon: <IconSparkles size={15} />,
          onSelect: () => props.onInsertExample(example.id),
        });
      }
      items.push("separator", {
        id: "find",
        label: t("program.find"),
        icon: <IconSearch size={15} />,
        hint: props.findShortcut,
        onSelect: props.onFind,
      });
    }
  }

  return (
    <div className="pg-tabs">
      <div className="pg-tab-strip" role="tablist" aria-label={t("program.tabs.label")} ref={strip}>
        {programs.map((meta) => {
          const selected = meta.id === active;
          const running = isActive(workers[meta.id]?.state);
          const failed = workers[meta.id]?.state === "failed" || workers[meta.id]?.state === "faulted";
          if (renaming === meta.id) {
            return (
              <div key={meta.id} className="pg-tab selected editing" role="tab" aria-selected>
                <RenameInput
                  initial={programName(meta)}
                  label={t("program.rename.label")}
                  onCommit={(name) => props.onRenameCommit(meta.id, name)}
                  onCancel={props.onRenameCancel}
                />
              </div>
            );
          }
          const name = programName(meta);
          return (
            <div
              key={meta.id}
              role="tab"
              tabIndex={selected ? 0 : -1}
              aria-selected={selected}
              className={`pg-tab${selected ? " selected" : ""}`}
              title={meta.file}
              onClick={() => props.onSelect(meta.id)}
              onDoubleClick={() => props.onRenameStart(meta.id)}
              onKeyDown={(e) => {
                if (e.key === "Enter" || e.key === " ") {
                  e.preventDefault();
                  props.onSelect(meta.id);
                }
              }}
              onAuxClick={(e) => {
                // Middle click closes, as in a browser.
                if (e.button === 1 && !running) {
                  e.preventDefault();
                  props.onCloseTab(meta.id);
                }
              }}
              onContextMenu={(e) => {
                e.preventDefault();
                props.onSelect(meta.id);
                setMenu({ anchor: { x: e.clientX, y: e.clientY }, program: meta.id });
              }}
            >
              {running ? <span className="pg-tab-dot running" title={t("program.tab.running")} /> : null}
              {!running && failed ? <span className="pg-tab-dot failed" title={t("worker.failed")} /> : null}
              <span className="pg-tab-name">{name}</span>
              {running ? null : (
                <button
                  type="button"
                  className="pg-tab-close"
                  tabIndex={-1}
                  aria-label={t("program.closeTab", { name })}
                  title={t("program.closeTab.hint")}
                  onClick={(e) => {
                    e.stopPropagation();
                    props.onCloseTab(meta.id);
                  }}
                >
                  <IconX size={12} />
                </button>
              )}
            </div>
          );
        })}
      </div>
      <button
        type="button"
        className="btn ghost icon sm"
        title={t("program.add")}
        aria-label={t("program.add")}
        aria-haspopup="menu"
        aria-expanded={menu?.add === true}
        onClick={(e) => {
          const anchor = e.currentTarget;
          setMenu((now) => (now?.add ? null : { anchor, program: null, add: true }));
        }}
      >
        <IconPlus size={16} />
      </button>
      {active ? (
        <button
          type="button"
          className="btn ghost icon sm"
          title={t("program.more")}
          aria-label={t("program.more")}
          aria-haspopup="menu"
          aria-expanded={menu !== null && menu.program === null && !menu.add}
          onClick={(e) => {
            const anchor = e.currentTarget;
            setMenu((now) => (now && now.program === null && !now.add ? null : { anchor, program: null }));
          }}
        >
          <IconDots size={16} />
        </button>
      ) : null}
      {menu && items.length > 0 ? (
        <Menu
          open
          anchor={menu.anchor}
          align={menu.program === null && !menu.add ? "end" : "start"}
          label={t(menu.add ? "program.add" : "program.more")}
          items={items}
          onClose={() => setMenu(null)}
        />
      ) : null}
    </div>
  );
}
