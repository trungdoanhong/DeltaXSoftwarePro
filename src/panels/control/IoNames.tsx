import { createContext, useContext, useState, type ReactNode } from "react";
import { IconPencil } from "@tabler/icons-react";
import { api } from "../../api";
import type { DeviceInfo, IoPoint } from "../../api/types";
import { Dialog } from "../../features/ui/Dialog";
import { useT } from "../../i18n";
import { ui } from "../../store/ui";
import { pinAddress, updateLabels, type IoBank } from "./ioBank";

export const IoNames = createContext<Record<string, string>>({});

export function Address({ name, title, children }: { name: string; title?: string; children?: ReactNode }) {
  const label = useContext(IoNames)[name];
  return <span className="ctl-io-name" title={title}>{name}{children}
    {label && <span className="arm-alias" title={label}>{label}</span>}
  </span>;
}

export function PinNames({ device, bank, disabled }: { device: DeviceInfo; bank: IoBank; disabled: boolean }) {
  const t = useT();
  const names = useContext(IoNames);
  const [edits, setEdits] = useState<Record<string, string> | null>(null);
  const [pending, setPending] = useState(false);
  const save = async () => {
    if (!edits || pending) return;
    const ioNames = updateLabels(names, edits);
    setPending(true);
    try {
      await api.updateDevice({ ...device.config, options: { ...device.config.options, ioNames } });
      setEdits(null);
    } catch (e) {
      ui.toastError(e);
    } finally {
      setPending(false);
    }
  };
  const fields = (points: IoPoint[], input: boolean) => points.map(p => {
    const name = pinAddress(p, input, bank.flange);
    return <label key={name}>
      <span className="mono">{name}</span>
      <input className="input" maxLength={40} placeholder={t("arm.label")} disabled={pending}
        value={edits?.[name] ?? names[name] ?? ""}
        onChange={e => setEdits({ ...edits, [name]: e.target.value })} />
    </label>;
  });
  return <>
    <button type="button" className="btn ghost sm" disabled={disabled} onClick={() => setEdits({})}>
      <IconPencil size={15} aria-hidden />{t("arm.pins")}
    </button>
    {edits && <Dialog open width={620} busy={pending} onClose={() => setEdits(null)}
      title={t("arm.pins") + " · " + t(bank.flange ? "control.io.flange" : "control.io.controller")}
      footer={<>
        <button className="btn" type="button" disabled={pending} onClick={() => setEdits(null)}>{t("common.cancel")}</button>
        <button className="btn primary" type="button" disabled={pending || !Object.keys(edits).length}
          onClick={() => void save()}>{t("common.save")}</button>
      </>}>
      <div className="ctl-section">
        <div className="ctl-field-note">{t("control.io.naming")}</div>
        <strong>{t("control.io.outputs")}</strong>
        <div className="arm-pin-fields">{fields(bank.digital, false)}{fields(bank.levels, false)}</div>
        <strong>{t("control.io.inputs")}</strong>
        <div className="arm-pin-fields">{fields(bank.inputs, true)}{fields(bank.analog, true)}</div>
      </div>
    </Dialog>}
  </>;
}
