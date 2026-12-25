import { useState } from "react";
import { api } from "../../api";
import { programsHoldCell } from "../../api/motionReadiness";
import { NumberField } from "../../components/NumberField";
import { useT } from "../../i18n";
import { useApp, useDevices } from "../../store/app";
import { ui } from "../../store/ui";
import { trayValue } from "../paths/tray";
import { Dialog } from "../../components/Dialog";
import { feederProject, feederRobot, feederSlots, readFeederTray, trayFields, trayRanges, validFeederTray, type FeederTray } from "./feeder";
import "./templates.css";

export function TrayFields({ value, change }: { value: FeederTray; change(v: FeederTray): void }) {
  const t = useT();
  const ok = validFeederTray(value);
  return <>
    <div className="tp-grid">
      {trayFields.map(key => {
        const [min, max] = trayRanges[key];
        const label = t("ac." + key);
        return <label className="field" key={key}>{label}
          <NumberField label={label} min={min} max={max} value={Number.isFinite(value[key]) ? value[key] : null}
            onChange={v => change({ ...value, [key]: v ?? NaN })} width="100%" />
          <small className="muted">{min} … {max}</small>
        </label>;
      })}
    </div>
    {ok ? <div className="tp-note">{t("templates.tray.places", { n: value.rows * value.columns })}</div>
      : <p role="alert" className="ws-field-error">{t("guide.range")}</p>}
  </>;
}

// The list of taught places is the only persisted tray. No program regeneration.
export function EditFeederTray() {
  const t = useT();
  const devices = useDevices();
  const feeder = useApp(s => feederProject(s.vars));
  const entry = useApp(s => s.vars.Tray);
  const path = useApp(s => s.project?.path);
  const busy = useApp(s => programsHoldCell(s.cell));
  const [draft, setDraft] = useState<FeederTray | null>(null);
  const [saving, setSaving] = useState(false);
  const tray = readFeederTray(entry?.value);
  if (!tray || !feeder || !feederRobot(devices)) return null;
  async function save(value: FeederTray) {
    const s = useApp.getState();
    if (s.project?.path !== path || s.vars.Tray !== entry || !feederProject(s.vars) || programsHoldCell(s.cell) ||
      !feederRobot(Object.values(s.devices)) || !validFeederTray(value)) return;
    setSaving(true);
    try {
      await api.setVar("Tray", trayValue(feederSlots(value)), true);
      setDraft(null);
    } catch (e) { ui.toastError(e); }
    finally { setSaving(false); }
  }
  return <>
    <button className="btn" data-task="tray" disabled={busy} onClick={() => setDraft(tray)}>
      {t("ac.tray")} {tray.rows} × {tray.columns}
    </button>
    {draft && <Dialog open title={t("guide.tray")} busy={saving} onClose={() => setDraft(null)}
      footer={<button className="btn primary" disabled={saving || busy || !validFeederTray(draft)}
        onClick={() => void save(draft)}>{t("common.save")}</button>}>
      <TrayFields value={draft} change={setDraft} />
      <p className="muted">{t("guide.replace")}</p>
    </Dialog>}
  </>;
}
