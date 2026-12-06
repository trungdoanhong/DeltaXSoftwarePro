// Parts step, external detector: how the job finds its parts, whether its detector is
// connected, the types of object it reports (each one can become a part) and its settings.
// The detector itself runs outside the app and connects over DXV1. OWNER: ui-vision.
import { IconCamera, IconCopy, IconFolder, IconPlayerPlay, IconPlayerStop, IconPlus, IconTerminal2 } from "@tabler/icons-react";
import { useState } from "react";
import { api } from "../../api";
import type { Detector, DetectorRun, DetectorStart, ExternalDetectorInfo, ExternalState, VisionJob } from "../../api/types";
import { Collapsible } from "../../components/Collapsible";
import { Segmented } from "../../components/Segmented";
import { useT } from "../../i18n";
import { useApp } from "../../store/app";
import { ui } from "../../store/ui";
import { CommitNumber } from "./fields";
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
      ) : null}
    </div>
  );
}

interface StatusProps {
  job: VisionJob;
  external: ExternalState | null;
  /** The detector serving this job, if one is connected. */
  info: ExternalDetectorInfo | null;
  /** Why the last picture could not be searched (a timeout, a broken answer…). */
  problem: string | null;
  shoot: () => void;
  canShoot: boolean;
}

/** Connected or not; when not, where to connect and how. */
export function DetectorStatus({ job, external, info, problem, shoot, canShoot }: StatusProps) {
  const t = useT();
  const address = external?.address ?? null;
  const port = address?.split(":").pop() ?? "8844";
  const example = `python yolov8_detect.py --host 127.0.0.1 --port ${port}`;
  return (
    <div className="card vis-detector" data-state={info ? "on" : "off"}>
      {info ? (
        <>
          <div className="row vis-wrap">
            <span className="chip ok">{t("vision.detector.connected", { name: info.name ?? t("vision.detector.unnamed") })}</span>
            <span className="small muted">{info.job ? t("vision.detector.forJob") : t("vision.detector.forAll")}</span>
          </div>
          <span className="small mono">
            {t("vision.detector.counts", { sent: info.sent, answered: info.answered, stale: info.stale })}
            {info.lastMs != null ? ` · ${t("vision.detector.lastMs", { ms: Math.round(info.lastMs) })}` : ""}
          </span>
          {info.problem ? <p className="vis-note warn">{info.problem}</p> : null}
          {problem && problem !== info.problem ? <p className="vis-note warn">{problem}</p> : null}
        </>
      ) : external?.error ? (
        <p className="vis-note warn">{external.error}</p>
      ) : (
        <>
          <div className="row">
            <span className="chip">{address ? t("vision.detector.notConnected") : t("vision.detector.opening")}</span>
          </div>
          {address ? (
            <>
              <span className="small">{t("vision.detector.connectTo")}</span>
              <CopyLine text={address} />
              <span className="small">{t("vision.detector.example")}</span>
              <CopyLine text={example} />
              <span className="small faint">{t("vision.detector.ownJob", { name: job.name })}</span>
            </>
          ) : null}
        </>
      )}
      <div className="row">
        <button type="button" className="btn sm" disabled={!canShoot} onClick={shoot}>
          <IconCamera size={15} aria-hidden />
          {t("vision.detector.shoot")}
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
}

const RUN_CHIP = { needsApproval: "warn", running: "ok", restarting: "warn", stopped: "", failed: "bad" } as const;

/**
 * The app starts the detector itself: the command, whether this computer allows it, whether
 * it runs, its last lines of output. A command that came with the project runs only once the
 * operator allowed it here.
 */
export function DetectorLaunch({ job, run, saveJobNow, setExternal }: LaunchProps) {
  const t = useT();
  const start = job.detector?.start ?? null;
  const [editing, setEditing] = useState(false);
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
        onCancel={() => setEditing(false)}
        onRemove={
          start
            ? async () => {
                if (await saveJobNow(withStart(job, null))) setEditing(false);
              }
            : null
        }
        onSave={async (next) => {
          const saved = await saveJobNow(withStart(job, next));
          if (!saved) return;
          setEditing(false);
          // Typed here by the operator, on this computer: that is the permission.
          await act(() => api.visionAllowDetector(saved.id));
        }}
      />
    );
  }

  if (!start) {
    return (
      <div className="card vis-launch">
        <span className="label">{t("vision.launch.title")}</span>
        <p className="vis-note">{t("vision.launch.none")}</p>
        <div className="row">
          <button type="button" className="btn sm" onClick={() => setEditing(true)}>
            <IconTerminal2 size={15} aria-hidden />
            {t("vision.launch.set")}
          </button>
        </div>
      </div>
    );
  }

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
          <p className="small faint">{t("vision.launch.askWhy")}</p>
          <div className="row vis-wrap">
            <button type="button" className="btn sm primary" disabled={busy} onClick={() => void act(() => api.visionAllowDetector(job.id))}>
              <IconPlayerPlay size={14} aria-hidden />
              {t("vision.launch.allow")}
            </button>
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
