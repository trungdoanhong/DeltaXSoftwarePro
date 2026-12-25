// Parts step, external detector: how the job finds its parts, where its detector is and
// whether it answers, the types of object it reports (each one can become a part) and its
// settings. The detector is a small web server outside the app (the Delta X Detector API):
// the app sends it each picture. OWNER: ui-vision.
import {
  IconCamera,
  IconCopy,
  IconFileCode,
  IconFolder,
  IconPhoto,
  IconPlayerPlay,
  IconPlayerStop,
  IconPlugConnected,
  IconPlus,
  IconTerminal2,
  IconWorld,
} from "@tabler/icons-react";
import { useState } from "react";
import { api } from "../../api";
import type { Detector, DetectorRun, DetectorStart, ExternalDetectorInfo, ExternalState, VisionJob } from "../../api/types";
import { Collapsible } from "../../components/Collapsible";
import { Segmented } from "../../components/Segmented";
import { useT } from "../../i18n";
import { useApp } from "../../store/app";
import { ui } from "../../store/ui";
import { localText } from "../../features/plugins/bridge";
import { useAccess } from "../../features/access/accessStore";
import { useInstalledPlugins } from "../../features/plugins/catalog";
import { openPanel } from "../../workspace/panels";
import { CommitNumber } from "../../components/NumberField";
import {
  envText,
  folderInProject,
  joinArgs,
  NEW_DETECTOR,
  NEW_START,
  parseEnv,
  partForType,
  splitArgs,
  withDetector,
  withStart,
  type DetectorType,
} from "./model";

/** Colour / brightness, or an external detector. Switching deletes the job's parts, after asking. */
export function MethodSwitch({ job, saveJob }: { job: VisionJob; saveJob: (job: VisionJob) => void }) {
  const t = useT();
  const current = job.detector ? "external" : "app";
  const [asking, setAsking] = useState<"app" | "external" | null>(null);
  const to = (method: "app" | "external") => withDetector(job, method === "external" ? NEW_DETECTOR : null);
  const n = job.parts.length;
  return (
    <div className="vis-method">
      <div className="row vis-wrap">
        <span className="label">{t("vision.parts.method")}</span>
        <Segmented
          label={t("vision.parts.method")}
          value={asking ?? current}
          options={[
            { value: "app", label: t("vision.parts.method.app") },
            { value: "external", label: t("vision.parts.method.external") },
          ]}
          onChange={(method) => {
            if (method === current) return setAsking(null);
            if (n === 0) return saveJob(to(method));
            setAsking(method);
          }}
        />
      </div>
      {asking ? (
        <div className="vis-confirm">
          <p className="vis-note warn">{t("vision.parts.method.switch", { n })}</p>
          <div className="row">
            <button
              type="button"
              className="btn sm danger"
              onClick={() => {
                saveJob(to(asking));
                setAsking(null);
              }}
            >
              {t("vision.parts.method.switchSure", { n })}
            </button>
            <button type="button" className="btn ghost sm" onClick={() => setAsking(null)}>
              {t("vision.parts.method.keep")}
            </button>
          </div>
        </div>
      ) : (
        <p className="small faint vis-wrap">
          {t("vision.parts.method.learn")}{" "}
          <button type="button" className="btn ghost sm" onClick={() => openPanel("plugins")}>
            {t("vision.detector.openPlugins")}
          </button>
        </p>
      )}
    </div>
  );
}

interface StatusProps {
  /** What the app knows of this job's detector. */
  info: ExternalDetectorInfo | null;
  /** Why the last picture could not be searched (a timeout, an error of the detector…). */
  problem: string | null;
  shoot: () => void;
  canShoot: boolean;
}

