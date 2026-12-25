import { useState } from "react";
import { IconActivity } from "@tabler/icons-react";
import { isQuarantined, modeBlock } from "../../api/motionReadiness";
import { api, toApiError, type DeviceInfo } from "../../api";
import { elbotDiagnostics, type ElbotDiagnostic } from "../../api/elbotDiagnostics";
import { errorText } from "../../components/format";
import { Dialog } from "../../components/Dialog";
import { useT } from "../../i18n";
import { useApp } from "../../store/app";

// A separate read must not replace, confirm, or submit a command in the editor.
export function ElbotDiagnostics({ target }: { target: DeviceInfo }) {
  const t = useT();
  const cell = useApp(s => s.cell);
  const [open, setOpen] = useState(false);
  const [code, setCode] = useState<ElbotDiagnostic>("M463");
  const [busy, setBusy] = useState(false);
  const [reply, setReply] = useState("");
  const { config, queue, state } = target;
  const robot = state.robot;
  const held = isQuarantined(target, cell);
  const offline = target.connection !== "connected";
  // Reading is allowed while there is a fault: that is when it is wanted.
  const mode = modeBlock(cell);
  const blocked = held || offline || busy || queue.pending > 0 || queue.inFlight != null ||
    (mode !== null && mode !== "fault") || robot?.moving;
  const reason = held ? t("error.quarantined") : offline ? t("error.notConnected")
    : robot?.drives?.estopPressed || robot?.drives?.motionStop ? t("console.inspect.stop")
    : robot?.drives?.fault != null ? t("error.driveFault")
    : mode === "fault" ? t("console.inspect.cell")
    : robot?.stopped ? t("console.inspect.stop") : null;

  const read = async () => {
    if (blocked) return;
    setBusy(true);
    setReply("");
    try {
      const record = await api.sendCommandWait(config.id, code);
      setReply(record.error ? errorText(record.error, t) : record.replies.join("\n"));
    } catch (error) {
      setReply(errorText(toApiError(error), t));
    } finally {
      setBusy(false);
    }
  };

  return <>
    <button type="button" className="btn sm con-inspect" data-alert={!!reason}
      title={reason ?? t("arm.health")} aria-label={t("arm.health")} onClick={() => { setReply(""); setOpen(true); }}>
      <IconActivity size={15} aria-hidden />
      <span className="con-label">{t("arm.health")}</span>
    </button>
    {open && <Dialog open width={580} title={t("arm.health") + " · " + config.name + " (" + config.id + ")"}
      onClose={() => setOpen(false)}
      footer={<button className="btn" type="button" onClick={() => setOpen(false)}>{t("common.close")}</button>}>
      <div className="con-diagnostics">
        {reason && <div role="status">{reason}</div>}
        {robot?.drives?.fault && <code className="selectable">{robot.drives.fault}</code>}
        <div>{t("console.inspect.hint")}</div>
        <div className="con-diagnostic-line">
          <select className="select" aria-label={t("console.command")} disabled={busy} value={code}
            onChange={e => { setCode(e.target.value as ElbotDiagnostic); setReply(""); }}>
            {elbotDiagnostics.map(item => <option key={item} value={item}>{item} · {t(`console.inspect.${item}`)}</option>)}
          </select>
          <button className="btn primary" type="button" disabled={blocked} onClick={() => void read()}>
            {t("arm.refresh")}
          </button>
        </div>
        {!held && !offline && reply && <pre className="selectable" role="status">{reply}</pre>}
      </div>
    </Dialog>}
  </>;
}
