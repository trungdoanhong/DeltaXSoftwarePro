// Variables panel: the project's variables, live. Grouped by dotted prefix, filterable,
// simple values edited in place, structured values shown read-only.
// OWNER: ui-program.
import {
  IconChevronRight,
  IconCopy,
  IconFoldDown,
  IconFoldUp,
  IconPin,
  IconPinFilled,
  IconPlus,
  IconSearch,
  IconTrash,
  IconVariable,
  IconX,
} from "@tabler/icons-react";
import { useVirtualizer } from "@tanstack/react-virtual";
import { memo, useCallback, useEffect, useMemo, useRef, useState } from "react";
import { api } from "../../api";
import type { VarEntry, VarValue } from "../../api/types";
import { formatTime } from "../../components/format";
import { useT } from "../../i18n";
import { EditFeederTray } from "../../features/templates/FeederTray";
import { useApp } from "../../store/app";
import { ui } from "../../store/ui";
import type { PanelProps } from "../../workspace/panels";
import { ConfirmDialog } from "../../components/ConfirmDialog";
import {
  buildTree,
  cleanName,
  editText,
  flattenTree,
  groupPaths,
  isSimple,
  isValidName,
  itemCount,
  matchesFilter,
  namesKey,
  parseInput,
  parseLoose,
  prettyValue,
  previewValue,
  type Row,
} from "./values";
import "./VariablesPanel.css";

const ROW_HEIGHT = 28;
/** How long a changed value stays highlighted. */
const FLASH_MS = 900;
/** The table repaints at most this often, however fast the variables change. */
const REFRESH_MS = 100;
const NO_GROUPS: ReadonlySet<string> = new Set();

/** The variables of the store, delivered at most every REFRESH_MS. */
function useLiveVars(): Record<string, VarEntry> {
  const [vars, setVars] = useState(() => useApp.getState().vars);
  useEffect(() => {
    let latest = useApp.getState().vars;
    let applied = 0;
    let timer: ReturnType<typeof setTimeout> | null = null;
    setVars(latest);
    const unsubscribe = useApp.subscribe((state) => {
      if (state.vars === latest) return;
      latest = state.vars;
      if (timer !== null) return;
      const wait = Math.max(0, applied + REFRESH_MS - performance.now());
      timer = setTimeout(() => {
        timer = null;
        applied = performance.now();
        setVars(latest);
      }, wait);
    });
    return () => {
      unsubscribe();
      if (timer !== null) clearTimeout(timer);
    };
  }, []);
  return vars;
}

async function store(name: string, value: VarValue, persistent: boolean): Promise<boolean> {
  try {
    await api.setVar(name, value, persistent);
    return true;
  } catch (e) {
    ui.toastError(e);
    return false;
  }
}

// ── rows ──

interface RowActions {
  select: (name: string) => void;
  startEdit: (name: string) => void;
  endEdit: () => void;
  remove: (name: string) => void;
}

interface VarRowProps {
  entry: VarEntry;
  label: string;
  depth: number;
  selected: boolean;
  editing: boolean;
  /** Changes before this moment do not flash (they happened before the panel opened). */
  flashAfter: number;
  actions: RowActions;
}

function InlineEditor({ entry, onDone }: { entry: VarEntry; onDone: () => void }) {
  const t = useT();
  const [text, setText] = useState(() => editText(entry.value));
  const [bad, setBad] = useState(false);
  const input = useRef<HTMLInputElement>(null);
  const finished = useRef(false);
  useEffect(() => {
    input.current?.focus();
    input.current?.select();
  }, []);
  const commit = () => {
    if (finished.current) return;
    const value =
      entry.value.type === "number" || entry.value.type === "text" ? parseInput(entry.value.type, text) : parseLoose(text);
    if (value === null) {
      setBad(true);
      return;
    }
    finished.current = true;
    onDone();
    if (text !== editText(entry.value)) void store(entry.name, value, entry.persistent);
  };
  const cancel = () => {
    finished.current = true;
    onDone();
  };
  return (
    <input
      ref={input}
      className={`vr-edit${bad ? " bad" : ""}`}
      value={text}
      spellCheck={false}
      inputMode={entry.value.type === "number" ? "decimal" : undefined}
      aria-label={t("variables.edit", { name: entry.name })}
      aria-invalid={bad}
      title={bad ? t("variables.error.number") : undefined}
      onChange={(e) => {
        setText(e.target.value);
        setBad(false);
      }}
      onBlur={() => {
        // Leaving with a value that does not fit drops the edit rather than trapping the focus.
        if (bad) cancel();
        else commit();
      }}
      onKeyDown={(e) => {
        e.stopPropagation();
        if (e.key === "Enter") {
          e.preventDefault();
          commit();
        } else if (e.key === "Escape") {
          e.preventDefault();
          cancel();
        }
      }}
    />
  );
}

