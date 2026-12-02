// The programs of the project as a row of tabs, with new / rename / delete / import.
// OWNER: ui-program.
import {
  IconDots,
  IconFileImport,
  IconPencil,
  IconPlus,
  IconSearch,
  IconSparkles,
  IconTrash,
} from "@tabler/icons-react";
import { useEffect, useRef, useState } from "react";
import type { ProgramId, ProgramMeta, WorkerInfo } from "../../api/types";
import { useT } from "../../i18n";
import { EXAMPLES, type ExampleId } from "./examples";
import { PopMenu, type MenuItem } from "./Overlays";
import { programName } from "./programActions";
import { isActive } from "./runGate";

interface Props {
  programs: ProgramMeta[];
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
  onInsertExample: (example: ExampleId) => void;
  onFind: () => void;
  /** Shown as the shortcut of "Find". */
  findShortcut: string;
}

interface OpenMenu {
  x: number;
  y: number;
  /** The program a right-click was on; null for the "more" button. */
  program: ProgramId | null;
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
  const items: MenuItem[] = [];
  if (menu) {
    if (menu.program === null) {
      items.push(
        { id: "new", label: t("program.new"), icon: <IconPlus size={15} />, run: props.onNew },
        { id: "import", label: t("program.import"), icon: <IconFileImport size={15} />, run: props.onImport },
      );
    }
    if (target) {
      items.push(
        {
          id: "rename",
          label: t("common.rename"),
          icon: <IconPencil size={15} />,
          separated: menu.program === null,
          run: () => props.onRenameStart(target),
        },
        { id: "delete", label: t("program.delete"), icon: <IconTrash size={15} />, danger: true, run: () => props.onDelete(target) },
      );
    }
    if (menu.program === null && active) {
      EXAMPLES.forEach((example, index) => {
        items.push({
          id: `example-${example.id}`,
          label: t("program.insertExample", { name: t(example.titleKey) }),
          icon: <IconSparkles size={15} />,
          separated: index === 0,
          run: () => props.onInsertExample(example.id),
        });
      });
      items.push({
        id: "find",
        label: t("program.find"),
        icon: <IconSearch size={15} />,
        hint: props.findShortcut,
        separated: true,
        run: props.onFind,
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
          return (
            <button
              key={meta.id}
              type="button"
              role="tab"
              aria-selected={selected}
              className={`pg-tab${selected ? " selected" : ""}`}
              title={meta.file}
              onClick={() => props.onSelect(meta.id)}
              onDoubleClick={() => props.onRenameStart(meta.id)}
              onContextMenu={(e) => {
                e.preventDefault();
                props.onSelect(meta.id);
                setMenu({ x: e.clientX, y: e.clientY, program: meta.id });
              }}
            >
              {running ? <span className="pg-tab-dot running" title={t("program.tab.running")} /> : null}
              {!running && failed ? <span className="pg-tab-dot failed" title={t("worker.failed")} /> : null}
              <span className="pg-tab-name">{programName(meta)}</span>
            </button>
          );
        })}
      </div>
      <button type="button" className="btn ghost icon sm" title={t("program.new")} aria-label={t("program.new")} onClick={props.onNew}>
        <IconPlus size={16} />
      </button>
      <button
        type="button"
        className="btn ghost icon sm"
        title={t("program.more")}
        aria-label={t("program.more")}
        aria-haspopup="menu"
        aria-expanded={menu?.program === null}
        onClick={(e) => {
          const box = e.currentTarget.getBoundingClientRect();
          setMenu({ x: box.right - 200, y: box.bottom + 4, program: null });
        }}
      >
        <IconDots size={16} />
      </button>
      {menu && items.length > 0 ? (
        <PopMenu x={menu.x} y={menu.y} label={t("program.more")} items={items} onClose={() => setMenu(null)} />
      ) : null}
    </div>
  );
}