/** Whether the detector answers, where the app asks it, how it went. Nothing before it has an address. */
export function DetectorStatus({ info, problem, shoot, canShoot }: StatusProps) {
  const t = useT();
  if (!info?.url) return null;
  return (
    <div className="card vis-detector" data-state={info.ready ? "on" : "off"}>
      <div className="row vis-wrap">
        <span className={`chip ${info.ready ? "ok" : "warn"}`}>
          {info.ready ? t("vision.detector.ready", { name: info.name ?? t("vision.detector.unnamed") }) : t("vision.detector.notReady")}
        </span>
      </div>
      <span className="small">{t("vision.detector.at")}</span>
      <CopyLine text={info.url} />
      {info.sent > 0 ? (
        <span className="small mono">
          {t("vision.detector.counts", { sent: info.sent, answered: info.answered, failed: info.failed })}
          {info.lastMs != null ? ` · ${t("vision.detector.lastMs", { ms: Math.round(info.lastMs) })}` : ""}
        </span>
      ) : null}
      {info.problem ? <p className="vis-note warn">{info.problem}</p> : null}
      {problem && problem !== info.problem ? <p className="vis-note warn">{problem}</p> : null}
      <div className="row">
        <button type="button" className="btn sm" disabled={!canShoot} onClick={shoot}>
          <IconCamera size={15} aria-hidden />
          {t("vision.detector.shoot")}
        </button>
      </div>
    </div>
  );
}

/** Save the picture the detector gets, to try a detector (or let an AI assistant try one) without the app. */
export function DetectorSamples({ job }: { job: VisionJob }) {
  const t = useT();
  const [busy, setBusy] = useState(false);
  const [saved, setSaved] = useState<string | null>(null);
  if (!job.detector || !job.camera) return null;
  const save = async () => {
    setBusy(true);
    try {
      setSaved(await api.visionSaveDetectorSample(job.id));
    } catch (e) {
      ui.toastError(e);
    } finally {
      setBusy(false);
    }
  };
  return (
    <div className="card vis-launch">
      <span className="label">{t("vision.detector.samples")}</span>
      <p className="small faint">{t("vision.detector.samplesHint")}</p>
      <div className="row vis-wrap">
        <button type="button" className="btn sm" disabled={busy} onClick={() => void save()}>
          <IconPhoto size={15} aria-hidden />
          {t("vision.detector.sample")}
        </button>
        {saved ? <span className="small mono">{t("vision.detector.sampleSaved", { path: saved })}</span> : null}
      </div>
    </div>
  );
}

interface WhereProps {
  job: VisionJob;
  run: DetectorRun | null;
  saveJobNow: (job: VisionJob) => Promise<VisionJob | null>;
  setExternal: (state: ExternalState) => void;
}

/**
 * Where the job's detector is. Not set yet: a sample the app writes and runs, a command of
 * the operator's own, or the address of one that runs elsewhere. Then: its address, and the
 * command the app runs it with.
 */