const VarRow = memo(function VarRow({ entry, label, depth, selected, editing, flashAfter, actions }: VarRowProps) {
  const t = useT();
  const { value } = entry;
  const fresh = entry.updatedAt > flashAfter && Date.now() - entry.updatedAt < FLASH_MS;
  const simple = isSimple(value);

  let cell;
  if (editing && value.type !== "bool" && simple) {
    cell = <InlineEditor entry={entry} onDone={actions.endEdit} />;
  } else if (value.type === "bool") {
    cell = (
      <label className="vr-switch" title={t("variables.toggle", { name: entry.name })}>
        <input
          type="checkbox"
          checked={value.value}
          aria-label={t("variables.toggle", { name: entry.name })}
          onChange={(e) => void store(entry.name, { type: "bool", value: e.target.checked }, entry.persistent)}
        />
        <span className="vr-switch-track" aria-hidden />
        <span className="vr-value-text">{value.value ? "true" : "false"}</span>
      </label>
    );
  } else if (simple) {
    cell = (
      <button
        type="button"
        className={`vr-value-button ${value.type}`}
        title={t("variables.edit", { name: entry.name })}
        onClick={() => actions.startEdit(entry.name)}
      >
        <span className="vr-value-text">{value.type === "null" ? t("variables.empty") : previewValue(value, 120)}</span>
      </button>
    );
  } else {
    const count = itemCount(value);
    cell = (
      <button
        type="button"
        className={`vr-value-button structured ${value.type}`}
        title={t("variables.inspect", { name: entry.name })}
        onClick={() => actions.select(entry.name)}
      >
        <span className="vr-type">{t(`variables.type.${value.type}`)}</span>
        <span className="vr-value-text">{previewValue(value, 120)}</span>
        {count !== null && value.type !== "matrix" ? <span className="vr-items">{count}</span> : null}
      </button>
    );
  }

  return (
    <div
      className={`vr-row var${selected ? " selected" : ""}`}
      role="row"
      aria-selected={selected}
      onMouseDown={() => actions.select(entry.name)}
    >
      <div className="vr-cell vr-name" role="cell" style={{ paddingLeft: 8 + depth * 14 }} title={`#${entry.name}`}>
        <span className="vr-name-text">{label}</span>
      </div>
      <div className="vr-cell vr-value" role="cell">
        <span key={editing ? "editing" : entry.updatedAt} className={`vr-value-wrap${fresh && !editing ? " flash" : ""}`}>
          {cell}
        </span>
      </div>
      <div className="vr-cell vr-time" role="cell">
        {formatTime(entry.updatedAt, false)}
      </div>
      <div className="vr-cell vr-tools" role="cell">
        <button
          type="button"
          className={`vr-tool pin${entry.persistent ? " on" : ""}`}
          aria-pressed={entry.persistent}
          title={entry.persistent ? t("variables.pin.on") : t("variables.pin.off")}
          aria-label={entry.persistent ? t("variables.pin.on") : t("variables.pin.off")}
          onClick={() => void store(entry.name, entry.value, !entry.persistent)}
        >
          {entry.persistent ? <IconPinFilled size={14} /> : <IconPin size={14} />}
        </button>
        <button
          type="button"
          className="vr-tool delete"
          title={t("variables.delete")}
          aria-label={`${t("variables.delete")} #${entry.name}`}
          onClick={() => actions.remove(entry.name)}
        >
          <IconTrash size={14} />
        </button>
      </div>
    </div>
  );
});

interface GroupRowProps {
  path: string;
  label: string;
  depth: number;
  count: number;
  open: boolean;
  onToggle: (path: string) => void;
}

