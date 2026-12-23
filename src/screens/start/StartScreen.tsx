// Start screen, shown every time the app opens: first the open project (what is in it, Open,
// New, Open folder, the other recent projects), then the devices to connect to it: detected
// devices → Connect → control in two clicks, the simulator and the network.
// Nothing here selects or connects by itself: a newly plugged device just appears.
// OWNER: ui-core.
import { practiceRobot } from "../../features/academy/elbot/course";
import { resumeElbot } from "../../features/academy/elbot/session";
import {
  IconSchool,
  IconArrowRight,
  IconDeviceDesktop,
  IconFileImport,
  IconFileZip,
  IconFlask,
  IconFolder,
  IconFolderOpen,
  IconFolderPlus,
  IconNetwork,
  IconPencil,
  IconPlugConnected,
  IconRefresh,
  IconSettings,
} from "@tabler/icons-react";
import { lazy, Suspense, useCallback, useEffect, useMemo, useRef, useState, type FormEvent } from "react";
import { api, toApiError } from "../../api";
import { isDeclined } from "../../api/connectGate";
import type { ApiError, DetectedDevice, DeviceInfo, OperatorSetup, RecentProject } from "../../api/types";
import { ErrorNote } from "../../components/ErrorNote";
import { NumberField } from "../../components/NumberField";
import { Spinner } from "../../components/Spinner";
import { access } from "../../features/access/accessStore";
import { ImportOffer } from "../../features/import/ImportWizard";
import { openProjectFile, openProjectFromDisk, openRecentProject, projectUi } from "../../features/project/projectActions";
import { useT } from "../../i18n";
import { useApp, useDevices } from "../../store/app";
import { onCoreEvent } from "../../store/events";
import { ui } from "../../store/ui";
import { DeviceCard } from "./DeviceCard";
import { buildCards, defaultSimulatorChoice } from "./cards";
import "./StartScreen.css";
import { resumeGuide } from "../../features/academy/progress";
import { projectKey } from "../../workspace/tasks";
import { NewProjectWizard } from "../../features/templates/NewProjectWizard";
import { feederProject, feederRobot } from "../../features/templates/feeder";
import { useAccess } from "../../features/access/accessStore";
import { ModelSelect } from "../../features/ui/ModelSelect";

/** Runs connect-like tasks, remembering per key whether one is running and how it failed. */
function useTasks() {
  const [busy, setBusy] = useState<Record<string, boolean>>({});
  const [errors, setErrors] = useState<Record<string, ApiError>>({});
  const mounted = useRef(true);
  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
    };
  }, []);

  const clear = useCallback((key: string) => {
    setErrors((prev) => {
      if (!(key in prev)) return prev;
      const next = { ...prev };
      delete next[key];
      return next;
    });
  }, []);

  /** Run `task`; on success open the workbench on the device it returned. */
  const connect = useCallback(
    async (key: string, task: () => Promise<DeviceInfo>) => {
      setBusy((prev) => ({ ...prev, [key]: true }));
      clear(key);
      try {
        const device = await task();
        ui.showWorkbench(device.config.id);
      } catch (e) {
        if (mounted.current && !isDeclined(e)) setErrors((prev) => ({ ...prev, [key]: toApiError(e) }));
      } finally {
        if (mounted.current) setBusy((prev) => ({ ...prev, [key]: false }));
      }
    },
    [clear],
  );

  return { busy, errors, connect, clear };
}

const AcademyHome = lazy(() => import("../../features/academy/AcademyHome"));
const Academy = lazy(() => import("../../features/academy/Academy"));