export function DetectorWhere({ job, run, saveJobNow, setExternal }: WhereProps) {
  const t = useT();
  const detector = job.detector;
  const [choice, setChoice] = useState<"command" | "address" | "plugin" | null>(null);
  const [busy, setBusy] = useState(false);
  const finders = useInstalledPlugins().filter((p) => p.manifest.helper?.finder);
  if (!detector) return null;
  const url = detector.url ?? null;
  const start = detector.start ?? null;

  const create = async () => {
    setBusy(true);
    try {
      const made = await api.visionCreateDetector(job.id);
      await saveJobNow(made);
      setExternal(await api.visionDetectors());
    } catch (e) {
      ui.toastError(e);
    } finally {
      setBusy(false);
    }
  };

  if (detector.plugin || choice === "plugin") {
    return (
      <PluginFinderCard
        job={job}
        finders={finders}
        onPick={async (plugin) => {
          const saved = await saveJobNow({ ...job, detector: { ...detector, plugin } });
          if (saved) setChoice(null);
        }}
        onCancel={() => setChoice(null)}
      />
    );
  }
  if (choice === "address" || (choice === null && url !== null)) {
    return (
      <AddressCard
        url={url}
        editingAtFirst={choice === "address"}
        onSave={async (next) => {
          const saved = await saveJobNow({ ...job, detector: { ...detector, url: next } });
          if (saved) setChoice(null);
          return Boolean(saved);
        }}
        onCancel={() => setChoice(null)}
      />
    );
  }
  if (choice === "command" || start) {
    return <DetectorLaunch job={job} run={run} saveJobNow={saveJobNow} setExternal={setExternal} editingAtFirst={choice === "command"} onClose={() => setChoice(null)} />;
  }
  return (
    <div className="card vis-launch">
      <span className="label">{t("vision.detector.where")}</span>
      <p className="vis-note">{t("vision.detector.whereHint")}</p>
      <div className="vis-ways">
        <button type="button" className="btn sm primary" disabled={busy} onClick={() => void create()}>
          <IconFileCode size={15} aria-hidden />
          {t("vision.detector.create")}
        </button>
        <span className="small faint">{t("vision.detector.createHint")}</span>
        <button type="button" className="btn sm" disabled={busy} onClick={() => setChoice("command")}>
          <IconTerminal2 size={15} aria-hidden />
          {t("vision.detector.useCommand")}
        </button>
        <span className="small faint">{t("vision.detector.useCommandHint")}</span>
        <button type="button" className="btn sm" disabled={busy} onClick={() => setChoice("address")}>
          <IconWorld size={15} aria-hidden />
          {t("vision.detector.useAddress")}
        </button>
        <span className="small faint">{t("vision.detector.useAddressHint")}</span>
        <button type="button" className="btn sm" disabled={busy} onClick={() => setChoice("plugin")}>
          <IconPlugConnected size={15} aria-hidden />
          {t("vision.detector.usePlugin")}
        </button>
        <span className="small faint">{t("vision.detector.usePluginHint")}</span>
      </div>
    </div>
  );
}

interface PluginFinderProps {
  job: VisionJob;
  finders: ReturnType<typeof useInstalledPlugins>;
  /** Use this plugin's finder (`null`: none, back to the other ways). */
  onPick: (plugin: string | null) => Promise<void>;
  onCancel: () => void;
}

/** The finder of an installed plugin: the app runs its helper program and asks it where it answers. */
function PluginFinderCard({ job, finders, onPick, onCancel }: PluginFinderProps) {
  const t = useT();
  const lang = useApp((s) => s.settings?.language ?? "en");
  const [busy, setBusy] = useState(false);
  const chosen = job.detector?.plugin ?? null;
  const pick = async (plugin: string | null) => {
    setBusy(true);
    try {
      await onPick(plugin);
    } finally {
      setBusy(false);
    }
  };
  if (chosen) {
    const plugin = finders.find((p) => p.manifest.id === chosen);
    const state = plugin?.helperRun?.state;
    return (
      <div className="card vis-launch">
        <span className="label">{t("vision.detector.plugin")}</span>
        <div className="row vis-wrap">
          <IconPlugConnected size={16} aria-hidden />
          <strong>{plugin ? localText(plugin.manifest.name, lang) : chosen}</strong>
          <span className={`chip ${state === "running" ? "ok" : "warn"}`}>
            {!plugin
              ? t("vision.detector.pluginMissing")
              : !plugin.enabled
                ? t("plugins.helper.off")
                : state
                  ? t(`plugins.helper.state.${state}`)
                  : t("plugins.helper.needsDeveloper")}
          </span>
        </div>
        {plugin?.helperRun?.problem ? <p className="vis-note warn">{plugin.helperRun.problem}</p> : null}
        <p className="small faint">{t("vision.detector.pluginHint")}</p>
        <div className="row vis-wrap">
          <button type="button" className="btn ghost sm" onClick={() => openPanel("plugins")}>
            {t("vision.detector.openPlugins")}
          </button>
          <button type="button" className="btn ghost sm" disabled={busy} onClick={() => void pick(null)}>
            {t("vision.detector.removePlugin")}
          </button>
        </div>
      </div>
    );
  }
  return (
    <div className="card vis-launch">
      <span className="label">{t("vision.detector.plugin")}</span>
      {finders.length === 0 ? (
        <p className="vis-note">{t("vision.detector.noPluginFinder")}</p>
      ) : (
        <div className="vis-ways">
          {finders.map((p) => (
            <button key={p.manifest.id} type="button" className="btn sm" disabled={busy || !p.enabled} onClick={() => void pick(p.manifest.id)}>
              <IconPlugConnected size={15} aria-hidden />
              {localText(p.manifest.name, lang)}
            </button>
          ))}
        </div>
      )}
      <div className="row">
        <button type="button" className="btn ghost sm" onClick={onCancel}>
          {t("common.cancel")}
        </button>
      </div>
    </div>
  );
}