const GroupRow = memo(function GroupRow({ path, label, depth, count, open, onToggle }: GroupRowProps) {
  return (
    <div className="vr-row group" role="row">
      <div className="vr-group-cell" role="cell">
        <button
          type="button"
          className="vr-group"
          style={{ paddingLeft: 4 + depth * 14 }}
          aria-expanded={open}
          onClick={() => onToggle(path)}
        >
          <IconChevronRight size={13} className={`vr-chevron${open ? " open" : ""}`} aria-hidden />
          <span className="vr-name-text">{label}</span>
          <span className="vr-group-count">{count}</span>
        </button>
      </div>
    </div>
  );
});

// ── add a variable ──

function AddForm({ existing, onClose }: { existing: Record<string, VarEntry>; onClose: () => void }) {
  const t = useT();
  const [name, setName] = useState("");
  const [value, setValue] = useState("");
  const [persistent, setPersistent] = useState(false);
  const [tried, setTried] = useState(false);
  const [busy, setBusy] = useState(false);
  const input = useRef<HTMLInputElement>(null);
  useEffect(() => input.current?.focus(), []);

  const clean = cleanName(name);
  const parsed = parseLoose(value);
  const problem = !isValidName(clean) ? t("variables.error.name") : clean in existing ? t("variables.error.exists") : null;

  const submit = async () => {
    setTried(true);
    if (problem || busy) return;
    setBusy(true);
    const stored = await store(clean, parsed, persistent);
    setBusy(false);
    if (stored) onClose();
  };

  return (
    <form
      className="vr-add"
      onSubmit={(e) => {
        e.preventDefault();
        void submit();
      }}
      onKeyDown={(e) => {
        if (e.key === "Escape") {
          e.preventDefault();
          e.stopPropagation();
          onClose();
        }
      }}
    >
      <label className="vr-add-field name">
        <span className="label">{t("variables.add.name")}</span>
        <span className="vr-add-name">
          <span className="vr-hash" aria-hidden>
            #
          </span>
          <input
            ref={input}
            className="input"
            value={name}
            spellCheck={false}
            placeholder={t("variables.add.namePlaceholder")}
            aria-invalid={tried && problem !== null}
            onChange={(e) => setName(e.target.value)}
          />
        </span>
      </label>
      <label className="vr-add-field value">
        <span className="label">{t("variables.add.value")}</span>
        <input
          className="input"
          value={value}
          spellCheck={false}
          placeholder={t("variables.add.valuePlaceholder")}
          onChange={(e) => setValue(e.target.value)}
        />
      </label>
      <div className="vr-add-foot">
        <label className="vr-add-keep">
          <input type="checkbox" checked={persistent} onChange={(e) => setPersistent(e.target.checked)} />
          {t("variables.add.persistent")}
        </label>
        <span className="grow" />
        <button type="button" className="btn sm" onClick={onClose}>
          {t("common.cancel")}
        </button>
        <button type="submit" className="btn primary sm" disabled={busy}>
          {t("common.add")}
        </button>
      </div>
      <div className={`vr-add-note${tried && problem ? " bad" : ""}`} role={tried && problem ? "alert" : undefined}>
        {tried && problem ? problem : t("variables.add.detected", { type: t(`variables.type.${parsed.type}`) })}
      </div>
    </form>
  );
}

// ── read-only view of a structured value ──

function Inspector({ entry, onClose }: { entry: VarEntry; onClose: () => void }) {
  const t = useT();
  const [copied, setCopied] = useState(false);
  const text = useMemo(() => prettyValue(entry.value), [entry.value]);
  const count = itemCount(entry.value);
  const copy = async () => {
    try {
      await navigator.clipboard.writeText(text);
      setCopied(true);
      setTimeout(() => setCopied(false), 1500);
    } catch (e) {
      ui.toastError(e);
    }
  };
  return (
    <section className="vr-inspector" aria-label={`#${entry.name}`}>
      <header className="vr-inspector-head">
        <span className="vr-inspector-name" title={`#${entry.name}`}>
          #{entry.name}
        </span>
        <span className="chip">{t(`variables.type.${entry.value.type}`)}</span>
        {count !== null ? (
          <span className="vr-inspector-count">{t(count === 1 ? "variables.items.one" : "variables.items", { n: count })}</span>
        ) : null}
        <span className="grow" />
        <button type="button" className="btn ghost sm" onClick={() => void copy()}>
          <IconCopy size={14} aria-hidden />
          {copied ? t("common.copied") : t("common.copy")}
        </button>
        <button
          type="button"
          className="btn ghost icon sm"
          title={t("variables.inspect.close")}
          aria-label={t("variables.inspect.close")}
          onClick={onClose}
        >
          <IconX size={14} />
        </button>
      </header>
      <pre className="vr-inspector-body selectable">{text}</pre>
      <p className="vr-inspector-note">{t("variables.inspect.readOnly")}</p>
    </section>
  );
}

