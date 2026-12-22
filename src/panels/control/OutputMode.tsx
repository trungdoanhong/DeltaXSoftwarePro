// One controller bank. No mode command is ever addressed to the flange.
import { useCallback, useEffect, useRef, useState } from "react";
import { api, toApiError, type DeviceInfo, type RobotState, type elbotCalibration } from "../../api";
import { Segmented } from "../../components/Segmented";
import { useAccess } from "../../features/access/accessStore";
import { reportedOutputMode } from "../../features/elbot/confirmation";
import { useElbotConfirmation } from "../../features/elbot/ElbotReview";
import { useT } from "../../i18n";
import { ui } from "../../store/ui";

type Mode = NonNullable<RobotState["outputMode"]>;
type Remote = NonNullable<typeof elbotCalibration>;
interface Props {
  device: DeviceInfo;
  robot: RobotState;
  remote: Remote;
  reason: string | null;
  setBusy: (busy: boolean) => void;
}

export function OutputMode({ device, robot, remote, reason, setBusy }: Props) {
  const t = useT();
  const id = device.config.id;
  const engineer = useAccess(s => s.status?.role === "engineer" && !s.offline);
  const [verified, setVerified] = useState<Mode | null>(null);
  const [target, setTarget] = useState<Mode | null>(null);
  const [pending, setPending] = useState(false);
  const attempted = useRef(false);
  const active = useRef(true);
  const running = useRef(false);
  const idle = engineer && !reason && !robot.moving && !robot.stopped && !robot.drives?.fault &&
    !robot.drives?.motionStop && !robot.drives?.estopPressed &&
    !device.queue.inFlight && device.queue.pending === 0;
  const mode = verified === robot.outputMode ? verified : null;
  const close = useCallback(() => setTarget(null), []);
  const label = (m: Mode) => t(m === "pnp" ? "control.io.mode.pnp" : "control.io.mode.npn");

  useEffect(() => {
    active.current = true;
    return () => { active.current = false; setBusy(false); };
  }, [setBusy]);
  useEffect(() => {
    if (!idle || !mode || mode === target) close();
    setBusy(pending || !!target);
  }, [idle, mode, target, close, pending, setBusy]);

  const run = useCallback(async (change?: { mode: Mode; token: string }) => {
    if (running.current) return;
    running.current = true;
    setPending(true);
    setVerified(null);
    try {
      if (change) {
        const record = await remote.setOutputMode(id, change.mode, change.token);
        const expected = change.mode === "pnp" ? "M11 P1" : "M11 P2";
        if (record.device !== id || record.text !== expected || record.state !== "done" || record.error ||
            !record.replies.some(line => line.trim().toUpperCase() === "OK")) {
          ui.toast("warning", t("control.io.mode.uncertain"));
          return;
        }
      }
      const result = reportedOutputMode(id, await api.sendCommandWait(id, "M12"));
      if (!result || (change && result !== change.mode)) {
        ui.toast("warning", t(change ? "control.io.mode.uncertain" : "control.io.mode.failed"));
        return;
      }
      if (active.current) setVerified(result);
      if (change) ui.toast("success", t("control.io.mode.done", { mode: result.toUpperCase() }));
    } catch (error) {
      const problem = toApiError(error);
      if (problem.code === "confirmRequired") ui.toast("warning", t("control.io.mode.expired"));
      else ui.toast("error", t(change ? "control.io.mode.uncertain" : "control.io.mode.failed"), problem.message);
    } finally {
      running.current = false;
      if (active.current) setPending(false);
    }
  }, [id, remote, t]);

  // Read once when I/O opens on an idle connection. No polling or automatic retries.
  useEffect(() => {
    if (!idle || attempted.current) return;
    let cancelled = false;
    queueMicrotask(() => {
      if (cancelled) return;
      attempted.current = true;
      void run();
    });
    return () => { cancelled = true; };
  }, [idle, run]);

  return <>
    <div className="ctl-io-head">
      <strong>{t("control.io.mode.label")}</strong>
      <button type="button" className="btn sm" onClick={() => void run()}
        disabled={!idle || pending || !!target} title={reason ?? undefined}>{t("control.io.mode.read")}</button>
    </div>
    <div className="ctl-io-head">
      <Segmented<Mode> label={t("control.io.mode.label")} value={mode}
        options={[{ value: "pnp", label: label("pnp") }, { value: "npn", label: label("npn") }]}
        disabled={!idle || !mode || pending || !!target} title={reason ?? undefined} onChange={setTarget} />
    </div>
    <div className="ctl-field-note" role="status">
      {pending ? t("control.io.mode.busy") : mode ? t(mode === "pnp" ? "control.io.mode.source" : "control.io.mode.sink")
        : reason ?? t("control.io.mode.unknown")}
    </div>
    {idle && mode && target && mode !== target && <ModeReview
      device={device} remote={remote} from={label(mode)} to={label(target)} target={target} close={close}
      apply={token => void run({ mode: target, token })} />}
  </>;
}

function ModeReview({ device, remote, from, to, target, close, apply }: Pick<Props, "device" | "remote"> & {
  from: string; to: string; target: Mode; close: () => void; apply: (token: string) => void;
}) {
  const t = useT();
  const { id, name } = device.config;
  const begin = useCallback(() => remote.reviewOutputMode(id, target), [remote, id, target]);
  const { ready, checked, setChecked, cancel, consume } = useElbotConfirmation(begin, close, t("control.io.mode.expired"));
  const title = t("control.io.mode.title", { name, id, from, to });
  return <section className="con-home" aria-label={title}>
    <strong>{title}</strong>
    <div>{t("control.io.mode.warning")}</div>
    <label>
      <input type="checkbox" checked={checked} disabled={!ready} onChange={e => setChecked(e.target.checked)} />
      {t("control.io.mode.check")}
    </label>
    <div className="con-home-actions">
      <button className="btn" type="button" ref={cancel} onClick={close}>{t("common.cancel")}</button>
      <button className="btn danger" type="button" disabled={!ready || !checked} onClick={() => {
        const token = consume();
        if (token) apply(token);
      }}>{t("control.io.mode.apply", { mode: target.toUpperCase() })}</button>
    </div>
  </section>;
}
