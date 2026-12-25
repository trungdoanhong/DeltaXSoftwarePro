// Device console: everything sent to and received from the devices, plus a command line.
// The log is virtualised (only the visible rows exist) and follows the newest line until
// the user scrolls up. OWNER: ui-core.
import {
  IconArrowBarToDown,
  IconClock,
  IconCopy,
  IconRobot,
  IconSearch,
  IconSend,
  IconTrash,
  IconX,
} from "@tabler/icons-react";
import { deviceInUse } from "../../store/inUse";
import { useVirtualizer } from "@tanstack/react-virtual";
import {
  useCallback,
  useDeferredValue,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type CSSProperties,
  type KeyboardEvent,
  type MouseEvent,
} from "react";
import { api, elbotCalibration, toApiError } from "../../api";
import { homeBlock, homePose } from "../../api/elbotHome";
import { useAccess } from "../../features/access/accessStore";
import { ElbotReview } from "../../features/elbot/ElbotReview";
import type { CommandOrigin, ConfirmCommand, DeviceId, LogLine } from "../../api/types";
import { formatTime } from "../../components/format";
import { patchSettings } from "../../features/settings/settingsStore";
import { useT } from "../../i18n";
import { confirmFor } from "../../components/confirm";
import { ConfirmDialog } from "../../components/ConfirmDialog";
import { useApp, useDevices, useProfile } from "../../store/app";
import { logBuffer, useRing } from "../../store/buffers";
import { ui, useUi } from "../../store/ui";
import type { PanelProps } from "../../workspace/panels";
import { ElbotDiagnostics } from "./ElbotDiagnostics";
import "./ConsolePanel.css";
import {
  CommandHistory,
  DIR_MARK,
  NO_SELECTION,
  filterLog,
  formatLines,
  selectRow,
  selectedLines,
  type RowSelection,
} from "./logView";

/** Who the console shows: the device selected in the app, every device, or one by id. */
type Scope = "active" | "all" | DeviceId;

const HISTORY_KEY = "deltax.console.history";

function loadHistory(): string[] {
  try {
    const saved: unknown = JSON.parse(localStorage.getItem(HISTORY_KEY) ?? "[]");
    return Array.isArray(saved) ? saved.filter((x): x is string => typeof x === "string") : [];
  } catch {
    return [];
  }
}

/** One history for the app, so it survives closing and reopening the panel. */
const commands = new CommandHistory(loadHistory());

function saveHistory() {
  try {
    localStorage.setItem(HISTORY_KEY, JSON.stringify(commands.list().slice(-100)));
  } catch {
    // Private mode or a full disk: the history just lasts for this session.
  }
}

/** Lines sent by something other than the person at the keyboard get a small tag. */
function originTag(origin: CommandOrigin | null): string | null {
  if (!origin || origin.type === "manual") return null;
  return `console.origin.${origin.type}`;
}

