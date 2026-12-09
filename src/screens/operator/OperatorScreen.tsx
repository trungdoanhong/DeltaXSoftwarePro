// The operator screen: one locked page for the people who run a cell. It shows what the cell
// is doing, offers one next step at a time (Run, Home, the fault steps) and keeps STOP in the
// same place always. What else it shows is the engineer's choice (OperatorSetupDialog).
// OWNER: ui-operator.
import { useEffect, useMemo, useState } from "react";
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
import { errorText } from "../../components/format";
import { ProductionCard } from "../../features/production/ProductionCard";
import { useProduction } from "../../features/production/useProduction";
import { stopEverything, useStop } from "../../features/stop/stop";
import { clockTime } from "../../features/ui/platform";
import { useT } from "../../i18n";
import { useApp, useDevices } from "../../store/app";
import { ui } from "../../store/ui";
import { ResetFaultDialog } from "../workbench/FaultBanner";
import { elapsed, operatorView, type OperatorView, type Phase } from "./model";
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
  notConnected: "warn",
  needsHome: "warn",
  nothingToRun: "idle",
};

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

  const view = useMemo(
    () => operatorView({ setup, cell, devices, programs, workers, requireHome }),
    [setup, cell, devices, programs, workers, requireHome],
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
        <button type="button" className="op-icon-btn" onClick={leave} aria-label={t("op.exit")} title={t("op.exit")}>
          <IconLock size={18} />
        </button>
      </header>
      <Band view={view} now={now} failed={failed} />
      <main className="op-body">
        <section className="op-col op-controls">
          <ProductPicker view={view} />
          <MainAction view={view} />
          <StopAllButton />
          {view.phase === "fault" && <FaultSteps />}
          <DeviceChips devices={devices} />
        </section>
        <section className="op-col op-info">
          <ProductionCard production={production} />
          {/* The count of the shift is already on the production card: not twice. */}
          <ValuesCard values={(setup?.values ?? []).filter((v) => v.var.toLowerCase() !== countVar?.toLowerCase())} />
          <InputsCard inputs={setup?.inputs ?? []} />
          {setup?.camera && <CameraCard job={setup.camera} />}
          <MessagesCard programs={view.list.map((p) => p.id)} />
        </section>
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
    const { program, line, message } = view.failure;
    const where = line !== null ? t("op.band.failedAt", { program: program.name, line }) : t("op.band.failed", { program: program.name });
    const next = view.phase === "needsHome" ? t("op.band.failedHome") : view.phase === "ready" ? t("op.band.failedRun") : "";
    return (
      <div className="op-band" role="alert">
        <IconAlertTriangle size={18} aria-hidden />
        <span>
          {where} {message} <strong>{t("op.band.failedTell")}</strong> {next}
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
    case "notConnected":
      text = t("op.band.notConnected", { names: view.offline.map((d) => d.config.name).join(", ") });
      break;
    case "needsHome":
      text = t("op.band.needsHome");
      break;
    case "nothingToRun":
      text = view.missing.length > 0 && product ? t("op.band.missing", { product }) : t("op.band.nothingToRun");
      break;
  }
  return (
    <div className="op-band" role={view.phase === "fault" ? "alert" : "status"}>
      {view.phase === "fault" && <IconAlertTriangle size={18} aria-hidden />}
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
  const locked = view.phase === "running" || view.phase === "stopping" || busy;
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
        {busy || view.phase === "stopping" ? <IconLoader2 size={22} className="ws-spin" aria-hidden /> : <IconPlayerStopFilled size={22} aria-hidden />}
        {t("op.stopPrograms")}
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
      onClick={() => void call(() => api.operatorRun())}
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
      <IconPlayerStopFilled size={22} aria-hidden />
      {t("op.stopAll")}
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
  const held = cell.quarantined;
  const name = (id: string) => devices[id]?.config.name ?? id;

  const reconnect = async (id: string) => {
    setReconnecting(id);
    try {
      await api.cellRecoverDevice(id);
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
        <li className={`op-step${held.length === 0 ? " now" : ""}`}>
          {held.length === 0 ? (
            <button type="button" className="op-step-btn" onClick={() => setConfirming(true)}>
              {t("op.fix.reset")}
            </button>
          ) : (
            t("op.fix.reset")
          )}
        </li>
        <li className="op-step">{t("op.fix.home")}</li>
        <li className="op-step">{t("op.fix.run")}</li>
      </ol>
      <ResetFaultDialog open={confirming} fault={cell.fault} onClose={() => setConfirming(false)} />
    </div>
  );
}
