// Start screen: detected devices → Connect → control in two clicks. Everything else
// (network, simulator, projects, import, settings) is reachable but secondary.
// Nothing here selects or connects by itself: a newly plugged device just appears.
// OWNER: ui-core.
import {
  IconArrowRight,
  IconFileImport,
  IconFlask,
  IconFolder,
  IconNetwork,
  IconPlugConnected,
  IconRefresh,
  IconSettings,
} from "@tabler/icons-react";
import { useCallback, useEffect, useMemo, useRef, useState, type FormEvent } from "react";
import { api, toApiError } from "../../api";
import { isDeclined } from "../../api/connectGate";
import type { ApiError, DetectedDevice, DeviceInfo, RecentProject } from "../../api/types";
import { ErrorNote } from "../../components/ErrorNote";
import { NumberField } from "../../components/NumberField";
import { Spinner } from "../../components/Spinner";
import { useT } from "../../i18n";
import { useApp, useDevices } from "../../store/app";
import { onCoreEvent } from "../../store/events";
import { ui } from "../../store/ui";
import { DeviceCard } from "./DeviceCard";
import { buildCards, defaultSimulatorChoice } from "./cards";
import "./StartScreen.css";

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

export function StartScreen() {
  const t = useT();
  const devices = useDevices();
  const profiles = useApp((s) => s.profiles);
  const project = useApp((s) => s.project);
  const appInfo = useApp((s) => s.appInfo);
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
    void rescan();
    const offPorts = onCoreEvent("ports", () => void rescan());
    const offRemoved = onCoreEvent("deviceRemoved", () => void rescan());
    return () => {
      scanRun.current += 1;
      offPorts();
      offRemoved();
    };
  }, [rescan]);

  const cards = useMemo(() => buildCards(scan ?? [], devices, profiles), [scan, devices, profiles]);
  const firstLook = scan === null;
  const hasConnected = devices.some((d) => d.connection === "connected");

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
          <main className="start-main">
            <div className="start-heading">
              <div className="grow">
                <h1>{t("start.title")}</h1>
                <p className="muted">{t("start.subtitle")}</p>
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

          <aside className="start-side">
            <section className="start-side-block">
              <h2>{t("start.project")}</h2>
              <div className="start-project-name" title={project?.path}>
                <IconFolder size={16} aria-hidden />
                <span>{project?.name ?? "—"}</span>
              </div>
              <button type="button" className="btn start-open" onClick={() => ui.showWorkbench()}>
                {hasConnected ? t("start.openWorkbench") : t("start.openWithoutDevice")}
                <IconArrowRight size={15} aria-hidden />
              </button>
            </section>
            <RecentProjects currentPath={project?.path ?? null} />
          </aside>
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
        <select
          className="select grow"
          aria-label={t("start.sim.model")}
          value={model}
          disabled={props.busy || simulated.length === 0}
          onChange={(e) => setPicked(e.target.value)}
        >
          {simulated.map((p) => (
            <option key={p.id} value={p.id}>
              {p.name}
            </option>
          ))}
        </select>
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
      <form className="start-more-row" onSubmit={submit}>
        <input
          className="input grow mono"
          aria-label={t("start.net.host")}
          placeholder={t("start.net.hostPlaceholder")}
          autoComplete="off"
          spellCheck={false}
          value={host}
          disabled={props.busy}
          onChange={(e) => setHost(e.target.value)}
        />
        <NumberField
          label={t("start.net.port")}
          title={t("start.net.port")}
          value={port}
          onChange={setPort}
          min={1}
          max={65535}
          width="72px"
          disabled={props.busy}
        />
        <button type="submit" className="btn" disabled={!ready}>
          {props.busy ? <Spinner /> : null}
          {t("common.connect")}
        </button>
      </form>
      {props.error ? <ErrorNote error={props.error} /> : null}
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
      const opened = await api.openProject(project.path);
      ui.toast("success", t("start.recent.opened", { name: opened.name }));
    } catch (e) {
      ui.toastError(e);
    } finally {
      setOpening(null);
    }
  };

  const others = (recent ?? []).filter((p) => p.path !== currentPath);

  return (
    <section className="start-side-block">
      <h2>{t("start.recent.title")}</h2>
      {recent === null ? (
        <p className="faint small">{t("common.loading")}</p>
      ) : others.length === 0 ? (
        <p className="faint small">{t("start.recent.empty")}</p>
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
    </section>
  );
}