export function StartScreen() {
  // Offline lesson links select a fresh scene. They never create or open a user project.
  const [initial, setInitial] = useState(() => {
    if (location.protocol !== "file:") return undefined;
    const n = Number(new URLSearchParams(location.search).get("academy"));
    return Number.isInteger(n) && n >= 1 && n <= 15 ? n : undefined;
  });
  const [launch, setLaunch] = useState<{ id: number; mode: "guided" | "solo" | "exam" }>();
  const [learning, setLearning] = useState(initial !== undefined);
  const running = useApp(s => s.cell.running.length > 0 || s.cell.mode === "autoRunning");
  const t = useT();
  const devices = useDevices();
  const profiles = useApp((s) => s.profiles);
  const project = useApp((s) => s.project);
  const appInfo = useApp((s) => s.appInfo);
  const offline = location.protocol === "file:";
  const arm = useApp(s => practiceRobot(devices, s.vars));
  const feeder = useApp(s => feederProject(s.vars));
  const exam = useApp(s => !!s.vars.AcademyExam);
  const resume = !offline && feederRobot(devices) && feeder;
  const local = useAccess(s => s.status?.door !== "remote");
  const allowed = local && !running && devices.every(d => d.config.link.type === "simulated" || d.connection === "disconnected");
  const tasks = useTasks();

  const [scan, setScan] = useState<DetectedDevice[] | null>(null);
  const [scanning, setScanning] = useState(false);
  const [scanError, setScanError] = useState<ApiError | null>(null);
  const scanRun = useRef(0);

  const rescan = useCallback(async () => {
    const run = ++scanRun.current;
    setScanning(true);
    try {
      const found = await api.scanDevices();
      if (run !== scanRun.current) return;
      setScan(found);
      setScanError(null);
    } catch (e) {
      if (run !== scanRun.current) return;
      setScan((prev) => prev ?? []);
      setScanError(toApiError(e));
    } finally {
      if (run === scanRun.current) setScanning(false);
    }
  }, []);

  useEffect(() => {
    if (learning) return;
    void rescan();
    const offPorts = onCoreEvent("ports", () => void rescan());
    const offRemoved = onCoreEvent("deviceRemoved", () => void rescan());
    return () => {
      scanRun.current += 1;
      offPorts();
      offRemoved();
    };
  }, [rescan, learning]);

  const cards = useMemo(() => buildCards(scan ?? [], devices, profiles), [scan, devices, profiles]);
  const firstLook = scan === null;

  useEffect(() => { if (!allowed) { setLearning(false); setLaunch(undefined); } }, [allowed]);
  if (offline && learning && allowed) return (
    <Suspense fallback={<Spinner />}><Academy initial={initial} onExit={() => { setInitial(undefined); setLearning(false); }} /></Suspense>
  );

  return (
    <div className="start">
      <header className="start-top">
        <div className="start-brand">
          <svg className="start-mark" viewBox="0 0 24 24" width="22" height="22" aria-hidden>
            <path d="M12 3.5 21 19H3L12 3.5Z" fill="none" stroke="currentColor" strokeWidth="2" strokeLinejoin="round" />
            <circle cx="12" cy="14" r="2" fill="currentColor" />
          </svg>
          <span className="start-brand-name">{t("app.name")}</span>
        </div>
        <div className="row">
          <button
            type="button"
            className="btn ghost"
            aria-label={t("start.import")}
            title={t("start.import")}
            onClick={() => ui.openImport()}
          >
            <IconFileImport size={16} aria-hidden />
            <span className="start-top-label">{t("start.import")}</span>
          </button>
          <button
            type="button"
            className="btn ghost"
            aria-label={t("common.settings")}
            title={t("common.settings")}
            onClick={() => ui.openSettings()}
          >
            <IconSettings size={16} aria-hidden />
            <span className="start-top-label">{t("common.settings")}</span>
          </button>
        </div>
      </header>

      <div className="start-scroll scroll">
        <div className="start-body">
          <ProjectSection />
          {learning && allowed && !launch && <Suspense fallback={<Spinner/>}>
            <AcademyHome elbotSession={arm && project ? projectKey(project) : undefined}
              resumeArm={(id, mode) => {
                if (!arm || !project) return;
                resumeElbot(projectKey(project), id, mode);
                ui.showWorkbench(arm.config.id);
              }} session={resume && !exam && project ? projectKey(project) : undefined}
              close={() => setLearning(false)} exam={() => setLaunch({ id: 1, mode: "exam" })}
              start={(id, mode) => {
                if (resume && !exam && project) {
                  resumeGuide(projectKey(project), id, mode);
                  ui.showWorkbench(devices[0].config.id);
                } else setLaunch({ id, mode });
              }}/>
          </Suspense>}
          {launch && allowed && <NewProjectWizard guided initial="feeder" launch={launch}
            onClose={() => { setLaunch(undefined); setLearning(false); }}/>}
          {local && <section className="start-academy card">
            <IconSchool size={24} aria-hidden />
            <div className="grow">
              <h2>{t("ac.title")}</h2>
              <p className="muted">{t(allowed ? "ac.invite" : "ac.blocked")}</p>
            </div>
            {arm && project && <button className="btn primary" disabled={!allowed}
              onClick={() => { resumeElbot(projectKey(project)); ui.showWorkbench(arm.config.id); }}>{t("guide.resume")}</button>}
            {resume && <button className="btn primary" disabled={!allowed}
              onClick={() => { if (project) resumeGuide(projectKey(project)); ui.showWorkbench(devices[0].config.id); }}>{t("guide.resume")}</button>}
            <button type="button" className="btn" disabled={!allowed} onClick={() => setLearning(true)}>
              {t("ac.open")} <IconArrowRight size={15} aria-hidden />
            </button>
          </section>}

          <main className="start-main">
            <ImportOffer inline />
            <div className="start-heading">
              <div className="grow">
                <h2>{t("start.devices.title")}</h2>
                <p className="muted">{t("start.devices.subtitle", { project: project?.name ?? "—" })}</p>
              </div>
              <button type="button" className="btn" onClick={() => void rescan()} disabled={scanning}>
                {scanning ? <Spinner /> : <IconRefresh size={16} aria-hidden />}
                {scanning ? t("start.scanning") : t("start.rescan")}
              </button>
            </div>

            {scanError ? <ErrorNote error={scanError} /> : null}

            {firstLook ? (
              <div className="start-empty card" aria-busy="true">
                <Spinner size={18} />
                <span className="muted">{t("start.looking")}</span>
              </div>
            ) : cards.length === 0 ? (
              <div className="start-empty card">
                <IconPlugConnected size={36} stroke={1.3} aria-hidden />
                <div className="start-empty-title">{t("start.empty.title")}</div>
                <p className="muted">{t("start.empty.text")}</p>
              </div>
            ) : (
              <ul className="start-cards" aria-label={t("start.devices")}>
                {cards.map((card) => (
                  <li key={card.key}>
                    <DeviceCard
                      card={card}
                      profiles={profiles}
                      busy={Boolean(tasks.busy[card.key])}
                      error={tasks.errors[card.key] ?? null}
                      onConnect={(task) => void tasks.connect(card.key, task)}
                      onClearError={() => tasks.clear(card.key)}
                      onRescan={() => void rescan()}
                    />
                  </li>
                ))}
              </ul>
            )}

            <div className="start-more">
              <SimulatorStart
                busy={Boolean(tasks.busy.simulator)}
                error={tasks.errors.simulator ?? null}
                onStart={(model) => void tasks.connect("simulator", () => api.startDemo(model))}
              />
              <NetworkConnect
                busy={Boolean(tasks.busy.network)}
                error={tasks.errors.network ?? null}
                onConnect={(host, port) =>
                  void tasks.connect("network", () => api.quickConnect({ type: "tcp", host, port }))
                }
              />
            </div>
          </main>
        </div>

        <footer className="start-foot faint small">
          {appInfo ? `${appInfo.name} ${appInfo.version}` : null}
        </footer>
      </div>
    </div>
  );
}

