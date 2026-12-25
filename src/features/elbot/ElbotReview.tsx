// Review one Elbot connection before a single Home write or drive reset. OWNER: ui-core.
import { useCallback, useEffect, useRef, useState } from "react";
import { api, elbotCalibration, toApiError, type DeviceId } from "../../api";
import { useT } from "../../i18n";
import { stopEverything } from "../stop/stop";
import { Dialog } from "../../components/Dialog";
import { driveResetConfirmed, homeConfirmed } from "./confirmation";
import { ui } from "../../store/ui";
import "./ElbotReview.css";

interface Props {
  device: DeviceId;
  name: string;
  fault: string | null;
  faultLabel: string | null;
  close: () => void;
  onSaved?: () => void;
  saving: (busy: "home" | "drive" | null) => void;
}

export function ElbotReview({ device, name, fault, faultLabel, close, saving, onSaved }: Props) {
  const t = useT();
  const reset = fault !== null;
  const label = t(reset ? "console.drive.confirm" : "console.elbot.save");
  const expired = t(reset ? "console.drive.expired" : "console.elbot.expired");
  const uncertain = t(reset ? "console.drive.uncertain" : "console.elbot.uncertain");
  const begin = useCallback(async () =>
    reset ? elbotCalibration?.reviewDrive(device, fault) : api.reviewElbotHome(device),
  [device, fault, reset]);
  const { ready, checked, setChecked, cancel, consume } = useElbotConfirmation(begin, close, expired, reset);

  const save = async () => {
    const token = consume();
    if (!token) return;
    saving(reset ? "drive" : "home");
    try {
      const record = reset ? await elbotCalibration?.resetDrive(device, token) : await api.saveElbotHome(device, token);
      if (!record) return ui.toast("warning", uncertain);
      const acknowledged = reset
        ? driveResetConfirmed(device, record)
        : homeConfirmed(device, record);
      if (acknowledged) {
        if (!reset) onSaved?.();
        ui.toast("success", t(reset ? "console.drive.done" : "console.elbot.saved"));
      } else ui.toast("warning", uncertain);
    } catch (error) {
      const problem = toApiError(error);
      if (problem.code === "confirmRequired") ui.toast("warning", expired);
      else ui.toast("error", uncertain, problem.message);
    } finally {
      saving(null);
    }
  };

  const content = (
    <>
      <strong>{t(reset ? "console.drive.title" : "console.elbot.title", { name, id: device })}</strong>
      {reset ? <code>{faultLabel}</code> : null}
      <div>{t(reset ? "console.drive.warning" : "confirm.homeReference")}</div>
      <label>
        <input type="checkbox" checked={checked} disabled={!ready} onChange={(e) => setChecked(e.target.checked)} />
        {t(reset ? "console.drive.check" : "console.elbot.check")}
      </label>
    </>
  );
  const actions = (
    <>
      <button className="btn" type="button" ref={cancel} data-autofocus={reset || undefined} onClick={close}>
        {t("common.cancel")}
      </button>
      <button className="btn danger" type="button" disabled={!ready || !checked} onClick={save}>
        {label}
      </button>
    </>
  );
  if (reset) {
    return (
      <Dialog
        open strict width={580} className="elbot-drive-review" title={label}
        onClose={close} onStop={() => { close(); void stopEverything(); }} footer={actions}
      >
        {content}
      </Dialog>
    );
  }
  return (
    <section className="con-home" aria-label={label}>
      {content}
      <div className="con-home-actions">{actions}</div>
    </section>
  );
}

/** One review per visible, focused panel. Consume before the first await. */
export function useElbotConfirmation(begin: () => Promise<string | undefined>, close: () => void, expired: string, inDialog = false) {
  const nonce = useRef<string | null>(null);
  const [ready, setReady] = useState(false);
  const [checked, setChecked] = useState(false);
  const cancel = useRef<HTMLButtonElement>(null);

  useEffect(() => {
    let active = true;
    setReady(false);
    setChecked(false);
    const dismiss = () => {
      active = false;
      nonce.current = null;
      close();
    };
    const escape = (event: KeyboardEvent) => {
      if (event.key !== "Escape" || event.repeat) return;
      dismiss();
    };
    // Dialog handles Escape and initial focus for modal reviews.
    if (!inDialog) {
      window.addEventListener("keydown", escape, true);
      cancel.current?.focus();
    }
    // A backgrounded review must not offer a stale confirmation on return.
    window.addEventListener("blur", dismiss);
    document.addEventListener("visibilitychange", dismiss);
    const timer = window.setTimeout(() => {
      dismiss();
      ui.toast("warning", expired);
    }, 30_000);
    // Do not start a second review when Strict Mode replays the effect.
    queueMicrotask(async () => {
      if (!active) return;
      try {
        const token = await begin();
        if (!active) return;
        if (!token) return dismiss();
        nonce.current = token;
        setReady(true);
      } catch (error) {
        if (!active) return;
        dismiss();
        ui.toastError(error);
      }
    });
    return () => {
      active = false;
      nonce.current = null;
      clearTimeout(timer);
      window.removeEventListener("keydown", escape, true);
      window.removeEventListener("blur", dismiss);
      document.removeEventListener("visibilitychange", dismiss);
    };
  }, [begin, close, expired, inDialog]);

  const consume = () => {
    if (!checked || !nonce.current) return null;
    const token = nonce.current;
    nonce.current = null;
    close();
    return token;
  };
  return { ready, checked, setChecked, cancel, consume };
}
