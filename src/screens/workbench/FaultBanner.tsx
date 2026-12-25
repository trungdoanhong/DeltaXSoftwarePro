// The fault banner: what happened in plain words, and exactly one next step at a time —
// first reconnect every held device, then reset the fault behind an explicit confirmation.
// Resetting is never one click.
// OWNER: ui-workspace.
import { useEffect, useId, useState } from "react";
import { IconAlertTriangle, IconLoader2, IconPlugConnected, IconSettings, IconShieldCheck } from "@tabler/icons-react";
import { api } from "../../api";
import { devicesToReconnect } from "../../api/motionReadiness";
import { toApiError } from "../../api/errors";
import type { ApiError, CellFault, DeviceId } from "../../api/types";
import { Dialog } from "../../features/ui/Dialog";
import { clockTime } from "../../features/ui/platform";
import { useT } from "../../i18n";
import { useApp } from "../../store/app";
import { ui } from "../../store/ui";
import { programName } from "./deviceText";

/** Localized text of an error code, falling back to the core's own message. */
function errorText(t: (key: string) => string, error: { code: string; message: string }): string {
  const key = `error.${error.code}`;
  const text = t(key);
  return text === key ? error.message : text;
}

export function FaultBanner() {
  const t = useT();
  const cell = useApp((s) => s.cell);
  const devices = useApp((s) => s.devices);
  const programs = useApp((s) => s.programs);
  const [reconnecting, setReconnecting] = useState<DeviceId | null>(null);
  const [failed, setFailed] = useState<Record<DeviceId, ApiError>>({});
  const [confirming, setConfirming] = useState(false);

  const recovering = cell.mode === "recovering";
  const lock = cell.interlock ?? null;
  // A project being opened is locked for a moment only: the bar would just flash.
  const locked = lock !== null && lock.reason !== "projectOpening";
  const visible = locked || cell.mode === "faulted" || (recovering && (cell.fault !== null || cell.quarantined.length > 0));

  // A new fault starts with a clean slate.
  const faultAt = cell.fault?.at ?? 0;
  useEffect(() => {
    setFailed({});
    setConfirming(false);
  }, [faultAt]);
  useEffect(() => {
    if (!visible || locked) setConfirming(false);
  }, [visible, locked]);

  if (!visible) return null;

  const fault = cell.fault;
  const nameOf = (id: DeviceId) => devices[id]?.config.name ?? id;
  const held = devicesToReconnect(cell);
  const title = t(fault ? "fault.title" : lock ? "fault.lock.title" : "fault.title");
  const facts: string[] = [];
  if (fault?.device) facts.push(t("fault.device", { name: nameOf(fault.device) }));
  if (fault?.program) {
    const meta = programs[fault.program];
    facts.push(t("fault.program", { name: meta ? programName(meta) : fault.program }));
  }
  if (fault) facts.push(t("fault.at", { time: clockTime(fault.at) }));

  const reconnect = async (id: DeviceId) => {
    setReconnecting(id);
    setFailed((f) => {
      const next = { ...f };
      delete next[id];
      return next;
    });
    try {
      if (cell.quarantined.includes(id)) await api.cellRecoverDevice(id);
      else await api.connectDevice(id);
    } catch (e) {
      setFailed((f) => ({ ...f, [id]: toApiError(e) }));
    } finally {
      setReconnecting(null);
    }
  };

  const failedIds = held.filter((id) => failed[id]);

  return (
    <section className="wb-fault" role="alert" aria-label={title}>
      <div className="wb-fault-icon" aria-hidden>
        <IconAlertTriangle size={20} />
      </div>
      <div className="wb-fault-text">
        <div className="wb-fault-title">{title}</div>
        <div className="wb-fault-what selectable">
          {lock ? t(`control.banner.${lock.reason}`) : fault ? errorText(t, fault) : t("fault.unknown")}
        </div>
        {facts.length > 0 && <div className="wb-fault-facts">{facts.join(" · ")}</div>}
        {failedIds.map((id) => (
          <div key={id} className="wb-fault-failed">
            {t("fault.reconnect.failed", { name: nameOf(id), reason: errorText(t, failed[id]) })}
          </div>
        ))}
        {failedIds.length > 0 && <div className="wb-fault-facts">{t("fault.reconnect.giveUp")}</div>}
        {!fault && lock?.message && (
          <details className="wb-fault-details">
            <summary>{t("fault.details")}</summary>
            <code className="selectable">{lock.message}</code>
          </details>
        )}
        {fault?.message && (
          <details className="wb-fault-details">
            <summary>{t("fault.details")}</summary>
            <code className="selectable">{fault.message}</code>
          </details>
        )}
      </div>
      <div className="wb-fault-next">
        {held.length > 0 ? (
          <>
            <div className="wb-fault-step">{t(cell.quarantined.length === 0 ? "fault.lock.reconnect" : held.length === 1 ? "fault.step.reconnect" : "fault.step.reconnectMany")}</div>
            <div className="wb-fault-actions">
              {held.map((id) => {
                const busy = reconnecting === id;
                return (
                  <button
                    key={id}
                    type="button"
                    className="btn wb-fault-btn"
                    disabled={reconnecting !== null || recovering}
                    onClick={() => void reconnect(id)}
                  >
                    {busy ? <IconLoader2 size={15} className="ws-spin" aria-hidden /> : <IconPlugConnected size={15} aria-hidden />}
                    {busy
                      ? t("fault.reconnecting", { name: nameOf(id) })
                      : t(failed[id] ? "fault.reconnect.again" : "fault.reconnect", { name: nameOf(id) })}
                  </button>
                );
              })}
            </div>
          </>
        ) : lock?.reason === "lineSetupUnreadable" || lock?.reason === "estopUnreadable" ? (
          <div className="wb-fault-actions">
            <button type="button" className="btn wb-fault-btn" onClick={() => ui.openSettings("line")}>
              <IconSettings size={15} aria-hidden />
              {t("fault.lock.settings")}
            </button>
          </div>
        ) : lock ? null : (
          <>
            <div className="wb-fault-step">{t("fault.step.reset")}</div>
            <div className="wb-fault-actions">
              <button type="button" className="btn wb-fault-btn" disabled={recovering} onClick={() => setConfirming(true)}>
                <IconShieldCheck size={15} aria-hidden />
                {t("fault.reset")}
              </button>
            </div>
          </>
        )}
      </div>
      <ResetFaultDialog open={confirming} fault={fault} onClose={() => setConfirming(false)} />
    </section>
  );
}