// ───────────────────────────── simulator ─────────────────────────────

function SimulatorStart(props: { busy: boolean; error: ApiError | null; onStart: (model: string) => void }) {
  const t = useT();
  const profiles = useApp((s) => s.profiles);
  const simulated = useMemo(() => profiles.filter((p) => p.simulated), [profiles]);
  const [picked, setPicked] = useState("");
  const model = simulated.some((p) => p.id === picked) ? picked : defaultSimulatorChoice(profiles);

  return (
    <section className="start-more-block card">
      <h2>
        <IconFlask size={16} aria-hidden />
        {t("start.sim.title")}
      </h2>
      <p className="muted small">{t("start.sim.text")}</p>
      <div className="start-more-row">
        <ModelSelect
          className="grow"
          label={t("start.sim.model")}
          profiles={simulated}
          value={model}
          disabled={props.busy || simulated.length === 0}
          onChange={setPicked}
        />
        <button
          type="button"
          className="btn"
          disabled={props.busy || !model}
          onClick={() => props.onStart(model)}
        >
          {props.busy ? <Spinner /> : null}
          {t("start.sim.button")}
        </button>
      </div>
      {props.error ? <ErrorNote error={props.error} /> : null}
    </section>
  );
}

// ───────────────────────────── network ─────────────────────────────

