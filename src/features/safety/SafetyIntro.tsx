// The safety checklist shown once, before the first connection to a real device (never for
// a simulator). The operator confirms what to check and may opt in to the speed limit
// while learning (unticked unless it is already on). Installed as the connect gate of the API layer.
// OWNER: ui-workspace.
import { IconAlertTriangle, IconHandStop, IconKeyboard, IconRuler2, IconShieldCheck } from "@tabler/icons-react";
import { useEffect, useState } from "react";
import { create } from "zustand";
import { api } from "../../api";
import { setConnectGate, type ConnectTarget } from "../../api/connectGate";
import { useT } from "../../i18n";
import { useApp } from "../../store/app";
import { useAccess } from "../access/accessStore";
import { patchSettings } from "../settings/settingsStore";
import { Dialog } from "../../components/Dialog";
import { LIMITS } from "../settings/limits";
import { checkNumber, problemText } from "../../components/format";
import "./SafetyIntro.css";

interface IntroState {
  pending: ((go: boolean) => void) | null;
}

const useIntro = create<IntroState>(() => ({ pending: null }));

/** A connection to something that can move for real. */
async function isReal(target: ConnectTarget): Promise<boolean> {
  if ("project" in target) {
    // Asked of the core: a project just opened may not be in the store yet.
    const devices = await api.listDevices();
    return devices.some((d) => d.config.autoConnect && d.config.link.type !== "simulated");
  }
  if ("link" in target) return target.link.type !== "simulated";
  const device = useApp.getState().devices[target.device];
  return device ? device.config.link.type !== "simulated" : true;
}

/** Ask once; resolves false when the operator cancels. */
async function gate(target: ConnectTarget): Promise<boolean> {
  const settings = useApp.getState().settings;
  if (!settings || settings.safetyIntroDone) return true;
  // An operator's screen cannot save the answer: whoever set the cell up gave it.
  if ("project" in target && useAccess.getState().status?.role === "operator") return true;
  if (!(await isReal(target))) return true;
  return new Promise((resolve) => {
    useIntro.getState().pending?.(false);
    useIntro.setState({ pending: resolve });
  });
}

setConnectGate(gate);

export function SafetyIntro() {
  const t = useT();
  const pending = useIntro((s) => s.pending);
  const safety = useApp((s) => s.settings?.safety);
  const [limit, setLimit] = useState(false);
  const [speedText, setSpeedText] = useState("50");

  useEffect(() => {
    if (!pending || !safety) return;
    // Opt-in: the box shows what the settings say (off on a new installation).
    setLimit(safety.limitSpeed);
    setSpeedText(String(safety.speedLimit));
  }, [pending, safety]);

  const checked = checkNumber(speedText, LIMITS.feed);
  const speedProblem = limit && !checked.ok ? problemText(t, checked) : null;

  const finish = (go: boolean) => {
    const resolve = useIntro.getState().pending;
    useIntro.setState({ pending: null });
    if (!go) {
      resolve?.(false);
      return;
    }
    void patchSettings((s) => ({
      ...s,
      safetyIntroDone: true,
      safety: { ...s.safety, limitSpeed: limit, speedLimit: limit && checked.ok ? checked.value : s.safety.speedLimit },
    })).then((saved) => resolve?.(saved));
  };

  const items = [
    { icon: <IconRuler2 size={18} aria-hidden />, key: "safety.intro.clear" },
    { icon: <IconHandStop size={18} aria-hidden />, key: "safety.intro.estop" },
    { icon: <IconKeyboard size={18} aria-hidden />, key: "safety.intro.stop" },
    { icon: <IconAlertTriangle size={18} aria-hidden />, key: "safety.intro.home" },
  ];

  return (
    <Dialog
      open={pending != null}
      title={t("safety.intro.title")}
      onClose={() => finish(false)}
      strict
      width={520}
      footer={
        <>
          <button type="button" className="btn" onClick={() => finish(false)}>
            {t("common.cancel")}
          </button>
          <button type="button" className="btn primary" data-autofocus disabled={speedProblem != null} onClick={() => finish(true)}>
            <IconShieldCheck size={16} aria-hidden />
            {t("safety.intro.confirm")}
          </button>
        </>
      }
    >
      <div className="sfi">
        <p className="sfi-lead">{t("safety.intro.lead")}</p>
        <ul className="sfi-list">
          {items.map((item) => (
            <li key={item.key}>
              {item.icon}
              <span>{t(item.key)}</span>
            </li>
          ))}
        </ul>
        <label className="sfi-limit">
          <input type="checkbox" checked={limit} onChange={(e) => setLimit(e.target.checked)} />
          <span>{t("safety.intro.limit")}</span>
          <input
            className="input sfi-speed"
            value={speedText}
            disabled={!limit}
            inputMode="decimal"
            aria-label={t("settings.safety.speedLimit")}
            aria-invalid={speedProblem != null}
            title={speedProblem ?? undefined}
            onChange={(e) => setSpeedText(e.target.value)}
          />
          <span className="sfi-unit">mm/s</span>
        </label>
        <p className="sfi-foot">{t("safety.intro.later")}</p>
      </div>
    </Dialog>
  );
}
