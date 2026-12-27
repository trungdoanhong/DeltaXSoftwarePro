// Program panel: the GScript editor with run / stop, problems and output.
// OWNER: ui-program.
import { taskReporter, trialReporter } from "../../workspace/tasks";
import { diagnosticText } from "../../i18n/diagnosticsVi";
import {
  IconAlertTriangle,
  IconBook2,
  IconCheck,
  IconChevronDown,
  IconChevronUp,
  IconCode,
  IconFlask,
  IconFileImport,
  IconInfoCircle,
  IconLock,
  IconPlayerPlayFilled,
  IconPlayerStopFilled,
  IconPlus,
  IconSparkles,
  IconTrash,
  IconWand,
  IconX,
} from "@tabler/icons-react";
import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
  type KeyboardEvent as ReactKeyboardEvent,
  type PointerEvent as ReactPointerEvent,
  type RefObject,
} from "react";
import { api } from "../../api";
import type { DryRunReport, ProgramId, ProgramMeta, ReferenceItem, WorkerInfo } from "../../api/types";
import { realDevices, textCheck } from "../../api/programCheck";
import { Spinner } from "../../components/Spinner";
import { useT } from "../../i18n";
import { useApp } from "../../store/app";
import { outputBuffer } from "../../store/buffers";
import { programInsert } from "../../store/programInsert";
import { ui, useUi } from "../../store/ui";
import { closeProgramTab, openProgramTab, useLayout } from "../../workspace/layoutStore";
import { naturalCompare } from "../variables/values";
import type { EditorData } from "./completion";
import { hasErrors, type SessionSnapshot } from "./docSession";
import { EXAMPLES, type ExampleId } from "./examples";
import { useMakers } from "./makers";
import { openPanel, type PanelProps } from "../../workspace/panels";
import { GScriptEditor, type EditorHandle, type EditorText } from "./GScriptEditor";
import { DryRunPane } from "./DryRunPane";
import { OutputPane } from "./OutputPane";
import { programName } from "../../api/programState";
import { ConfirmDialog } from "../../components/ConfirmDialog";
import { Menu } from "../../components/Menu";
import { modShortcut } from "../../components/platform";
import { ProblemsList } from "./ProblemsList";
import {
  blockText,
  deleteProgram,
  exampleText,
  importPrograms,
  newProgram,
  renameProgram,
  runProgram,
  setProgramChecked,
  setProgramDevice,
  stopProgram,
} from "./programActions";
import { ProgramTabs } from "./ProgramTabs";
import { loadReference, localized } from "./referenceData";
import { isActive, runBlock, type GateDevice } from "./runGate";
import { sessionFor } from "./sessions";
import "./ProgramPanel.css";


// ── what the bottom pane looked like, kept while the panel is closed ──

type BottomTab = "problems" | "output" | "dryRun";
const bottomMemory = { tab: "problems" as BottomTab, open: true, height: 170 };
/** Each program's last dry run, kept while the app is open. */
const dryRuns = new Map<ProgramId, DryRunReport>();

/** The state to name: a program that ran and was stopped is "stopped", not "idle". */
function stateLabel(worker: WorkerInfo | undefined): WorkerInfo["state"] | "stopped" {
  if (!worker) return "idle";
  return worker.state === "idle" && worker.finishedAt != null ? "stopped" : worker.state;
}

function chipClass(state: WorkerInfo["state"] | undefined): string {
  if (state === "completed") return "chip ok";
  if (state === "failed" || state === "faulted") return "chip bad";
  if (isActive(state)) return "chip accent";
  return "chip";
}

/**
 * "Make from…": the helpers that write a program or a list of points for the user (tray,
 * drawing), in sight on the toolbar. They are also under the tab strip's "+".
 */
function MakeFromButton() {
  const t = useT();
  const makers = useMakers();
  const [open, setOpen] = useState(false);
  const button = useRef<HTMLButtonElement>(null);
  return (
    <>
      <button
        type="button"
        className="btn ghost sm pg-make"
        title={t("program.makeFrom.hint")}
        aria-haspopup="menu"
        aria-expanded={open}
        ref={button}
        onClick={() => setOpen((now) => !now)}
      >
        <IconWand size={14} aria-hidden />
        <span className="pg-make-label">{t("program.makeFrom")}</span>
      </button>
      <Menu
        open={open}
        anchor={button.current}
        label={t("program.makeFrom")}
        items={makers}
        onClose={() => setOpen(false)}
      />
    </>
  );
}