const DEFAULT_TCP_PORT = 8844;

function NetworkConnect(props: {
  busy: boolean;
  error: ApiError | null;
  onConnect: (host: string, port: number) => void;
}) {
  const t = useT();
  const [host, setHost] = useState("");
  const [port, setPort] = useState<number | null>(DEFAULT_TCP_PORT);
  const portOk = port != null && Number.isInteger(port) && port >= 1 && port <= 65535;
  const ready = host.trim() !== "" && portOk && !props.busy;

  const submit = (e: FormEvent) => {
    e.preventDefault();
    if (ready && port != null) props.onConnect(host.trim(), port);
  };

  return (
    <section className="start-more-block card">
      <h2>
        <IconNetwork size={16} aria-hidden />
        {t("start.net.title")}
      </h2>
      <p className="muted small">{t("start.net.text")}</p>
      <form className="start-more-row is-fields" onSubmit={submit}>
        <label className="start-field grow">
          <span className="small muted">{t("start.net.host")}</span>
          <input
            className="input mono"
            placeholder={t("start.net.hostPlaceholder")}
            autoComplete="off"
            spellCheck={false}
            value={host}
            disabled={props.busy}
            onChange={(e) => setHost(e.target.value)}
          />
        </label>
        <label className="start-field">
          <span className="small muted">{t("start.net.port")}</span>
          <NumberField
            label={t("start.net.port")}
            value={port}
            onChange={setPort}
            min={1}
            max={65535}
            width="72px"
            disabled={props.busy}
          />
        </label>
        <button type="submit" className="btn" disabled={!ready}>
          {props.busy ? <Spinner /> : null}
          {t("common.connect")}
        </button>
      </form>
      {props.error ? <ErrorNote error={props.error} /> : null}
    </section>
  );
}

// ───────────────────────────── project ─────────────────────────────

/** Something the engineer set up on the operator screen (else it is not offered here). */
function operatorSetUp(setup: OperatorSetup | null): boolean {
  if (!setup) return false;
  return setup.products.length > 0 || setup.values.length > 0 || setup.inputs.length > 0 || setup.camera !== null;
}