interface AddressProps {
  url: string | null;
  editingAtFirst: boolean;
  /** Saves the address (`null`: none); true when it was saved. */
  onSave: (url: string | null) => Promise<boolean>;
  onCancel: () => void;
}

/** The address of a detector that runs on its own (on another computer, or started by hand). */
function AddressCard({ url, editingAtFirst, onSave, onCancel }: AddressProps) {
  const t = useT();
  const [editing, setEditing] = useState(editingAtFirst || url === null);
  const [text, setText] = useState(url ?? "");
  const [saving, setSaving] = useState(false);
  const save = async (next: string | null) => {
    setSaving(true);
    try {
      if (await onSave(next)) setEditing(false);
    } finally {
      setSaving(false);
    }
  };
  if (!editing && url) {
    return (
      <div className="card vis-launch">
        <span className="label">{t("vision.detector.address")}</span>
        <code className="mono">{url}</code>
        <div className="row vis-wrap">
          <button
            type="button"
            className="btn ghost sm"
            onClick={() => {
              setText(url);
              setEditing(true);
            }}
          >
            {t("vision.detector.change")}
          </button>
          <button type="button" className="btn ghost sm" disabled={saving} onClick={() => void save(null)}>
            {t("vision.detector.removeAddress")}
          </button>
        </div>
      </div>
    );
  }
  return (
    <div className="card vis-launch">
      <label className="label" htmlFor="vis-detector-url">
        {t("vision.detector.address")}
      </label>
      <input
        id="vis-detector-url"
        className="input mono"
        type="text"
        autoComplete="off"
        spellCheck={false}
        placeholder="http://192.168.1.50:8000"
        value={text}
        onChange={(e) => setText(e.target.value)}
      />
      <p className="small faint">{t("vision.detector.addressHint")}</p>
      <div className="row vis-wrap">
        <button type="button" className="btn sm primary" disabled={saving || !text.trim()} onClick={() => void save(text.trim())}>
          {t("vision.detector.save")}
        </button>
        <button
          type="button"
          className="btn ghost sm"
          disabled={saving}
          onClick={() => {
            if (url) setEditing(false);
            onCancel();
          }}
        >
          {t("vision.launch.cancel")}
        </button>
      </div>
    </div>
  );
}

function CopyLine({ text }: { text: string }) {
  const t = useT();
  const [copied, setCopied] = useState(false);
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
    <div className="row vis-copy">
      <code className="mono grow">{text}</code>
      <button type="button" className="btn icon ghost sm" title={t("vision.detector.copy")} aria-label={t("vision.detector.copy")} onClick={() => void copy()}>
        {copied ? <span className="small">{t("vision.detector.copied")}</span> : <IconCopy size={14} aria-hidden />}
      </button>
    </div>
  );
}