function SaveIndicator({ snapshot }: { snapshot: SessionSnapshot }) {
  const t = useT();
  const { status } = snapshot;
  if (status === "failed") return null;
  let icon = <IconCheck size={14} aria-hidden />;
  let text = t("program.save.saved");
  let tone = "";
  if (status === "loading") {
    icon = <Spinner size={13} />;
    text = t("common.loading");
  } else if (status === "dirty" || status === "saving") {
    icon = <Spinner size={13} />;
    text = t("program.save.saving");
  } else if (status === "error") {
    icon = <IconAlertTriangle size={14} aria-hidden />;
    text = t("program.save.error");
    tone = " warn";
  } else if (status === "conflict") {
    icon = <IconAlertTriangle size={14} aria-hidden />;
    text = t("program.save.conflict");
    tone = " warn";
  }
  return (
    <span className={`pg-save${tone}`} role="status" aria-live="polite" title={snapshot.error?.message ?? text}>
      {icon}
      <span className="pg-save-text">{text}</span>
    </span>
  );
}

interface ViewProps {
  meta: ProgramMeta;
  editor: RefObject<EditorHandle | null>;
}

/** Everything below the tabs, for the open program. */
function ProgramView({ meta, editor }: ViewProps) {
  const t = useT();
  const language = useApp((s) => s.settings?.language ?? "en");
  const session = useMemo(() => sessionFor(meta.id), [meta.id]);
  const snapshot = useSyncExternalStore(session.subscribe, session.getSnapshot);
  const worker = useApp((s) => s.workers[meta.id]);
  const cellMode = useApp((s) => s.cell.mode);
  const devicesById = useApp((s) => s.devices);
  const deviceOrder = useApp((s) => s.deviceOrder);
  const activeDevice = useUi((s) => s.activeDevice);

  const devices = useMemo<GateDevice[]>(
    () =>
      deviceOrder
        .map((id) => devicesById[id])
        .filter(Boolean)
        .map((d) => ({ id: d.config.id, name: d.config.name, connected: d.connection === "connected", config: d.config })),
    [devicesById, deviceOrder],
  );
  const target = meta.defaultDevice ?? activeDevice;
  const profile = target ? (devicesById[target]?.config.profile ?? null) : null;

  const [reference, setReference] = useState<ReferenceItem[]>([]);
  useEffect(() => {
    let current = true;
    loadReference(profile).then(
      (items) => {
        if (current) setReference(localized(items, language));
      },
      () => undefined,
    );
    return () => {
      current = false;
    };
  }, [profile, language]);

  const name = programName(meta);
  const running = isActive(worker?.state);
  const block = useMemo(
    () =>
      runBlock({
        status: snapshot.status,
        source: snapshot.source,
        diagnostics: snapshot.diagnostics,
        workerState: worker?.state,
        cellMode,
        defaultDevice: meta.defaultDevice,
        activeDevice,
        devices,
        checkedOn: meta.checkedOn,
      }),
    [snapshot.status, snapshot.source, snapshot.diagnostics, worker?.state, cellMode, meta.defaultDevice, activeDevice, devices, meta.checkedOn],
  );
  // The real devices a program that asks for it has to be checked on.
  const toCheck = useMemo(
    () => (textCheck(snapshot.source) === "asked" ? realDevices(snapshot.source, target, Object.values(devicesById)) : []),
    [snapshot.source, target, devicesById],
  );
  const wasChecked = toCheck.every((d) => meta.checkedOn?.includes(d.config.id));

  // ── editor wiring ──

  const texts = useMemo(
    () => ({
      keyword: t("program.kind.keyword"),
      command: t("program.kind.command"),
      function: t("program.kind.function"),
      deviceCommand: t("program.kind.deviceCommand"),
      variable: t("program.kind.variable"),
      device: t("program.kind.device"),
      label: t("program.kind.label"),
      structure: t("program.kind.structure"),
      inProgram: t("program.kind.inProgram"),
      example: t("program.kind.example"),
    }),
    [language],
  );
  const live = useRef({ reference, devices, texts });
  live.current = { reference, devices, texts };
  const getData = useCallback(
    (): EditorData => ({
      reference: live.current.reference,
      vars: useApp.getState().vars,
      devices: live.current.devices,
      text: live.current.texts,
    }),
    [],
  );
  const editorText = useMemo<EditorText>(
    () => ({
      placeholder: t("program.editor.placeholder"),
      label: t("program.editor.label", { name }),
      phrases: {
        Find: t("program.cm.find"),
        Replace: t("program.cm.replace"),
        next: t("program.cm.next"),
        previous: t("program.cm.previous"),
        all: t("program.cm.all"),
        "match case": t("program.cm.matchCase"),
        "by word": t("program.cm.byWord"),
        regexp: t("program.cm.regexp"),
        replace: t("program.cm.replaceOne"),
        "replace all": t("program.cm.replaceAll"),
        close: t("common.close"),
        "current match": t("program.cm.currentMatch"),
        "on line": t("program.cm.onLine"),
        "replaced $ matches": t("program.cm.replacedMany"),
        "replaced match on line $": t("program.cm.replacedOne"),
        "Go to line": t("program.cm.goToLine"),
        go: t("program.cm.go"),
        Completions: t("program.cm.completions"),
        Diagnostics: t("program.problems.title"),
        "No diagnostics": t("program.problems.none"),
      },
    }),
    [language, name],
  );

  // ── run / stop ──

  const [bottom, setBottomState] = useState({ ...bottomMemory });
  const setBottom = useCallback((patch: Partial<typeof bottomMemory>) => {
    Object.assign(bottomMemory, patch);
    setBottomState({ ...bottomMemory });
  }, []);

  const run = useCallback(
    async (fromLine?: number) => {
      const started = await runProgram(meta.id, { fromLine });
      if (started) setBottom({ tab: "output" });
      else if (hasErrors(session.getSnapshot().diagnostics)) setBottom({ tab: "problems", open: true });
    },
    [meta.id, session, setBottom],
  );
  const stop = useCallback(() => void stopProgram(meta.id), [meta.id]);

  // ── dry run: the text as it is in the editor, on a simulated twin; nothing real moves ──

  const [dry, setDry] = useState<{ program: ProgramId; report: DryRunReport | null; running: boolean }>({
    program: meta.id,
    report: dryRuns.get(meta.id) ?? null,
    running: false,
  });
  const dryHere = dry.program === meta.id ? dry : { program: meta.id, report: dryRuns.get(meta.id) ?? null, running: false };
  const dryRun = useCallback(async () => {
    const program = meta.id;
    setBottom({ tab: "dryRun", open: true });
    setDry({ program, report: dryRuns.get(program) ?? null, running: true });
    const record = taskReporter();
    const trial = trialReporter();
    const source = session.getSnapshot().source;
    trial(program, source);
    try {
      const report = await api.dryRun({
        source,
        device: target ?? null,
        // The path too, for playing the run on the robot in 3D.
        path: true,
        pathPoints: 2000,
      });
      trial(program, source, report);
      record("dry", report.verdict === "completed" && !report.collisions?.length ? program : "failed");
      dryRuns.set(program, report);
      setDry((now) => (now.program === program ? { program, report, running: false } : now));
    } catch (e) {
      record("dry", "failed");
      ui.toastError(e);
      setDry((now) => (now.program === program ? { ...now, running: false } : now));
    }
  }, [meta.id, session, setBottom, target]);

  // F5 / Shift+F5 while the focus is anywhere in this panel.
  const onKeyDown = (e: ReactKeyboardEvent) => {
    if (e.key !== "F5" || e.ctrlKey || e.metaKey || e.altKey) return;
    e.preventDefault();
    if (e.repeat) return;
    if (e.shiftKey) {
      if (running) stop();
    } else if (!running) {
      void run();
    }
  };

  // ── failing line ──

  const [dismissed, setDismissed] = useState<number | null>(null);
  const failure = !running && worker?.error && worker.finishedAt !== dismissed ? worker.error : null;
  const runLine = running ? (worker?.line ?? null) : null;

  // ── gutter menu ──

  const [lineMenu, setLineMenu] = useState<{ line: number; x: number; y: number } | null>(null);
  const onLineMenu = useCallback((line: number, x: number, y: number) => setLineMenu({ line, x, y }), []);

  const jump = useCallback((line: number, column = 1) => editor.current?.jumpTo(line, column), [editor]);

  // Other panels (the control panel's taught points) add lines here, never while it runs.
  const runningRef = useRef(running);
  runningRef.current = running;
  useEffect(
    () =>
      programInsert.register((line) => {
        if (runningRef.current || !editor.current) return false;
        editor.current.insertLine(line);
        return true;
      }),
    [editor],
  );

  const insertExample = (id: ExampleId) => {
    if (running) return;
    editor.current?.insert(exampleText(id));
  };

  // ── bottom pane ──

  const errorCount = snapshot.diagnostics.filter((d) => d.severity === "error").length;
  const warningCount = snapshot.diagnostics.filter((d) => d.severity === "warning").length;
  const root = useRef<HTMLDivElement>(null);
  const startResize = (e: ReactPointerEvent<HTMLDivElement>) => {
    e.preventDefault();
    const handle = e.currentTarget;
    handle.setPointerCapture(e.pointerId);
    const startY = e.clientY;
    const startHeight = bottom.height;
    const limit = Math.max(90, (root.current?.clientHeight ?? 600) - 150);
    const move = (event: PointerEvent) => {
      setBottom({ height: Math.round(Math.min(limit, Math.max(70, startHeight + startY - event.clientY))), open: true });
    };
    const end = () => {
      handle.removeEventListener("pointermove", move);
      handle.removeEventListener("pointerup", end);
      handle.removeEventListener("pointercancel", end);
    };
    handle.addEventListener("pointermove", move);
    handle.addEventListener("pointerup", end);
    handle.addEventListener("pointercancel", end);
  };

  const dryTrouble = dryHere.report
    ? (dryHere.report.collisions?.length ?? 0) + (dryHere.report.verdict === "completed" ? 0 : 1)
    : 0;
  const blank = snapshot.status !== "loading" && snapshot.status !== "failed" && snapshot.source.trim() === "";
  const showBlock = block && !running && !blank && block.reason !== "running" && block.reason !== "conflict" && block.reason !== "loading" && block.reason !== "notChecked";
  const deviceMissing = meta.defaultDevice !== null && !devicesById[meta.defaultDevice];
  const activeName = activeDevice ? devicesById[activeDevice]?.config.name : undefined;

  return (
    <div className="pg-view" ref={root} onKeyDown={onKeyDown}>
      <div className="pg-toolbar">
        <button
          type="button"
          className="btn primary pg-run" data-task="programRun"
          disabled={block !== null}
          title={block ? blockText(block) : t("program.run.hint")}
          onClick={() => void run()}
        >
          <IconPlayerPlayFilled size={14} aria-hidden />
          {t("common.run")}
        </button>
        <button
          type="button"
          className="btn pg-dry-run" data-task="dry"
          disabled={running || dryHere.running || blank || snapshot.status === "loading" || snapshot.status === "failed"}
          title={t("program.dry.hint")}
          onClick={() => void dryRun()}
        >
          {dryHere.running ? <Spinner size={14} /> : <IconFlask size={14} aria-hidden />}
          <span className="pg-dry-run-text">{t("program.dry.button")}</span>
        </button>
        <button
          type="button"
          // Not red even while running: red is STOP (Esc) alone.
          className="btn pg-stop"
          disabled={!running || worker?.state === "stopping"}
          title={t("program.stop.hint")}
          onClick={stop}
        >
          <IconPlayerStopFilled size={14} aria-hidden />
          {t("program.stop.after")}
        </button>
        <select
          className="select pg-device"
          aria-label={t("program.device.label")}
          title={t("program.device.label")}
          value={meta.defaultDevice ?? ""}
          disabled={running}
          onChange={(e) => void setProgramDevice(meta.id, e.target.value || null)}
        >
          <option value="">
            {activeName ? t("program.device.active", { name: activeName }) : t("program.device.activeNone")}
          </option>
          {devices.map((device) => (
            <option key={device.id} value={device.id}>
              {device.connected ? device.name : t("program.device.offline", { name: device.name })}
            </option>
          ))}
          {deviceMissing ? <option value={meta.defaultDevice!}>{t("program.device.removed", { name: meta.defaultDevice! })}</option> : null}
        </select>
        <span className={`${chipClass(worker?.state)} pg-state`} role="status">
          {running ? <Spinner size={11} /> : null}
          <span className="pg-state-text">{t(`worker.${stateLabel(worker)}`)}</span>
          {running && worker?.line != null ? <span className="pg-state-line">{t("program.lineShort", { n: worker.line })}</span> : null}
        </span>
        {running ? (
          <span className="pg-lock" title={t("program.locked")}>
            <IconLock size={14} aria-label={t("program.locked")} />
          </span>
        ) : null}
        <span className="grow" />
        <button
          type="button"
          className="btn ghost icon pg-reference"
          title={t("panel.reference.title")}
          aria-label={t("panel.reference.title")}
          onClick={() => openPanel("reference")}
        >
          <IconBook2 size={15} aria-hidden />
        </button>
        <MakeFromButton />
        <SaveIndicator snapshot={snapshot} />
      </div>

      {snapshot.status === "failed" ? (
        <div className="pg-banner bad" role="alert">
          <IconAlertTriangle size={15} aria-hidden />
          <span className="pg-banner-text selectable">
            {t("program.load.failed")}
            {snapshot.error ? <span className="pg-banner-detail"> {snapshot.error.message}</span> : null}
          </span>
          <button type="button" className="btn sm" onClick={() => void session.load()}>
            {t("common.retry")}
          </button>
        </div>
      ) : null}
      {snapshot.status === "conflict" ? (
        <div className="pg-banner warn" role="alert">
          <IconAlertTriangle size={15} aria-hidden />
          <span className="pg-banner-text">{t("program.conflict.text")}</span>
          <button type="button" className="btn sm" onClick={() => void session.reloadTheirs()}>
            {t("program.conflict.theirs")}
          </button>
          <button type="button" className="btn sm" onClick={() => void session.keepMine()}>
            {t("program.conflict.mine")}
          </button>
        </div>
      ) : null}
      {snapshot.status === "error" && snapshot.error ? (
        <div className="pg-banner warn" role="status">
          <IconAlertTriangle size={15} aria-hidden />
          <span className="pg-banner-text selectable">
            {t("program.save.errorText")}
            <span className="pg-banner-detail"> {snapshot.error.message}</span>
          </span>
          <button type="button" className="btn sm" onClick={() => void session.flush()}>
            {t("common.retry")}
          </button>
        </div>
      ) : null}
      {failure ? (
        <div className="pg-banner bad" role="alert">
          <IconAlertTriangle size={15} aria-hidden />
          <span className="pg-banner-text selectable">
            {t(worker?.state === "faulted" ? "program.faultedAt" : "program.failedAt", { n: failure.line })}{" "}
            {diagnosticText(failure)}
            <span className="pg-banner-code"> {failure.code}</span>
          </span>
          <button type="button" className="btn sm" onClick={() => editor.current?.jumpToFailure()}>
            {t("program.showLine")}
          </button>
          <button
            type="button"
            className="btn ghost icon sm"
            title={t("common.close")}
            aria-label={t("common.close")}
            onClick={() => setDismissed(worker?.finishedAt ?? null)}
          >
            <IconX size={14} />
          </button>
        </div>
      ) : null}
      {toCheck.length > 0 && !running && snapshot.status !== "loading" ? (
        <label className="pg-banner quiet pg-check" title={t("program.check.hint")}>
          <input
            type="checkbox"
            checked={wasChecked}
            onChange={(e) => void setProgramChecked(meta.id, e.target.checked, target)}
          />
          <span className="pg-banner-text">
            {t("program.check.label", { device: toCheck.map((d) => d.config.name).join(", ") })}
            {wasChecked ? null : <small>{t("program.check.hint")}</small>}
          </span>
        </label>
      ) : null}
      {showBlock ? (
        block.reason === "errors" ? (
          <button
            type="button"
            className="pg-banner quiet action"
            onClick={() => {
              setBottom({ tab: "problems", open: true });
              jump(block.line);
            }}
          >
            <IconInfoCircle size={15} aria-hidden />
            <span className="pg-banner-text">{blockText(block)}</span>
          </button>
        ) : (
          <div className="pg-banner quiet" role="status">
            <IconInfoCircle size={15} aria-hidden />
            <span className="pg-banner-text">{blockText(block)}</span>
          </div>
        )
      ) : null}
      {blank && !running ? (
        <div className="pg-banner quiet" role="note">
          <IconSparkles size={15} aria-hidden />
          <span className="pg-banner-text">{t("program.blank.text")}</span>
          {EXAMPLES.map((example) => (
            <button key={example.id} type="button" className="btn sm" title={t(example.hintKey)} onClick={() => insertExample(example.id)}>
              {t(example.titleKey)}
            </button>
          ))}
        </div>
      ) : null}

      <div className="pg-editor-wrap">
        <GScriptEditor
          ref={editor}
          session={session}
          readOnly={running || snapshot.status === "loading" || snapshot.status === "failed"}
          runLine={runLine}
          failLine={failure ? failure.line : null}
          getData={getData}
          text={editorText}
          onLineMenu={onLineMenu}
        />
      </div>

      <div className={`pg-bottom${bottom.open ? " open" : ""}`} style={bottom.open ? { height: bottom.height } : undefined}>
        <div className="pg-resize" onPointerDown={startResize} role="separator" aria-orientation="horizontal" aria-label={t("program.bottom.resize")} />
        <div className="pg-bottom-head">
          <div className="pg-bottom-tabs" role="tablist" aria-label={t("program.bottom.label")}>
            <button
              type="button"
              role="tab"
              aria-selected={bottom.open && bottom.tab === "problems"}
              className="pg-bottom-tab"
              onClick={() => setBottom({ tab: "problems", open: !(bottom.open && bottom.tab === "problems") })}
            >
              {t("program.problems.title")}
              {errorCount > 0 ? <span className="pg-count bad">{errorCount}</span> : null}
              {warningCount > 0 ? <span className="pg-count warn">{warningCount}</span> : null}
            </button>
            <button
              type="button"
              role="tab"
              aria-selected={bottom.open && bottom.tab === "output"}
              className="pg-bottom-tab"
              onClick={() => setBottom({ tab: "output", open: !(bottom.open && bottom.tab === "output") })}
            >
              {t("program.output.title")}
            </button>
            <button
              type="button"
              role="tab"
              aria-selected={bottom.open && bottom.tab === "dryRun"}
              className="pg-bottom-tab"
              onClick={() => setBottom({ tab: "dryRun", open: !(bottom.open && bottom.tab === "dryRun") })}
            >
              {t("program.dry.title")}
              {dryTrouble > 0 ? <span className="pg-count bad">{dryTrouble}</span> : null}
            </button>
          </div>
          <span className="grow" />
          {bottom.open && bottom.tab === "output" ? (
            <button
              type="button"
              className="btn ghost icon sm"
              title={t("program.output.clear")}
              aria-label={t("program.output.clear")}
              onClick={() => outputBuffer(meta.id).clear()}
            >
              <IconTrash size={14} />
            </button>
          ) : null}
          <button
            type="button"
            className="btn ghost icon sm"
            title={bottom.open ? t("program.bottom.hide") : t("program.bottom.show")}
            aria-label={bottom.open ? t("program.bottom.hide") : t("program.bottom.show")}
            aria-expanded={bottom.open}
            onClick={() => setBottom({ open: !bottom.open })}
          >
            {bottom.open ? <IconChevronDown size={15} /> : <IconChevronUp size={15} />}
          </button>
        </div>
        {bottom.open ? (
          <div className="pg-bottom-body" role="tabpanel">
            {bottom.tab === "problems" ? (
              <ProblemsList diagnostics={snapshot.diagnostics} pending={snapshot.checkedVersion < 0} onJump={jump} />
            ) : bottom.tab === "dryRun" ? (
              <DryRunPane
                report={dryHere.report}
                running={dryHere.running}
                program={meta.id}
                programName={name}
                onJump={jump}
              />
            ) : (
              <OutputPane program={meta.id} onJump={jump} />
            )}
          </div>
        ) : null}
      </div>

      {lineMenu ? (
        <Menu
          open
          anchor={lineMenu}
          label={t("program.lineMenu.label", { n: lineMenu.line })}
          onClose={() => setLineMenu(null)}
          items={[
            {
              id: "run-from",
              label: t("program.runFromLine", { n: lineMenu.line }),
              icon: <IconPlayerPlayFilled size={14} />,
              disabled: block !== null,
              onSelect: () => void run(lineMenu.line),
            },
            {
              id: "run-start",
              label: t("program.runFromStart"),
              icon: <IconPlayerPlayFilled size={14} />,
              hint: "F5",
              disabled: block !== null,
              onSelect: () => void run(),
            },
          ]}
        />
      ) : null}
    </div>
  );
}