/** The open project: what is in it and the way in, then the other projects. */
function ProjectSection() {
  const t = useT();
  const project = useApp((s) => s.project);
  const deviceCount = useApp((s) => Object.keys(s.devices).length);
  const programCount = useApp((s) => Object.keys(s.programs).length);
  const operator = useApp((s) => s.operator);
  const [jobs, setJobs] = useState<number | null>(null);

  useEffect(() => {
    let alive = true;
    setJobs(null);
    api.visionState().then(
      (state) => alive && setJobs(state.jobs.length),
      () => alive && setJobs(0),
    );
    return () => {
      alive = false;
    };
  }, [project?.path]);

  const count = (n: number, one: string, many: string) => t(n === 1 ? one : many, { n });
  const facts = [
    count(deviceCount, "start.project.devices.one", "start.project.devices.many"),
    count(programCount, "start.project.programs.one", "start.project.programs.many"),
  ];
  if (jobs) facts.push(count(jobs, "start.project.jobs.one", "start.project.jobs.many"));
  const empty = deviceCount === 0 && programCount === 0 && !jobs;
  const hasOperator = operatorSetUp(operator);

  return (
    <section className="start-project" aria-label={t("start.project")}>
      <div className="start-project-card card">
        <div className="start-project-icon" aria-hidden>
          <IconFolder size={26} stroke={1.6} />
        </div>
        <div className="start-project-text">
          <div className="start-project-label">{t("start.project.current")}</div>
          <div className="start-project-title">
            <h1 title={project?.path}>{project?.name ?? "—"}</h1>
            <button
              type="button"
              className="ws-icon-btn sm"
              onClick={projectUi.openRename}
              aria-label={t("start.project.rename")}
              title={t("start.project.rename")}
            >
              <IconPencil size={14} />
            </button>
          </div>
          <p className="start-project-facts">{empty ? t("start.project.empty") : facts.join(" · ")}</p>
          {project?.isDefault ? <p className="start-project-hint faint small">{t("start.project.defaultHint")}</p> : null}
        </div>
        <div className="start-project-actions">
          <button type="button" className="btn primary start-project-open" onClick={() => ui.showWorkbench()}>
            {t("start.project.open")}
            <IconArrowRight size={16} aria-hidden />
          </button>
          {hasOperator ? (
            <button type="button" className="btn" onClick={() => void access.enterOperator()}>
              <IconDeviceDesktop size={15} aria-hidden />
              {t("start.project.operator")}
            </button>
          ) : null}
        </div>
      </div>

      <div className="start-project-more">
        <div className="start-project-buttons">
          <button type="button" className="btn" onClick={projectUi.openNew}>
            <IconFolderPlus size={15} aria-hidden />
            {t("start.project.new")}
          </button>
          <button type="button" className="btn" onClick={() => void openProjectFromDisk()}>
            <IconFolderOpen size={15} aria-hidden />
            {t("start.project.openFolder")}
          </button>
          <button type="button" className="btn" onClick={() => void openProjectFile()}>
            <IconFileZip size={15} aria-hidden />
            {t("start.project.openFile")}
          </button>
        </div>
        <RecentProjects currentPath={project?.path ?? null} />
      </div>
    </section>
  );
}

// ───────────────────────────── recent projects ─────────────────────────────

function RecentProjects({ currentPath }: { currentPath: string | null }) {
  const t = useT();
  const [recent, setRecent] = useState<RecentProject[] | null>(null);
  const [opening, setOpening] = useState<string | null>(null);

  useEffect(() => {
    let alive = true;
    api
      .recentProjects()
      .then((list) => alive && setRecent(list))
      .catch(() => alive && setRecent([]));
    return () => {
      alive = false;
    };
    // Reload when another project becomes the open one.
  }, [currentPath]);

  const open = async (project: RecentProject) => {
    setOpening(project.path);
    try {
      await openRecentProject(project.path);
    } finally {
      setOpening(null);
    }
  };

  const others = (recent ?? []).filter((p) => p.path !== currentPath).slice(0, 8);
  if (recent !== null && others.length === 0) return null;

  return (
    <div className="start-recent-block">
      <h2>{t("start.recent.title")}</h2>
      {recent === null ? (
        <p className="faint small">{t("common.loading")}</p>
      ) : (
        <ul className="start-recent">
          {others.map((p) => (
            <li key={p.path}>
              <button
                type="button"
                className="start-recent-item"
                disabled={p.missing || opening !== null}
                title={p.missing ? t("start.recent.missing") : p.path}
                onClick={() => void open(p)}
              >
                {opening === p.path ? <Spinner /> : <IconFolder size={15} aria-hidden />}
                <span className="start-recent-name">{p.name}</span>
                {p.missing ? <span className="chip warn">{t("start.recent.missingChip")}</span> : null}
              </button>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}