/** The confirmation: the operator states the cell is safe before anything is released. */
export function ResetFaultDialog({ open, fault, onClose }: { open: boolean; fault: CellFault | null; onClose(): void }) {
  const t = useT();
  const checkId = useId();
  const [safe, setSafe] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<ApiError | null>(null);

  useEffect(() => {
    if (open) {
      setSafe(false);
      setError(null);
    }
  }, [open]);

  const reset = async () => {
    if (!safe || busy) return;
    setBusy(true);
    setError(null);
    try {
      await api.cellResetFault(true);
      ui.toast("success", t("fault.reset.done"));
      onClose();
    } catch (e) {
      setError(toApiError(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <Dialog
      open={open}
      title={t("fault.reset.title")}
      onClose={onClose}
      strict
      busy={busy}
      width={480}
      footer={
        <>
          <button type="button" className="btn" onClick={onClose} disabled={busy}>
            {t("common.cancel")}
          </button>
          <button type="button" className="btn primary" disabled={!safe || busy} onClick={() => void reset()}>
            {t("fault.reset")}
          </button>
        </>
      }
    >
      {fault && <p className="muted">{t("fault.reset.recap", { what: errorText(t, fault), time: clockTime(fault.at) })}</p>}
      <p>{t("fault.reset.body")}</p>
      <label className="ws-check wb-fault-check" htmlFor={checkId}>
        <input id={checkId} type="checkbox" checked={safe} disabled={busy} onChange={(e) => setSafe(e.target.checked)} />
        <span>{t("fault.reset.confirm")}</span>
      </label>
      {error && (
        <div className="ws-field-error wb-fault-error" role="alert">
          {errorText(t, error)}
        </div>
      )}
    </Dialog>
  );
}