/** The types the detector reports: each one shows its part, or can become one. */
export function DetectorTypes({ job, types, saveJob }: { job: VisionJob; types: DetectorType[]; saveJob: (job: VisionJob) => void }) {
  const t = useT();
  const [typed, setTyped] = useState<number | null>(null);
  const add = (type: number, label: string | null) => saveJob({ ...job, parts: [...job.parts, partForType(job, type, label)] });
  const taken = (type: number) => job.parts.some((p) => p.finder.kind === "external" && p.finder.type === type);
  return (
    <div className="vis-types">
      <span className="label">{t("vision.detector.types")}</span>
      {types.length === 0 ? <p className="vis-note">{t("vision.detector.noTypes")}</p> : null}
      <ul className="vis-list">
        {types.map((row) => (
          <li key={row.type} className="row vis-type">
            <span className="chip mono">{row.type}</span>
            <span className="grow vis-type-name">{row.label ?? t("vision.detector.type", { n: row.type })}</span>
            {row.seen ? <span className="small muted">{t("vision.detector.seen", { n: row.seen })}</span> : null}
            {row.part ? (
              <span className="row small">
                <span className="vis-dot" style={{ background: row.part.color }} aria-hidden />
                {row.part.enabled ? row.part.name : t("vision.detector.off", { name: row.part.name })}
              </span>
            ) : (
              <button type="button" className="btn sm" onClick={() => add(row.type, row.label)}>
                <IconPlus size={14} aria-hidden />
                {t("vision.detector.addPart")}
              </button>
            )}
          </li>
        ))}
      </ul>
      <div className="row vis-wrap">
        <span className="small">{t("vision.detector.addType")}</span>
        <CommitNumber value={typed} optional min={0} max={9999} width="80px" label={t("vision.detector.addType")} onCommit={setTyped} />
        <button
          type="button"
          className="btn sm"
          disabled={typed === null || taken(typed)}
          onClick={() => {
            if (typed === null) return;
            add(typed, types.find((r) => r.type === typed)?.label ?? null);
            setTyped(null);
          }}
        >
          {t("vision.detector.add")}
        </button>
      </div>
    </div>
  );
}

/** How long to wait, how sure an object must be, how large the pictures sent are. */
export function DetectorSettings({ job, detector, saveJob }: { job: VisionJob; detector: Detector; saveJob: (job: VisionJob) => void }) {
  const t = useT();
  const set = (patch: Partial<Detector>) => saveJob({ ...job, detector: { ...detector, ...patch } });
  return (
    <Collapsible id={`vision.detector.${job.id}`} title={t("vision.detector.settings")}>
      <div className="vis-tune">
        <span className="label">{t("vision.detector.timeout")}</span>
        <CommitNumber
          value={detector.timeoutMs}
          min={100}
          max={60000}
          unit="ms"
          width="110px"
          label={t("vision.detector.timeout")}
          onCommit={(v) => v !== null && set({ timeoutMs: v })}
        />
        <span className="label">{t("vision.detector.minConfidence")}</span>
        <CommitNumber
          value={Math.round(detector.minConfidence * 100)}
          min={0}
          max={100}
          unit="%"
          width="96px"
          label={t("vision.detector.minConfidence")}
          onCommit={(v) => v !== null && set({ minConfidence: v / 100 })}
        />
        <span className="label">{t("vision.detector.maxWidth")}</span>
        <CommitNumber
          value={detector.maxImageWidth ?? null}
          optional
          min={64}
          max={10000}
          unit="px"
          width="110px"
          placeholder={t("vision.detector.fullSize")}
          label={t("vision.detector.maxWidth")}
          onCommit={(v) => set({ maxImageWidth: v })}
        />
      </div>
    </Collapsible>
  );
}

interface LaunchProps {
  job: VisionJob;
  /** What the app knows of the detector it runs for this job (from the detectors' state). */
  run: DetectorRun | null;
  /** Save now and say how it went (null: it failed, and the toast said why). */
  saveJobNow: (job: VisionJob) => Promise<VisionJob | null>;
  setExternal: (state: ExternalState) => void;
  /** Open with the command editor (the operator chose to enter a command). */
  editingAtFirst?: boolean;
  /** The editor closed without a command. */
  onClose?: () => void;
}

const RUN_CHIP = { needsApproval: "warn", running: "ok", restarting: "warn", stopped: "", failed: "bad" } as const;

/**
 * The app starts the detector itself: the command, whether this computer allows it, whether
 * it runs, its last lines of output. A command that came with the project runs only once the
 * operator allowed it here.
 */