function EmptyState({ onCreated }: { onCreated: () => void }) {
  const t = useT();
  const makers = useMakers();
  const create = (example?: ExampleId) => void newProgram(example).then((meta) => meta && onCreated());
  return (
    <div className="pg-empty">
      <IconCode size={34} stroke={1.5} className="pg-empty-icon" aria-hidden />
      <h2 className="pg-empty-title">{t("program.empty.title")}</h2>
      <p className="pg-empty-text">{t("program.empty.text")}</p>
      <div className="pg-empty-actions">
        <button type="button" className="btn primary" onClick={() => create()}>
          <IconPlus size={15} aria-hidden />
          {t("program.new")}
        </button>
        <button type="button" className="btn" onClick={() => void importPrograms()}>
          <IconFileImport size={15} aria-hidden />
          {t("program.import")}
        </button>
      </div>
      <div className="pg-empty-examples">
        <span className="label">{t("program.empty.makers")}</span>
        <div className="pg-empty-makers">
          {makers.map((maker) => (
            <button key={maker.id} type="button" className="btn" onClick={maker.onSelect}>
              {maker.icon}
              {maker.label}
            </button>
          ))}
        </div>
      </div>
      <div className="pg-empty-examples">
        <span className="label">{t("program.empty.examples")}</span>
        {EXAMPLES.map((example) => (
          <button key={example.id} type="button" className="pg-example" onClick={() => create(example.id)}>
            <IconSparkles size={15} aria-hidden />
            <span className="pg-example-text">
              <span className="pg-example-title">{t(example.titleKey)}</span>
              <span className="pg-example-hint">{t(example.hintKey)}</span>
            </span>
          </button>
        ))}
      </div>
    </div>
  );
}

