// The browser reviews one Elbot connection before a single Home write. OWNER: ui-core.
import { useEffect, useRef, useState } from "react";
import { toApiError, type DeviceId, type elbotCalibration } from "../../api";
import { stopEverything } from "../../features/stop/stop";
import { useT } from "../../i18n";
import { ui } from "../../store/ui";

interface Props {
  device: DeviceId;
  name: string;
  calibration: NonNullable<typeof elbotCalibration>;
  close: () => void;
  saving: (busy: boolean) => void;
}

export function ElbotHomeReview({ device, name, calibration, close, saving }: Props) {
  const t = useT();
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
      ui.toast("warning", t("console.elbot.expired"));
    }, 30_000);
    // Do not start a second review when Strict Mode replays the effect.
    queueMicrotask(async () => {
      if (!active) return;
      try {
        const token = await calibration.review(device);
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
  }, [calibration, device, close, t]);

  const save = async () => {
    const token = nonce.current;
    if (!checked || !token) return;
    nonce.current = null;
    close();
    saving(true);
    try {
      const record = await calibration.save(device, token);
      if (record.device === device && record.text === "M209" && record.state === "done" &&
          record.replies.some((line) => line.trim().toUpperCase() === "OK")) {
        ui.toast("success", t("console.elbot.saved"));
      } else {
        ui.toast("warning", t("console.elbot.uncertain"));
      }
    } catch (error) {
      const problem = toApiError(error);
      if (problem.code === "confirmRequired") ui.toast("warning", t("console.elbot.expired"));
      else ui.toast("error", t("console.elbot.uncertain"), problem.message);
    } finally {
      saving(false);
    }
  };

  return (
    <section className="con-home" aria-label={t("console.elbot.save")}>
      <strong>{t("console.elbot.title", { name, id: device })}</strong>
      <div>{t("confirm.homeReference")}</div>
      <label>
        <input type="checkbox" checked={checked} disabled={!ready} onChange={(e) => setChecked(e.target.checked)} />
        {t("console.elbot.check")}
      </label>
      <div className="con-home-actions">
        <button className="btn" type="button" ref={cancel} onClick={close}>{t("common.cancel")}</button>
        <button className="btn danger" type="button" disabled={!ready || !checked} onClick={save}>
          {t("console.elbot.save")}
        </button>
      </div>
    </section>
  );
}
