// The browser reviews one Elbot connection before a single Home write or drive reset. OWNER: ui-core.
import { useEffect, useRef, useState } from "react";
import { toApiError, type DeviceId, type elbotCalibration } from "../../api";
import { stopEverything } from "../../features/stop/stop";
import { useT } from "../../i18n";
import { driveResetConfirmed } from "./logView";
import { ui } from "../../store/ui";

interface Props {
  device: DeviceId;
  name: string;
  fault: string | null;
  faultLabel: string | null;
  calibration: NonNullable<typeof elbotCalibration>;
  close: () => void;
  saving: (busy: "home" | "drive" | null) => void;
}

export function ElbotReview({ device, name, fault, faultLabel, calibration, close, saving }: Props) {
  const t = useT();
  const reset = fault !== null;
  const label = t(reset ? "console.drive.confirm" : "console.elbot.save");
  const expired = t(reset ? "console.drive.expired" : "console.elbot.expired");
  const uncertain = t(reset ? "console.drive.uncertain" : "console.elbot.uncertain");
  const nonce = useRef<string | null>(null);
  const [ready, setReady] = useState(false);
  const [checked, setChecked] = useState(false);
  const cancel = useRef<HTMLButtonElement>(null);

  useEffect(() => {
    let active = true;
    const dismiss = () => {
      active = false;
      nonce.current = null;
      close();
    };
    const escape = (event: KeyboardEvent) => {
      if (event.key !== "Escape" || event.repeat) return;
      event.preventDefault();
      dismiss();
      void stopEverything();
    };
    // A backgrounded console must not offer a stale confirmation on return.
    window.addEventListener("keydown", escape, true);
    window.addEventListener("blur", dismiss);
    document.addEventListener("visibilitychange", dismiss);
    cancel.current?.focus();
    const timer = window.setTimeout(() => {
      dismiss();
      ui.toast("warning", expired);
    }, 30_000);
    // Do not start a second review when Strict Mode replays the effect.
    queueMicrotask(async () => {
      if (!active) return;
      try {
        const token = reset ? await calibration.reviewDrive(device, fault) : await calibration.review(device);
        if (!active) return;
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
  }, [calibration, device, close, expired, fault, reset]);

  const save = async () => {
    const token = nonce.current;
    if (!checked || !token) return;
    nonce.current = null;
    close();
    saving(reset ? "drive" : "home");
    try {
      const record = reset ? await calibration.resetDrive(device, token) : await calibration.save(device, token);
      const acknowledged = reset
        ? driveResetConfirmed(device, record)
        : record.device === device && record.state === "done" && record.text === "M209" &&
          record.replies.some((line) => line.trim().toUpperCase() === "OK");
      if (acknowledged) ui.toast("success", t(reset ? "console.drive.done" : "console.elbot.saved"));
      else ui.toast("warning", uncertain);
    } catch (error) {
      const problem = toApiError(error);
      if (problem.code === "confirmRequired") ui.toast("warning", expired);
      else ui.toast("error", uncertain, problem.message);
    } finally {
      saving(null);
    }
  };

  return (
    <section className="con-home" aria-label={label}>
      <strong>{t(reset ? "console.drive.title" : "console.elbot.title", { name, id: device })}</strong>
      {reset ? <code>{faultLabel}</code> : null}
      <div>{t(reset ? "console.drive.warning" : "confirm.homeReference")}</div>
      <label>
        <input type="checkbox" checked={checked} disabled={!ready} onChange={(e) => setChecked(e.target.checked)} />
        {t(reset ? "console.drive.check" : "console.elbot.check")}
      </label>
      <div className="con-home-actions">
        <button className="btn" type="button" ref={cancel} onClick={close}>{t("common.cancel")}</button>
        <button className="btn danger" type="button" disabled={!ready || !checked} onClick={save}>
          {label}
        </button>
      </div>
    </section>
  );
}
