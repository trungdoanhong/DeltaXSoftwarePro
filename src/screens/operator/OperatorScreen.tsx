import { runKey, taskReporter } from "../../workspace/tasks";
// The operator screen: one locked page for the people who run a cell. It shows what the cell
// is doing, offers one next step at a time (Run, Home, the fault steps) and keeps STOP in the
// same place always. What else it shows is the engineer's choice (OperatorSetupDialog).
// OWNER: ui-operator.
import { useEffect, useMemo, useState } from "react";
import { diagnosticText } from "../../i18n/diagnosticsVi";
import {
  IconAlertTriangle,
  IconHome,
  IconLoader2,
  IconLock,
  IconPlayerPlayFilled,
  IconPlayerStopFilled,
  IconRobot,
} from "@tabler/icons-react";
import { api } from "../../api";
import { isRemoteDoor } from "../../api/remote";
import { devicesToReconnect } from "../../api/motionReadiness";
import { errorText } from "../../components/format";
import { PracticeCard, ProductionCard } from "../../features/production/ProductionCard";
import { FileProblems } from "../../features/project/FileProblems";
import { useProduction } from "../../features/production/useProduction";
import { stopEverything, useStop } from "../../features/stop/stop";
import { clockTime } from "../../components/platform";
import { useT } from "../../i18n";
import { useApp, useDevices } from "../../store/app";
import { ui } from "../../store/ui";
import { refreshVision } from "../../store/vision";
import { ResetFaultDialog } from "../workbench/FaultBanner";
import type { ProgramDoc } from "../../api/types";
import { elapsed, operatorView, runList, setupProblems, type OperatorView, type Phase, type SetupProblem } from "./model";
import { access } from "../../features/access/accessStore";
import { useTouch } from "../../features/touch/touchStore";
import { ExitDialog, HomeDialog } from "./OperatorDialogs";
import { CameraCard, DeviceChips, InputsCard, MessagesCard, ValuesCard } from "./OperatorParts";
import "./operator.css";

/** Ticks every second: the clock and the running time. */
function useNow(): number {
  const [now, setNow] = useState(Date.now());
  useEffect(() => {
    const timer = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(timer);
  }, []);
  return now;
}

const PHASE_TONE: Record<Phase, string> = {
  ready: "ok",
  running: "run",
  stopping: "warn",
  fault: "bad",
  locked: "bad",
  notConnected: "warn",
  needsHome: "warn",
  homing: "warn",
  nothingToRun: "idle",
  notSetUp: "warn",
};

/** How often what Run needs is looked at again while the screen is open (a camera set meanwhile). */
const SETUP_EVERY = 4000;

/**
 * What Run's programs need that is not set up yet: their sources are read when the list
 * changes, the cameras every few seconds. Null until first known.
 */