export function DetectorLaunch({ job, run, saveJobNow, setExternal, editingAtFirst = false, onClose }: LaunchProps) {
  const t = useT();
  const atComputer = useAccess((s) => s.status?.door !== "remote");
  const start = job.detector?.start ?? null;
  const [editing, setEditing] = useState(editingAtFirst);
  const close = () => {
    setEditing(false);
    onClose?.();
  };
  const [busy, setBusy] = useState(false);
  const act = async (call: () => Promise<ExternalState>) => {
    setBusy(true);
    try {
      setExternal(await call());
    } catch (e) {
      ui.toastError(e);
    } finally {
      setBusy(false);
    }
  };

  if (editing) {
    return (
      <StartEditor
        start={start ?? NEW_START}
        isNew={!start}
        onCancel={close}
        onRemove={
          start
            ? async () => {
                if (await saveJobNow(withStart(job, null))) close();
              }
            : null
        }
        onSave={async (next) => {
          const saved = await saveJobNow(withStart(job, next));
          if (!saved) return;
          close();
          // Typed here by the operator, on this computer: that is the permission. A paired
          // browser cannot give it.
          await act(() => (atComputer ? api.visionAllowDetector(saved.id) : api.visionDetectors()));
        }}
      />
    );
  }

  if (!start) return null;

  const state = run?.state ?? "needsApproval";
  const line = run?.commandLine ?? joinArgs([start.command, ...start.args]);
  const env = run?.env ?? start.env ?? {};
  const running = state === "running" || state === "restarting";
  return (
    <div className="card vis-launch" data-state={state}>
      <div className="row vis-wrap">
        <span className="label grow">{t("vision.launch.title")}</span>
        <span className={`chip ${RUN_CHIP[state]}`}>
          {state === "running" && run?.pid ? t("vision.launch.runningPid", { pid: run.pid }) : t(`vision.launch.state.${state}`)}
        </span>
      </div>
      {state === "needsApproval" ? <p className="vis-note warn">{t("vision.launch.ask")}</p> : null}
      <div className="vis-command">
        <code className="mono">{line}</code>
        <span className="small muted">{t("vision.launch.in", { folder: run?.folder ?? start.folder ?? "." })}</span>
        {Object.keys(env).length ? <span className="small muted mono">{envText(env).replace(/\n/g, " · ")}</span> : null}
      </div>
      {state === "needsApproval" ? (
        <>
          <p className="small faint">{t(atComputer ? "vision.launch.askWhy" : "vision.launch.atComputer")}</p>
          <div className="row vis-wrap">
            {atComputer && (
              <button type="button" className="btn sm primary" disabled={busy} onClick={() => void act(() => api.visionAllowDetector(job.id))}>
                <IconPlayerPlay size={14} aria-hidden />
                {t("vision.launch.allow")}
              </button>
            )}
            <button type="button" className="btn ghost sm" onClick={() => setEditing(true)}>
              {t("vision.launch.edit")}
            </button>
          </div>
        </>
      ) : (
        <>
          {run?.problem ? <p className={`vis-note ${state === "running" ? "" : "warn"}`}>{run.problem}</p> : null}
          {running && run && run.restarts > 0 ? <span className="small muted">{t("vision.launch.restarts", { n: run.restarts })}</span> : null}
          <div className="row vis-wrap">
            {running ? (
              <button type="button" className="btn sm" disabled={busy} onClick={() => void act(() => api.visionRunDetector(job.id, false))}>
                <IconPlayerStop size={14} aria-hidden />
                {t("vision.launch.stop")}
              </button>
            ) : (
              <button type="button" className="btn sm" disabled={busy} onClick={() => void act(() => api.visionRunDetector(job.id, true))}>
                <IconPlayerPlay size={14} aria-hidden />
                {t(state === "failed" ? "vision.launch.retry" : "vision.launch.start")}
              </button>
            )}
            <button type="button" className="btn ghost sm" onClick={() => setEditing(true)}>
              {t("vision.launch.edit")}
            </button>
          </div>
          {run?.output.length ? (
            <Collapsible id={`vision.launch.output.${job.id}`} title={t("vision.launch.output", { n: run.output.length })} defaultOpen={state === "failed"}>
              <pre className="vis-output mono">{run.output.join("\n")}</pre>
            </Collapsible>
          ) : null}
        </>
      )}
    </div>
  );
}