// ── the panel ──

export function VariablesPanel(_props: PanelProps) {
  const trayKey = useApp(s => s.project?.path + ":" + s.vars.Tray?.updatedAt);
  const t = useT();
  const vars = useLiveVars();
  const [filter, setFilter] = useState("");
  const [collapsed, setCollapsed] = useState<ReadonlySet<string>>(NO_GROUPS);
  const [selected, setSelected] = useState<string | null>(null);
  const [editing, setEditing] = useState<string | null>(null);
  const [adding, setAdding] = useState(false);
  const [deleting, setDeleting] = useState<string | null>(null);
  const flashAfter = useRef(Date.now()).current;
  const scroller = useRef<HTMLDivElement>(null);

  const total = Object.keys(vars).length;
  const filtering = filter.trim() !== "";
  const names = useMemo(() => {
    const all = Object.keys(vars);
    return filtering ? all.filter((name) => matchesFilter(vars[name], filter)) : all;
  }, [vars, filter, filtering]);
  // The tree depends on the set of names only, not on the values that change all the time.
  const key = namesKey(names);
  const tree = useMemo(() => buildTree(names), [key]);
  const rows = useMemo<Row[]>(() => flattenTree(tree, filtering ? NO_GROUPS : collapsed), [tree, collapsed, filtering]);
  const groups = useMemo(() => groupPaths(tree), [tree]);

  const virtualizer = useVirtualizer({
    count: rows.length,
    getScrollElement: () => scroller.current,
    estimateSize: () => ROW_HEIGHT,
    overscan: 10,
    getItemKey: (index) => rows[index]?.key ?? index,
  });

  const actions = useMemo<RowActions>(
    () => ({
      select: (name) => setSelected(name),
      startEdit: (name) => {
        setSelected(name);
        setEditing(name);
      },
      endEdit: () => setEditing(null),
      remove: (name) => setDeleting(name),
    }),
    [],
  );
  const toggleGroup = useCallback((path: string) => {
    setCollapsed((current) => {
      const next = new Set(current);
      if (next.has(path)) next.delete(path);
      else next.add(path);
      return next;
    });
  }, []);

  const selectedEntry = selected ? vars[selected] : undefined;
  const inspected = selectedEntry && !isSimple(selectedEntry.value) ? selectedEntry : null;
  const doomed = deleting ? vars[deleting] : undefined;

  // The inspector takes room at the bottom of the list: keep its row in view.
  const inspectedName = inspected?.name ?? null;
  useEffect(() => {
    if (inspectedName === null) return;
    const index = rows.findIndex((row) => row.kind === "var" && row.name === inspectedName);
    if (index < 0) return;
    const frame = requestAnimationFrame(() => virtualizer.scrollToIndex(index, { align: "auto" }));
    return () => cancelAnimationFrame(frame);
  }, [inspectedName]);

  const allCollapsed = groups.length > 0 && groups.every((path) => collapsed.has(path));

  const confirmDelete = async (name: string) => {
    setDeleting(null);
    if (selected === name) setSelected(null);
    try {
      await api.deleteVar(name);
    } catch (e) {
      ui.toastError(e);
    }
  };

  return (
    <div className="vr-root">
      <div className="vr-toolbar">
        <EditFeederTray key={trayKey}/>
        <label className="vr-filter">
          <IconSearch size={14} aria-hidden />
          <input
            type="text"
            value={filter}
            spellCheck={false}
            placeholder={t("variables.filter.placeholder")}
            aria-label={t("variables.filter.placeholder")}
            onChange={(e) => setFilter(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Escape" && filter) {
                e.preventDefault();
                e.stopPropagation();
                setFilter("");
              }
            }}
          />
          {filter ? (
            <button type="button" className="vr-filter-clear" title={t("variables.filter.clear")} aria-label={t("variables.filter.clear")} onClick={() => setFilter("")}>
              <IconX size={13} />
            </button>
          ) : null}
        </label>
        {groups.length > 0 && !filtering ? (
          <button
            type="button"
            className="btn ghost icon"
            title={allCollapsed ? t("variables.expandAll") : t("variables.collapseAll")}
            aria-label={allCollapsed ? t("variables.expandAll") : t("variables.collapseAll")}
            onClick={() => setCollapsed(allCollapsed ? NO_GROUPS : new Set(groups))}
          >
            {allCollapsed ? <IconFoldDown size={16} /> : <IconFoldUp size={16} />}
          </button>
        ) : null}
        <button type="button" className="btn" aria-expanded={adding} onClick={() => setAdding(!adding)}>
          <IconPlus size={15} aria-hidden />
          <span className="vr-add-label">{t("variables.add")}</span>
        </button>
      </div>

      {adding ? <AddForm existing={vars} onClose={() => setAdding(false)} /> : null}

      {total === 0 ? (
        <div className="vr-none">
          <IconVariable size={30} stroke={1.5} className="vr-none-icon" aria-hidden />
          <h2 className="vr-none-title">{t("variables.none.title")}</h2>
          <p className="vr-none-text">{t("variables.none.text")}</p>
          {adding ? null : (
            <button type="button" className="btn primary" onClick={() => setAdding(true)}>
              <IconPlus size={15} aria-hidden />
              {t("variables.add")}
            </button>
          )}
        </div>
      ) : (
        <div className="vr-table" role="table" aria-label={t("panel.variables.title")} aria-rowcount={rows.length}>
          <div className="vr-head" role="row">
            <div className="vr-cell vr-name" role="columnheader">
              {t("variables.col.name")}
            </div>
            <div className="vr-cell vr-value" role="columnheader">
              {t("variables.col.value")}
            </div>
            <div className="vr-cell vr-time" role="columnheader">
              {t("variables.col.updated")}
            </div>
            <div className="vr-cell vr-tools" role="columnheader" aria-hidden />
          </div>
          <div className="vr-scroll" ref={scroller} role="rowgroup">
            {rows.length === 0 ? (
              <div className="vr-nomatch">
                <span>{t("variables.noMatch", { filter: filter.trim() })}</span>
                <button type="button" className="btn sm" onClick={() => setFilter("")}>
                  {t("variables.filter.clear")}
                </button>
              </div>
            ) : (
              <div className="vr-size" style={{ height: virtualizer.getTotalSize() }}>
                {virtualizer.getVirtualItems().map((item) => {
                  const row = rows[item.index];
                  if (!row) return null;
                  const entry = row.kind === "var" ? vars[row.name] : undefined;
                  return (
                    <div key={item.key} className="vr-slot" style={{ height: ROW_HEIGHT, transform: `translateY(${item.start}px)` }}>
                      {row.kind === "group" ? (
                        <GroupRow path={row.path} label={row.label} depth={row.depth} count={row.count} open={row.open} onToggle={toggleGroup} />
                      ) : entry ? (
                        <VarRow
                          entry={entry}
                          label={row.label}
                          depth={row.depth}
                          selected={selected === row.name}
                          editing={editing === row.name}
                          flashAfter={flashAfter}
                          actions={actions}
                        />
                      ) : null}
                    </div>
                  );
                })}
              </div>
            )}
          </div>
        </div>
      )}

      {inspected ? <Inspector entry={inspected} onClose={() => setSelected(null)} /> : null}

      {total > 0 ? (
        <div className="vr-foot">
          {filtering
            ? t("variables.countFiltered", { shown: names.length, n: total })
            : t(total === 1 ? "variables.count.one" : "variables.count", { n: total })}
        </div>
      ) : null}

      {doomed ? (
        <ConfirmDialog
          title={t("variables.delete.title", { name: doomed.name })}
          body={t("variables.delete.body")}
          confirmLabel={t("common.delete")}
          cancelLabel={t("common.cancel")}
          danger
          onCancel={() => setDeleting(null)}
          onConfirm={() => void confirmDelete(doomed.name)}
        />
      ) : null}
    </div>
  );
}