function useSetupProblems(setup: ReturnType<typeof useApp.getState>["operator"]): SetupProblem[] | null {
  const programs = useApp((s) => s.programs);
  const devices = useDevices();
  const { list, product } = useMemo(() => runList(setup, programs), [setup, programs]);
  // Read again when a program of the list is saved.
  const key = list.map((p) => `${p.id}@${p.revision}`).join(",");
  const [docs, setDocs] = useState<ProgramDoc[] | null>(null);
  const vision = useApp((s) => s.vision);

  useEffect(() => {
    let stopped = false;
    Promise.all(list.map((p) => api.getProgram(p.id)))
      .then((all) => !stopped && setDocs(all))
      .catch(() => !stopped && setDocs([]));
    return () => {
      stopped = true;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps -- `key` stands for the list
  }, [key]);

  // Changes are announced; a cable pulled out of a camera is not.
  useEffect(() => {
    void refreshVision();
    const timer = setInterval(() => !document.hidden && void refreshVision(), SETUP_EVERY);
    return () => clearInterval(timer);
  }, []);

  return useMemo(
    () => (docs && vision
        ? setupProblems({ programs: docs.map((d) => ({ ...d, meta: programs[d.meta.id] ?? d.meta })), jobs: vision.jobs, cameras: vision.cameras, product, devices })
        : null),
    [docs, programs, vision, product, devices],
  );
}

/** The phases in which the band tells that the last Run stopped on an error. */
const SHOWS_FAILURE: Phase[] = ["ready", "needsHome", "notConnected"];

export function OperatorScreen() {
  const t = useT();
  const setup = useApp((s) => s.operator);
  const production = useProduction("shift");
  const countVar = production.setup?.countVar ?? null;
  const project = useApp((s) => s.project);
  const cell = useApp((s) => s.cell);
  const programs = useApp((s) => s.programs);
  const workers = useApp((s) => s.workers);
  const requireHome = useApp((s) => s.settings?.safety.requireHome ?? true);
  const devices = useDevices();
  const now = useNow();
  const [exiting, setExiting] = useState(false);
  const problems = useSetupProblems(setup);

  const view = useMemo(
    () => operatorView({ setup, cell, devices, programs, workers, requireHome, problems: problems ?? [] }),
    [setup, cell, devices, programs, workers, requireHome, problems],
  );
  // A Run that ended on an error stays in front of the operator until the next Run.
  const failed = view.failure !== null && SHOWS_FAILURE.includes(view.phase);
  const tone = failed ? "bad" : PHASE_TONE[view.phase];
  /** Ask what leaving needs now: the password may have been set since this screen opened. */
  const leave = () => {
    void access
      .load()
      .catch(() => {})
      .finally(() => setExiting(true));
  };
  const title = setup?.title || project?.name || "";

  return (
    <div className="op" data-tone={tone}>
      <header className="op-top">
        <IconRobot size={22} aria-hidden />
        <div className="op-top-title">
          <div className="op-title">{title}</div>
          <div className="op-subtitle">{t("op.subtitle")}</div>
        </div>
        <span className="op-pill" role="status">
          {failed ? t("op.phase.failed") : t(`op.phase.${view.phase}`)}
        </span>
        <span className="op-clock">{clockTime(now).slice(0, 5)}</span>
        <button type="button" className="op-icon-btn op-exit" onClick={leave} title={t(isRemoteDoor ? "op.exit.remote" : "op.exit")}>
          <IconLock size={18} aria-hidden />
          <span>{t(isRemoteDoor ? "op.exit.remote.short" : "op.exit.short")}</span>
        </button>
      </header>
      <Band view={view} now={now} failed={failed} />
      <FileProblems operator />
      <main className={setup?.camera ? "op-body op-with-camera" : "op-body"}>
        <section className="op-col op-controls">
          <ProductPicker view={view} />
          <MainAction view={view} />
          {view.phase === "nothingToRun" && view.missing.length === 0 && (
            <button type="button" className="btn op-setup" onClick={leave}>
              {t("op.setupNow")}
            </button>
          )}
          <StopAllButton />
          {(view.phase === "fault" || view.phase === "locked") && <FaultSteps />}
          <DeviceChips devices={devices} />
        </section>
        <section className="op-col op-info">
          <ProductionCard production={production} />
          <PracticeCard production={production} />
          {/* The count of the shift is already on the production card: not twice. */}
          <ValuesCard values={(setup?.values ?? []).filter((v) => v.var.toLowerCase() !== countVar?.toLowerCase())} />
          <InputsCard inputs={setup?.inputs ?? []} />
          {!setup?.camera && <MessagesCard programs={view.list.map((p) => p.id)} />}
        </section>
        {setup?.camera && (
          <section className="op-col op-preview">
            <CameraCard job={setup.camera} />
            <MessagesCard programs={view.list.map((p) => p.id)} />
          </section>
        )}
      </main>
      <ExitDialog open={exiting} hasPin={setup?.hasPin ?? false} onClose={() => setExiting(false)} />
    </div>
  );
}

function Band({ view, now, failed }: { view: OperatorView; now: number; failed: boolean }) {
  const t = useT();
  const cell = useApp((s) => s.cell);
  const product = view.product?.name;
  if (failed && view.failure) {
    const { program, line, error } = view.failure;
    const where = line !== null ? t("op.band.failedAt", { program: program.name, line }) : t("op.band.failed", { program: program.name });
    const next = view.phase === "needsHome" ? t("op.band.failedHome") : view.phase === "ready" ? t("op.band.failedRun") : "";
    return (
      <div className="op-band" role="alert">
        <IconAlertTriangle size={18} aria-hidden />
        <span>
          {where} <strong>{t("op.band.failedTell")}</strong> {next}
          {error && (
            <span className="op-band-details">
              {t("op.band.details")}: {diagnosticText(error)}
            </span>
          )}
        </span>
      </div>
    );
  }
  let text: string;
  switch (view.phase) {
    case "ready":
      text = product ? t("op.band.readyProduct", { product }) : t("op.band.ready");
      break;
    case "running": {
      const time = elapsed(view.startedAt ? now - view.startedAt : 0);
      text = product ? t("op.band.runningProduct", { product, time }) : t("op.band.running", { time });
      break;
    }
    case "stopping":
      text = t("op.band.stopping");
      break;
    case "fault":
      text = t("op.band.fault", { what: cell.fault ? errorText(cell.fault, t) : t("fault.unknown") });
      break;
    case "locked":
      text = cell.interlock ? t(`control.banner.${cell.interlock.reason}`) : t("op.phase.locked");
      break;
    case "notConnected":
      text = t("op.band.notConnected", { names: view.offline.map((d) => d.config.name).join(", ") });
      break;
    case "homing":
      text = t("op.homing");
      break;
    case "needsHome":
      text = t("op.band.needsHome");
      break;
    case "nothingToRun":
      text = view.missing.length > 0 && product ? t("op.band.missing", { product }) : t("op.band.nothingToRun");
      break;
    case "notSetUp":
      text = t("op.band.notSetUp", {
        what: view.problems
          .map((p) => {
            if (p.kind === "noCamera") return t("op.band.notSetUp.noCamera", { job: p.job });
            if (p.kind === "cameraMissing") return t("op.band.notSetUp.cameraMissing", { job: p.job, camera: p.camera });
            return t("op.band.notSetUp.notChecked", { program: p.program, robot: p.robot });
          })
          .join("; "),
      });
      break;
  }
  return (
    <div className="op-band" role={view.phase === "fault" || view.phase === "locked" ? "alert" : "status"}>
      {(view.phase === "fault" || view.phase === "locked") && <IconAlertTriangle size={18} aria-hidden />}
      <span>{text}</span>
    </div>
  );
}

function ProductPicker({ view }: { view: OperatorView }) {
  const t = useT();
  const setup = useApp((s) => s.operator);
  const touchMode = useTouch((s) => s.active);
  const [busy, setBusy] = useState(false);
  if (!setup || setup.products.length === 0) return null;
  const locked = view.phase === "homing" || view.phase === "running" || view.phase === "stopping" || busy;
  const choose = async (id: string) => {
    setBusy(true);
    try {
      useApp.setState({ operator: await api.operatorSelectProduct(id) });
    } catch (e) {
      ui.toastError(e);
    } finally {
      setBusy(false);
    }
  };
  if (touchMode) {
    // A finger picks from big tiles: a drop-down list is small and far from the finger.
    return (
      <div className="op-field">
        <span className="op-label" id="op-products-label">
          {t("op.product")}
        </span>
        <div className="op-products" role="radiogroup" aria-labelledby="op-products-label">
          {setup.products.map((p) => {
            const on = p.id === setup.product;
            return (
              <button
                key={p.id}
                type="button"
                role="radio"
                aria-checked={on}
                className={`op-product${on ? " is-on" : ""}`}
                disabled={locked}
                onClick={() => !on && void choose(p.id)}
              >
                {p.name}
              </button>
            );
          })}
        </div>
      </div>
    );
  }
  return (
    <label className="op-field">
      <span className="op-label">{t("op.product")}</span>
      <select className="op-select" value={setup.product ?? ""} disabled={locked} onChange={(e) => void choose(e.target.value)}>
        {setup.products.map((p) => (
          <option key={p.id} value={p.id}>
            {p.name}
          </option>
        ))}
      </select>
    </label>
  );
}

/** The one big button: Run, Home or Stop, by phase. */
function MainAction({ view }: { view: OperatorView }) {
  const t = useT();
  const [busy, setBusy] = useState(false);
  const [homing, setHoming] = useState(false);
  useEffect(() => {
    if (view.phase !== "needsHome") setHoming(false);
  }, [view.phase]);

  const call = async (action: () => Promise<unknown>, done?: string) => {
    setBusy(true);
    try {
      await action();
      if (done) ui.toast("success", done);
    } catch (e) {
      ui.toastError(e);
    } finally {
      setBusy(false);
    }
  };

  if (view.phase === "running" || view.phase === "stopping") {
    return (
      <button
        type="button"
        className="op-big op-big-stop"
        disabled={busy || view.phase === "stopping"}
        title={t("op.stopPrograms.hint")}
        onClick={() => void call(() => api.operatorStop())}
      >
        <span className="op-big-main">
          {busy || view.phase === "stopping" ? <IconLoader2 size={22} className="ws-spin" aria-hidden /> : <IconPlayerStopFilled size={22} aria-hidden />}
          {t("op.stopPrograms")}
        </span>
        <span className="op-big-sub">{t("op.stopPrograms.sub")}</span>
      </button>
    );
  }
  if (view.phase === "homing") {
    return (
      <button type="button" className="op-big op-big-home" disabled>
        <IconLoader2 size={22} className="ws-spin" aria-hidden />
        {t("op.homing")}
      </button>
    );
  }
  if (view.phase === "needsHome") {
    return (
      <>
        <button type="button" className="op-big op-big-home" disabled={busy} onClick={() => setHoming(true)}>
          {busy ? <IconLoader2 size={22} className="ws-spin" aria-hidden /> : <IconHome size={22} aria-hidden />}
          {busy ? t("op.homing") : t("op.home")}
        </button>
        <HomeDialog
          open={homing}
          robots={view.unhomed}
          onClose={() => setHoming(false)}
          onConfirm={() => {
            setHoming(false);
            void call(async () => {
              for (const robot of view.unhomed) await api.deviceAction(robot.config.id, { type: "home" });
            });
          }}
        />
      </>
    );
  }
  const can = view.phase === "ready";
  return (
    <button
      type="button"
      className="op-big op-big-run"
      disabled={!can || busy}
      // No "Started" note: the band says Running, or why the Run ended at once.
      onClick={() => void call(async () => {
        const record = taskReporter();
        const workers = await api.operatorRun();
        for (const worker of workers) record("operator", runKey(worker));
        return workers;
      })}
    >
      {busy ? <IconLoader2 size={22} className="ws-spin" aria-hidden /> : <IconPlayerPlayFilled size={22} aria-hidden />}
      {t("op.run")}
    </button>
  );
}

function StopAllButton() {
  const t = useT();
  const lastAt = useStop((s) => s.lastAt);
  const flash = Date.now() - lastAt < 600;
  return (
    <button
      type="button"
      className={`op-big op-big-estop${flash ? " flash" : ""}`}
      title={t("op.stopAll.hint")}
      onClick={() => void stopEverything()}
    >
      <span className="op-big-main">
        <IconPlayerStopFilled size={22} aria-hidden />
        {t("op.stopAll")}
      </span>
      <span className="op-big-sub">
        {t("op.stopAll.sub")} <span className="keys-only">{t("op.stopAll.key")}</span>
      </span>
    </button>
  );
}

/** The way out of a fault, one step at a time: reconnect, confirm the cell is safe, Home, Run. */
function FaultSteps() {
  const t = useT();
  const cell = useApp((s) => s.cell);
  const devices = useApp((s) => s.devices);
  const [reconnecting, setReconnecting] = useState<string | null>(null);
  const [confirming, setConfirming] = useState(false);
  const held = devicesToReconnect(cell);
  const lock = cell.interlock ?? null;
  const name = (id: string) => devices[id]?.config.name ?? id;

  const reconnect = async (id: string) => {
    setReconnecting(id);
    try {
      if (cell.quarantined.includes(id)) await api.cellRecoverDevice(id);
      else await api.connectDevice(id);
    } catch (e) {
      ui.toastError(e);
    } finally {
      setReconnecting(null);
    }
  };

  return (
    <div className="op-fix" aria-label={t("op.fix.title")}>
      <div className="op-label">{t("op.fix.title")}</div>
      <ol className="op-steps">
        {held.map((id) => (
          <li key={id} className="op-step now">
            <button type="button" className="op-step-btn" disabled={reconnecting !== null} onClick={() => void reconnect(id)}>
              {reconnecting === id ? t("op.fix.reconnecting", { name: name(id) }) : t("op.fix.reconnect", { name: name(id) })}
            </button>
          </li>
        ))}
        {lock && held.length === 0 && <li className="op-step now">{t(`control.block.${lock.reason}`)}</li>}
        {cell.mode !== "ready" && <li className={`op-step${held.length === 0 && !lock ? " now" : ""}`}>
          {held.length === 0 && !lock ? (
            <button type="button" className="op-step-btn" onClick={() => setConfirming(true)}>
              {t("op.fix.reset")}
            </button>
          ) : (
            t("op.fix.reset")
          )}
        </li>}
        <li className="op-step">{t("op.fix.home")}</li>
        <li className="op-step">{t("op.fix.run")}</li>
      </ol>
      <ResetFaultDialog open={confirming} fault={cell.fault} onClose={() => setConfirming(false)} />
    </div>
  );
}