interface EditorProps {
  start: DetectorStart;
  isNew: boolean;
  onSave: (start: DetectorStart) => Promise<void>;
  onCancel: () => void;
  onRemove: (() => Promise<void>) | null;
}

/** The command, its arguments, its folder and variables, typed by the operator. */
function StartEditor({ start, isNew, onSave, onCancel, onRemove }: EditorProps) {
  const t = useT();
  const project = useApp((s) => s.project?.path ?? null);
  const [command, setCommand] = useState(start.command);
  const [args, setArgs] = useState(joinArgs(start.args));
  const [folder, setFolder] = useState(start.folder ?? "");
  const [env, setEnv] = useState(envText(start.env));
  const [saving, setSaving] = useState(false);
  const pick = async () => {
    try {
      const picked = await api.pickFolder(t("vision.launch.folder"));
      if (picked !== null) setFolder(folderInProject(picked, project));
    } catch (e) {
      ui.toastError(e);
    }
  };
  const save = async () => {
    setSaving(true);
    try {
      await onSave({ command: command.trim(), args: splitArgs(args), folder: folder.trim() || null, env: parseEnv(env) });
    } finally {
      setSaving(false);
    }
  };
  return (
    <div className="card vis-launch">
      <span className="label">{t("vision.launch.title")}</span>
      <div className="vis-form">
        <label className="label" htmlFor="vis-launch-command">{t("vision.launch.command")}</label>
        <input id="vis-launch-command" className="input mono" type="text" autoComplete="off" spellCheck={false} value={command} onChange={(e) => setCommand(e.target.value)} />
        <label className="label" htmlFor="vis-launch-args">{t("vision.launch.args")}</label>
        <input id="vis-launch-args" className="input mono" type="text" autoComplete="off" spellCheck={false} value={args} onChange={(e) => setArgs(e.target.value)} />
        <label className="label" htmlFor="vis-launch-folder">{t("vision.launch.folder")}</label>
        <div className="row">
          <input
            id="vis-launch-folder"
            className="input mono grow"
            type="text"
            autoComplete="off"
            spellCheck={false}
            placeholder={t("vision.launch.projectFolder")}
            value={folder}
            onChange={(e) => setFolder(e.target.value)}
          />
          <button type="button" className="btn icon ghost sm" title={t("vision.launch.pick")} aria-label={t("vision.launch.pick")} onClick={() => void pick()}>
            <IconFolder size={15} aria-hidden />
          </button>
        </div>
        <label className="label" htmlFor="vis-launch-env">{t("vision.launch.env")}</label>
        <textarea
          id="vis-launch-env"
          className="input mono"
          rows={2}
          spellCheck={false}
          placeholder="DELTAX_MODEL_PATH=models/best.pt"
          value={env}
          onChange={(e) => setEnv(e.target.value)}
        />
      </div>
      <p className="small faint">{t("vision.launch.hint")}</p>
      {isNew ? <p className="small faint">{t("vision.launch.python")}</p> : null}
      <div className="row vis-wrap">
        <button type="button" className="btn sm primary" disabled={saving || !command.trim()} onClick={() => void save()}>
          <IconPlayerPlay size={14} aria-hidden />
          {t("vision.launch.saveRun")}
        </button>
        <button type="button" className="btn ghost sm" disabled={saving} onClick={onCancel}>
          {t("vision.launch.cancel")}
        </button>
        {onRemove ? (
          <button type="button" className="btn ghost sm" disabled={saving} onClick={() => void onRemove()}>
            {t("vision.launch.remove")}
          </button>
        ) : null}
      </div>
    </div>
  );
}