export function ConsolePanel(_props: PanelProps) {
  const t = useT();
  const settings = useApp((s) => s.settings);
  const timestamps = settings?.console.timestamps ?? true;
  const showSystem = settings?.console.showSystem ?? false;
  const devices = useDevices();
  const activeId = useUi((s) => s.activeDevice);
  const active = deviceInUse(devices, activeId);

  const [scope, setScope] = useState<Scope>("active");
  const picked = scope !== "active" && scope !== "all" ? devices.find((d) => d.config.id === scope) : undefined;
  // A device that was removed falls back to following the active one.
  const effective: Scope = scope === "all" || picked ? scope : "active";
  const shownDevice = effective === "all" ? null : (picked ?? active)?.config.id ?? null;
  const target = picked ?? active;

  const [filter, setFilter] = useState("");
  const needle = useDeferredValue(filter);
  const version = useRing(logBuffer);
  const lines = useMemo(
    () => filterLog(logBuffer.all(), { device: shownDevice, showSystem, text: needle }),
    // `version` stands for the buffer's contents.
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [version, shownDevice, showSystem, needle],
  );

  const nameOf = useCallback(
    (id: DeviceId) => devices.find((d) => d.config.id === id)?.config.name ?? id,
    [devices],
  );
  const showDevice = effective === "all" && devices.length > 1;
  // One column for the device names, as wide as the longest of them.
  const deviceWidth = Math.min(16, Math.max(0, ...devices.map((d) => d.config.name.length)));

  // ── scrolling: follow the newest line until the user scrolls up ──
  const scrollRef = useRef<HTMLDivElement>(null);
  const [following, setFollowing] = useState(true);
  const virtualizer = useVirtualizer({
    count: lines.length,
    getScrollElement: () => scrollRef.current,
    estimateSize: () => 20,
    getItemKey: (index) => lines[index].seq,
    overscan: 24,
  });
  const totalSize = virtualizer.getTotalSize();
  useLayoutEffect(() => {
    const el = scrollRef.current;
    if (following && el) el.scrollTop = el.scrollHeight;
  }, [following, lines.length, totalSize]);
  const onScroll = () => {
    const el = scrollRef.current;
    if (!el) return;
    const atBottom = el.scrollHeight - el.scrollTop - el.clientHeight < 24;
    if (atBottom !== following) setFollowing(atBottom);
  };

  // ── selection and copy ──
  const [selection, setSelection] = useState<RowSelection>(NO_SELECTION);
  const [copied, setCopied] = useState(false);
  const chosen = useMemo(() => selectedLines(lines, selection), [lines, selection]);

  // Shift-click picks a range of rows; without this the browser would stretch its own text
  // selection to the clicked row instead.
  const onRowMouseDown = (e: MouseEvent) => {
    if (e.shiftKey) e.preventDefault();
  };

  const onRowClick = (e: MouseEvent, line: LogLine) => {
    // Dragging over text selects text; only a plain click selects the row.
    if (!window.getSelection()?.isCollapsed) return;
    const mode = e.shiftKey ? "range" : e.metaKey || e.ctrlKey ? "toggle" : "single";
    setSelection((current) => selectRow(current, lines, line.seq, mode));
  };

  const copy = async () => {
    const marked = window.getSelection();
    const inLog = marked && !marked.isCollapsed && scrollRef.current?.contains(marked.anchorNode);
    const text = inLog
      ? marked.toString()
      : formatLines(chosen.length ? chosen : lines, { timestamps, deviceName: showDevice ? nameOf : null });
    if (!text) return;
    try {
      await navigator.clipboard.writeText(text);
      setCopied(true);
      setTimeout(() => setCopied(false), 1500);
    } catch {
      ui.toast("error", t("console.copyFailed"));
    }
  };

  const onLogKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "c" && chosen.length && window.getSelection()?.isCollapsed) {
      e.preventDefault();
      void copy();
    }
  };

  const clear = () => {
    setSelection(NO_SELECTION);
    api
      .logClear(shownDevice ?? undefined)
      .then(() => {
        if (shownDevice == null) logBuffer.clear();
        else logBuffer.reset(logBuffer.all().filter((line) => line.device !== shownDevice));
      })
      .catch(ui.toastError);
  };

  // ── command line ──
  const [command, setCommand] = useState("");
  const [submitting, setSubmitting] = useState(false);
  const inputRef = useRef<HTMLInputElement>(null);
  const canSend = target?.connection === "connected";
  const targetProfile = useProfile(target?.config.profile);
  // A line that can hurt or lose something waits for the operator's yes.
  const [asking, setAsking] = useState<{ text: string; confirm: ConfirmCommand } | null>(null);

  const engineer = useAccess((s) => s.status?.role === "engineer" && !s.offline);
  const cellMode = useApp((s) => s.cell.mode);
  const engineerElbot = engineer && canSend && target.config.profile === "elbot";
  const remoteElbot = elbotCalibration && engineerElbot;
  const drives = target?.state.robot?.drives;
  const fault = drives?.fault ?? null;
  const faultLabel = fault === "a drive reports a fault" ? t("console.drive.unknown") : fault;
  const canReset = cellMode === "ready" && !drives?.estopPressed && !drives?.motionStop;
  const pose = engineerElbot && target.state.robot ? homePose(target, target.state.robot) : null;
  const [review, setReview] = useState<{ device: DeviceId; fault: string | null; pose?: string } | null>(null);
  const closeReview = useCallback(() => setReview(null), []);
  const [saving, setSaving] = useState<"home" | "drive" | null>(null);
  const reviewing = engineerElbot && review !== null && review.device === target.config.id &&
    review.fault === fault && (fault === null
      ? review.pose === pose && !!target.state.robot && !homeBlock(target, target.state.robot)
      : !!remoteElbot && canReset);
  useEffect(() => {
    if (!reviewing) setReview(null);
  }, [reviewing]);

  // A refusal before admission leaves the draft for manual correction. Never
  // retry a command or clear text the operator typed while awaiting admission.
  const dispatch = async (text: string) => {
    if (!target || submitting) return;
    setSubmitting(true);
    try {
      await api.sendCommand(target.config.id, text);
      commands.add(text);
      saveHistory();
      setCommand(current => current.trim() === text ? "" : current);
      setFollowing(true);
    } catch (error) {
      const { code } = toApiError(error);
      if (target.config.profile === "elbot" && (code === "stopped" || code === "cellFaulted")) {
        ui.toast("warning", t(code === "stopped" ? "console.inspect.stop" : "console.inspect.cell"));
      } else {
        ui.toastError(error);
      }
    } finally {
      setSubmitting(false);
    }
  };

  const send = () => {
    const text = command.trim();
    if (!text || !target || !canSend) return;
    if (saving || reviewing || submitting) return;
    const confirm = confirmFor(targetProfile, text);
    const home = target.config.profile === "elbot" &&
      (text.toUpperCase() === "M209" || confirm?.reason === "homeReference");
    const reset = !!remoteElbot && text.toUpperCase() === "M208";
    if (home || reset) {
      if (home && !engineer) return ui.toast("warning", t("arm.homeEngineer"));
      if (home && text.toUpperCase() !== "M209") return ui.toast("warning", t("error.invalidArgument"));
      if (reset && fault === null) return ui.toast("warning", t("console.drive.none"));
      if (!reset && fault !== null) return ui.toast("warning", t("error.driveFault"));
      if (reset && !canReset) return ui.toast("warning", t("console.drive.blocked"));
      if (home) {
        const robot = target.state.robot;
        const block = robot ? homeBlock(target, robot) : "unavailable";
        if (!pose || block === "unavailable") return ui.toast("warning", t("arm.homeUnavailable"));
        if (block) return ui.toast("warning", t(block === "busy" ? "error.busy" : "arm.homeStopped"));
        setReview({ device: target.config.id, fault: null, pose });
      } else {
        setReview({ device: target.config.id, fault });
      }
      setCommand("");
      setFollowing(true);
      return;
    }
    if (confirm) setAsking({ text, confirm });
    else void dispatch(text);
  };

  const onCommandKey = (e: KeyboardEvent<HTMLInputElement>) => {
    if (e.key === "Enter") {
      e.preventDefault();
      send();
    } else if (e.key === "ArrowUp" || e.key === "ArrowDown") {
      const next = e.key === "ArrowUp" ? commands.previous(command) : commands.next();
      e.preventDefault();
      if (next != null) setCommand(next);
    }
  };

  // Keep the caret at the end after ↑/↓ replaced the text.
  useEffect(() => {
    const el = inputRef.current;
    if (el && document.activeElement === el) el.setSelectionRange(command.length, command.length);
  }, [command]);

  const items = virtualizer.getVirtualItems();
  const copyTitle = chosen.length ? t("console.copySelected", { n: chosen.length }) : t("console.copyAll");

  return (
    <div className="con">
      <div className="con-bar">
        <select
          className="select con-scope"
          aria-label={t("console.scope")}
          value={effective}
          onChange={(e) => {
            setScope(e.target.value);
            setSelection(NO_SELECTION);
          }}
        >
          <option value="active">
            {active ? t("console.scope.active", { name: active.config.name }) : t("console.scope.none")}
          </option>
          <option value="all">{t("console.scope.all")}</option>
          {devices.length > 1
            ? devices.map((d) => (
                <option key={d.config.id} value={d.config.id}>
                  {d.config.name}
                </option>
              ))
            : null}
        </select>
        <label className="con-filter">
          <IconSearch size={14} aria-hidden />
          <input
            type="text"
            value={filter}
            placeholder={t("console.filter")}
            aria-label={t("console.filter")}
            spellCheck={false}
            autoComplete="off"
            onChange={(e) => setFilter(e.target.value)}
          />
          {filter ? (
            <button
              type="button"
              className="con-filter-clear"
              aria-label={t("console.filterClear")}
              title={t("console.filterClear")}
              onClick={() => setFilter("")}
            >
              <IconX size={13} aria-hidden />
            </button>
          ) : null}
        </label>
        <button
          type="button"
          className="btn ghost sm con-toggle"
          aria-pressed={timestamps}
          title={t("console.timestampsHint")}
          onClick={() => void patchSettings((s) => ({ ...s, console: { ...s.console, timestamps: !timestamps } }))}
        >
          <IconClock size={14} aria-hidden />
          <span className="con-label">{t("console.timestamps")}</span>
        </button>
        <button
          type="button"
          className="btn ghost sm con-toggle"
          aria-pressed={showSystem}
          title={t("console.systemHint")}
          onClick={() => void patchSettings((s) => ({ ...s, console: { ...s.console, showSystem: !showSystem } }))}
        >
          <IconRobot size={14} aria-hidden />
          <span className="con-label">{t("console.system")}</span>
        </button>
        <span className="con-bar-end">
          <button
            type="button"
            className="btn ghost sm"
            disabled={lines.length === 0}
            title={copyTitle}
            aria-label={copyTitle}
            onClick={() => void copy()}
          >
            <IconCopy size={14} aria-hidden />
            <span className="con-label">{copied ? t("common.copied") : t("common.copy")}</span>
          </button>
          <button
            type="button"
            className="btn ghost sm"
            disabled={lines.length === 0 && !filter}
            title={t("console.clearHint")}
            aria-label={t("console.clear")}
            onClick={clear}
          >
            <IconTrash size={14} aria-hidden />
            <span className="con-label">{t("console.clear")}</span>
          </button>
        </span>
      </div>

      <div className="con-log-wrap">
        <div
          className="con-log scroll"
          ref={scrollRef}
          tabIndex={0}
          role="log"
          aria-label={t("console.log")}
          style={showDevice ? ({ "--con-dev-width": `${deviceWidth}ch` } as CSSProperties) : undefined}
          onScroll={onScroll}
          onKeyDown={onLogKeyDown}
        >
          {lines.length === 0 ? (
            <div className="con-empty">{filter.trim() ? t("console.noMatch") : t("console.empty")}</div>
          ) : (
            <div className="con-size" style={{ height: totalSize }}>
              <div className="con-rows" style={{ transform: `translateY(${items[0]?.start ?? 0}px)` }}>
                {items.map((item) => {
                  const line = lines[item.index];
                  const tag = originTag(line.origin);
                  return (
                    <div
                      key={item.key}
                      ref={virtualizer.measureElement}
                      data-index={item.index}
                      className="con-row"
                      data-dir={line.dir}
                      data-selected={selection.seqs.has(line.seq)}
                      onMouseDown={onRowMouseDown}
                      onClick={(e) => onRowClick(e, line)}
                    >
                      {timestamps ? <span className="con-ts">{formatTime(line.ts)}</span> : null}
                      {showDevice && line.device != null ? <span className="con-dev">{nameOf(line.device)}</span> : null}
                      <span className="con-mark" aria-hidden>
                        {DIR_MARK[line.dir]}
                      </span>
                      <span className="con-text">{line.text}</span>
                      {tag ? <span className="con-origin">{t(tag)}</span> : null}
                    </div>
                  );
                })}
              </div>
            </div>
          )}
        </div>
        {!following && lines.length ? (
          <button type="button" className="btn sm con-latest" onClick={() => setFollowing(true)}>
            <IconArrowBarToDown size={14} aria-hidden />
            {t("console.latest")}
          </button>
        ) : null}
      </div>

      {remoteElbot && fault !== null && !reviewing && !saving ? (
        <div className="con-home">
          <strong>{target.config.name} · {faultLabel}</strong>
          {!canReset ? <div>{t(cellMode === "faulted" ? "console.drive.cell" : "console.drive.blocked")}</div> : null}
          <div className="con-home-actions">
            <button className="btn" type="button" disabled={!canReset || !!asking}
              onClick={() => setReview({ device: target.config.id, fault })}>
              {t("console.drive.review")}
            </button>
          </div>
        </div>
      ) : null}
      {reviewing ? (
        <ElbotReview
          key={review.device}
          device={review.device}
          fault={review.fault}
          faultLabel={faultLabel}
          name={target.config.name}
          close={closeReview}
          saving={setSaving}
        />
      ) : null}
      {saving ? <div className="con-home" role="status">{t(saving === "drive" ? "console.drive.wait" : "console.elbot.wait")}</div> : null}
      <div className="con-cmd" data-disabled={!canSend}>
        {target?.config.profile === "elbot" && !elbotCalibration && !reviewing && !saving &&
          <ElbotDiagnostics key={target.config.id} target={target} />}
        <span className="con-prompt" title={target?.config.name}>
          {target ? target.config.name : t("console.scope.none")}
          <span aria-hidden> ›</span>
        </span>
        <input
          ref={inputRef}
          type="text"
          className="input con-input"
          value={command}
          disabled={!canSend || reviewing || !!saving}
          placeholder={canSend ? t("console.commandPlaceholder") : t("console.commandDisabled")}
          aria-label={t("console.command")}
          spellCheck={false}
          autoComplete="off"
          autoCapitalize="off"
          autoCorrect="off"
          onChange={(e) => {
            commands.resetCursor();
            setCommand(e.target.value);
          }}
          onKeyDown={onCommandKey}
        />
        <button
          type="button"
          className="btn sm primary"
          disabled={!canSend || submitting || reviewing || !!saving || !command.trim()}
          title={t("console.sendHint")}
          onClick={send}
        >
          <IconSend size={14} aria-hidden />
          <span className="con-label">{t("console.send")}</span>
        </button>
      </div>
      {asking ? (
        <ConfirmDialog
          title={t("console.confirm.title", { line: asking.text })}
          body={<p>{t(`confirm.${asking.confirm.reason}`)}</p>}
          confirmLabel={t("console.confirm.send")}
          cancelLabel={t("common.cancel")}
          danger
          onCancel={() => {
            setAsking(null);
            inputRef.current?.focus();
          }}
          onConfirm={() => {
            const text = asking.text;
            setAsking(null);
            void dispatch(text);
            inputRef.current?.focus();
          }}
        />
      ) : null}
    </div>
  );
}
