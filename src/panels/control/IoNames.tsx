import { createContext, useContext, useState, type ReactNode } from "react";
import { api } from "../../api";
import type { DeviceInfo, IoPoint, RobotState } from "../../api/types";
import { useT } from "../../i18n";
import { ui } from "../../store/ui";

export const IoNames = createContext<Record<string, string>>({});

export function pinAddress(point: IoPoint, input: boolean, flange = false) {
  if (input) return (flange ? "TI" : point.analog ? "A" : "I") + point.index;
  return (point.analog ? "P" : "D") + point.index + (flange ? " T1" : "");
}

export function Address({ name, title, children }: { name: string; title?: string; children?: ReactNode }) {
  const label = useContext(IoNames)[name];
  return <span className="ctl-io-name" title={title}>{name}{children}
    {label && <span className="arm-alias" title={label}>{label}</span>}
  </span>;
}

// The map and the controls share firmware addresses. A label is project metadata
// only. The flange's D0 T1 can never change the controller's D0 label.
export function PinMap({ device, robot }: { device: DeviceInfo; robot: RobotState }) {
  const t = useT();
  const names = useContext(IoNames);
  const [selected, setSelected] = useState("");
  const [draft, setDraft] = useState("");
  const [pending, setPending] = useState(false);
  const save = async () => {
    const ioNames = { ...names };
    if (draft.trim()) ioNames[selected] = draft.trim();
    else delete ioNames[selected];
    setPending(true);
    try {
      await api.updateDevice({ ...device.config, options: { ...device.config.options, ioNames } });
      setSelected("");
    } catch (e) {
      ui.toastError(e);
    } finally {
      setPending(false);
    }
  };
  const pins = (points: IoPoint[], input: boolean, flange = false) => points.map(p => {
    const name = pinAddress(p, input, flange);
    const value = p.word16 ?? p.value;
    return <button type="button" className="btn sm" key={name} aria-pressed={selected === name}
      title={[name, names[name], value ?? "—"].filter(v => v != null).join(" · ")}
      data-known={value != null} data-on={!!value} disabled={pending}
      onClick={() => { setSelected(name); setDraft(names[name] ?? ""); }}>{name}</button>;
  });
  return <div className="arm-options">
    <strong>{t("arm.pins")}</strong>
    <div className="arm-pins">{pins(robot.outputs, false)}{pins(robot.inputs, true)}</div>
    <div className="arm-pins">{pins(robot.flangeOutputs ?? [], false, true)}{pins(robot.flangeInputs ?? [], true, true)}</div>
    {selected && <div className="ctl-line">
      <label className="label" htmlFor="arm-pin">{selected}</label>
      <input className="input" id="arm-pin" maxLength={40} placeholder={t("arm.label")} value={draft}
        onChange={e => setDraft(e.target.value)} />
      <button className="btn sm" disabled={pending} onClick={() => void save()}>{t("common.save")}</button>
    </div>}
    <span className="ctl-field-note">{t("control.io.commanded")}</span>
  </div>;
}