export function ProgramPanel({ params }: PanelProps) {
  const t = useT();
  const programsById = useApp((s) => s.programs);
  const workers = useApp((s) => s.workers);
  const activeProgram = useUi((s) => s.activeProgram);
  const editor = useRef<EditorHandle | null>(null);
  const [renaming, setRenaming] = useState<ProgramId | null>(null);
  const [deleting, setDeleting] = useState<ProgramId | null>(null);

  const programs = useMemo(
    () => Object.values(programsById).sort((a, b) => naturalCompare(programName(a), programName(b)) || naturalCompare(a.id, b.id)),
    [programsById],
  );
  // Closed tabs: the program stays in the project. A running program keeps its tab.
  const closedIds = useLayout((s) => s.closedPrograms);
  const [tabs, closed] = useMemo(() => {
    const shut = new Set(closedIds);
    const open: ProgramMeta[] = [];
    const out: ProgramMeta[] = [];
    for (const p of programs) (shut.has(p.id) && !isActive(workers[p.id]?.state) ? out : open).push(p);
    return [open, out];
  }, [programs, closedIds, workers]);
  // The program asked for may have a closed tab: it opens again just after (below).
  const current = (activeProgram ? programsById[activeProgram] : undefined) ?? tabs[0] ?? null;

  // The program on show always has a tab: one shown from elsewhere (a new one, the palette,
  // Vision…) gets its tab back. Closing the open tab shows another program first.
  useEffect(() => {
    if (activeProgram && closedIds.includes(activeProgram) && useApp.getState().programs[activeProgram]) {
      openProgramTab(activeProgram);
    }
  }, [activeProgram, closedIds]);

  // The opener may ask for a program: `{ program: "pick-place" }`.
  const wanted = typeof params?.program === "string" ? params.program : null;
  useEffect(() => {
    if (wanted && useApp.getState().programs[wanted]) ui.setActiveProgram(wanted);
  }, [wanted]);

  // Keep the shared "open program" pointing at something that exists.
  const currentId = current?.id ?? null;
  useEffect(() => {
    if (currentId !== useUi.getState().activeProgram) ui.setActiveProgram(currentId);
  }, [currentId]);

  const doomed = deleting ? programsById[deleting] : undefined;

  // A new program's editor mounts a moment after the program exists: wait for it, then
  // put the cursor there so typing (and F5) work right away.
  const focusEditor = useCallback(() => {
    let tries = 0;
    const attempt = () => {
      if (editor.current) editor.current.focus();
      else if (++tries < 30) requestAnimationFrame(attempt);
    };
    requestAnimationFrame(attempt);
  }, []);

  if (programs.length === 0) {
    return (
      <div className="pg-root">
        <EmptyState onCreated={focusEditor} />
      </div>
    );
  }

  const tabProps = {
    programs: tabs,
    closed,
    workers,
    renaming,
    onSelect: (id: ProgramId) => {
      setRenaming(null);
      ui.setActiveProgram(id);
    },
    onNew: () => void newProgram().then((meta) => meta && focusEditor()),
    onImport: () => void importPrograms(),
    onCloseTab: (id: ProgramId) => {
      setRenaming(null);
      if (id === current?.id) {
        // The next tab to the right takes its place, else the one to the left.
        const at = tabs.findIndex((p) => p.id === id);
        const next = tabs[at + 1] ?? tabs[at - 1] ?? null;
        ui.setActiveProgram(next?.id ?? null);
      }
      closeProgramTab(id);
    },
    onReopen: (id: ProgramId) => {
      openProgramTab(id);
      ui.setActiveProgram(id);
    },
  };

  if (!current) {
    const none = () => {};
    return (
      <div className="pg-root" tabIndex={-1}>
        <ProgramTabs
          {...tabProps}
          active={null}
          onRenameStart={none}
          onRenameCommit={none}
          onRenameCancel={none}
          onDelete={none}
          onInsertExample={none}
          onFind={none}
          findShortcut=""
        />
        <div className="pg-empty">
          <IconCode size={34} stroke={1.5} className="pg-empty-icon" aria-hidden />
          <h2 className="pg-empty-title">{t("program.allClosed.title")}</h2>
          <p className="pg-empty-text">{t("program.allClosed.text")}</p>
          <div className="pg-empty-actions">
            {closed.slice(0, 6).map((meta) => (
              <button key={meta.id} type="button" className="btn" onClick={() => tabProps.onReopen(meta.id)}>
                {programName(meta)}
              </button>
            ))}
          </div>
        </div>
      </div>
    );
  }

  return (
    <div className="pg-root" tabIndex={-1}>
      <ProgramTabs
        {...tabProps}
        active={current.id}
        onRenameStart={(id) => {
          // A running program keeps its name: its id (and so its worker) would change.
          if (isActive(workers[id]?.state)) ui.toast("info", t("program.rename.running"));
          else setRenaming(id);
        }}
        onRenameCommit={(id, name) => {
          setRenaming(null);
          void renameProgram(id, name);
        }}
        onRenameCancel={() => setRenaming(null)}
        onDelete={setDeleting}
        onInsertExample={(id) => {
          if (!isActive(workers[current.id]?.state)) editor.current?.insert(exampleText(id));
        }}
        onFind={() => editor.current?.openSearch()}
        findShortcut={modShortcut("F")}
      />
      <ProgramView meta={current} editor={editor} />
      {doomed ? (
        <ConfirmDialog
          title={t("program.delete.title", { name: programName(doomed) })}
          body={isActive(workers[doomed.id]?.state) ? t("program.delete.bodyRunning") : t("program.delete.body")}
          confirmLabel={t("common.delete")}
          cancelLabel={t("common.cancel")}
          danger
          onCancel={() => setDeleting(null)}
          onConfirm={() => {
            setDeleting(null);
            void deleteProgram(doomed.id);
          }}
        />
      ) : null}
    </div>
  );
}
