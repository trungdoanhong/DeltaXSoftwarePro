// Dialogs opened from a device's menu in the rail: rename, edit link, change model, remove.
// OWNER: ui-workspace.
import { useId, useState } from "react";
import { IconAlertTriangle, IconInfoCircle } from "@tabler/icons-react";
import { api } from "../../api";
import { toApiError } from "../../api/errors";
import type { ApiError, DeviceInfo, LinkConfig, Parity, ProfileInfo } from "../../api/types";
import { Segmented } from "../../features/ui/controls";
import { Dialog } from "../../features/ui/Dialog";
import { useT } from "../../i18n";
import { useApp, useProfile } from "../../store/app";
import { ui } from "../../store/ui";
import {
  asModel,
  BAUD_RATES,
  deviceNameProblem,
  hostProblem,
  MAX_DEVICE_NAME,
  modelChoices,
  parseTcpPort,
  parseUnit,
} from "./deviceForm";

function errorText(t: (key: string) => string, error: ApiError): string {
  const key = `error.${error.code}`;
  const text = t(key);
  return text === key ? error.message : text;
}

// ── rename ──

export function RenameDeviceDialog({ device, onClose }: { device: DeviceInfo; onClose(): void }) {
  const t = useT();
  const inputId = useId();
  const devices = useApp((s) => s.devices);
  const others = Object.values(devices)
    .filter((d) => d.config.id !== device.config.id)
    .map((d) => d.config.name);
  const [name, setName] = useState(device.config.name);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<ApiError | null>(null);
  const problem = deviceNameProblem(name, others);
  const unchanged = name.trim() === device.config.name;

  const save = async () => {
    if (busy || problem) return;
    if (unchanged) {
      onClose();
      return;
    }
    setBusy(true);
    setError(null);
    try {
      await api.updateDevice({ ...device.config, name: name.trim() });
      onClose();
    } catch (e) {
      setError(toApiError(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <Dialog
      open
      title={t("device.rename.title")}
      onClose={onClose}
      busy={busy}
      width={400}
      footer={
        <>
          <button type="button" className="btn" onClick={onClose} disabled={busy}>
            {t("common.cancel")}
          </button>
          <button type="button" className="btn primary" onClick={() => void save()} disabled={busy || problem !== null}>
            {t("common.rename")}
          </button>
        </>
      }
    >
      <div className="field">
        <label htmlFor={inputId}>{t("device.name")}</label>
        <input
          id={inputId}
          className="input"
          value={name}
          maxLength={MAX_DEVICE_NAME + 10}
          autoComplete="off"
          spellCheck={false}
          onChange={(e) => {
            setName(e.target.value);
            setError(null);
          }}
          onFocus={(e) => e.target.select()}
          onKeyDown={(e) => {
            if (e.key === "Enter") void save();
          }}
        />
        {problem && name.trim() !== "" && <div className="ws-field-error">{t(problem, { max: MAX_DEVICE_NAME })}</div>}
        {error && (
          <div className="ws-field-error" role="alert">
            {errorText(t, error)}
          </div>
        )}
      </div>
      <div className="ws-hint">{t("device.rename.hint", { id: device.config.id })}</div>
    </Dialog>
  );
}

// ── edit link ──

type LinkType = "serial" | "tcp";

export function EditLinkDialog({ device, onClose }: { device: DeviceInfo; onClose(): void }) {
  const t = useT();
  const ids = { port: useId(), baud: useId(), host: useId(), tcpPort: useId(), unit: useId(), parity: useId() };
  const ports = useApp((s) => s.ports);
  const profile = useProfile(device.config.profile);
  const link = device.config.link;
  const simulated = link.type === "simulated";
  const live = device.connection !== "disconnected";

  // A PLC or I/O module speaks Modbus on the same two kinds of connection.
  const modbus = device.config.kind === "io";
  const overTcp = link.type === "tcp" || link.type === "modbusTcp";
  const overSerial = link.type === "serial" || link.type === "modbusRtu";
  const [type, setType] = useState<LinkType>(overTcp ? "tcp" : "serial");
  const [port, setPort] = useState(overSerial ? link.port : (ports[0]?.name ?? ""));
  const [baud, setBaud] = useState(overSerial ? link.baud : (profile?.baud ?? 115200));
  const [host, setHost] = useState(overTcp ? link.host : (profile?.tcp?.host ?? ""));
  const [tcpPort, setTcpPort] = useState(String(overTcp ? link.port : modbus ? 502 : (profile?.tcp?.port ?? 8844)));
  const [unit, setUnit] = useState(String(link.type === "modbusTcp" || link.type === "modbusRtu" ? link.unit : 1));
  const [parity, setParity] = useState<Parity>(link.type === "modbusRtu" ? link.parity : "none");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<ApiError | null>(null);

  const hostError = type === "tcp" ? hostProblem(host) : null;
  const tcpPortValue = parseTcpPort(tcpPort);
  const unitValue = parseUnit(unit);
  const addressOk = type === "serial" ? port !== "" : hostError === null && tcpPortValue !== null;
  let next: LinkConfig | null = null;
  if (addressOk && modbus && unitValue !== null) {
    next =
      type === "serial"
        ? { type: "modbusRtu", port, baud, parity, unit: unitValue }
        : { type: "modbusTcp", host: host.trim(), port: tcpPortValue ?? 502, unit: unitValue };
  } else if (addressOk && !modbus) {
    next = type === "serial" ? { type: "serial", port, baud } : { type: "tcp", host: host.trim(), port: tcpPortValue ?? 0 };
  }
  const unchanged = next !== null && JSON.stringify(next) === JSON.stringify(link);
  const bauds = BAUD_RATES.includes(baud) ? BAUD_RATES : [...BAUD_RATES, baud].sort((a, b) => a - b);
  const portKnown = ports.some((p) => p.name === port);

  const save = async () => {
    if (busy || !next) return;
    if (unchanged) {
      onClose();
      return;
    }
    setBusy(true);
    setError(null);
    try {
      // The core refuses to rewire a live device: close the session first, as announced.
      if (live) await api.disconnectDevice(device.config.id);
      await api.updateDevice({ ...device.config, link: next });
      ui.toast("success", t("device.link.saved", { name: device.config.name }));
      onClose();
    } catch (e) {
      setError(toApiError(e));
    } finally {
      setBusy(false);
    }
  };

  if (simulated) {
    return (
      <Dialog
        open
        title={t("device.link.title", { name: device.config.name })}
        onClose={onClose}
        width={420}
        footer={
          <button type="button" className="btn" onClick={onClose}>
            {t("common.close")}
          </button>
        }
      >
        <div className="ws-note">
          <IconInfoCircle size={16} aria-hidden />
          <div>{t("device.link.simulated")}</div>
        </div>
      </Dialog>
    );
  }

  return (
    <Dialog
      open
      title={t("device.link.title", { name: device.config.name })}
      onClose={onClose}
      busy={busy}
      width={440}
      footer={
        <>
          <button type="button" className="btn" onClick={onClose} disabled={busy}>
            {t("common.cancel")}
          </button>
          <button type="button" className="btn primary" onClick={() => void save()} disabled={busy || !next}>
            {t(live && !unchanged ? "device.link.saveLive" : "common.save")}
          </button>
        </>
      }
    >
      <div className="wb-form">
        <Segmented<LinkType>
          label={t("device.link.type")}
          value={type}
          options={[
            { value: "serial", label: t(modbus ? "device.modbus.rtu" : "device.link.serial") },
            { value: "tcp", label: t(modbus ? "device.modbus.tcp" : "device.link.tcp") },
          ]}
          onChange={(value) => {
            setType(value);
            setError(null);
          }}
        />
        {type === "serial" ? (
          <div className="wb-form-row">
            <div className="field grow">
              <label htmlFor={ids.port}>{t("device.link.port")}</label>
              <select id={ids.port} className="select" value={port} onChange={(e) => setPort(e.target.value)}>
                {!port && <option value="">{t("device.link.port.none")}</option>}
                {port && !portKnown && <option value={port}>{t("device.link.port.missing", { port })}</option>}
                {ports.map((p) => (
                  <option key={p.name} value={p.name}>
                    {p.label && p.label !== p.name ? `${p.name} — ${p.label}` : p.name}
                  </option>
                ))}
              </select>
            </div>
            <div className="field">
              <label htmlFor={ids.baud}>{t("device.link.baud")}</label>
              <select id={ids.baud} className="select" value={String(baud)} onChange={(e) => setBaud(Number(e.target.value))}>
                {bauds.map((b) => (
                  <option key={b} value={String(b)}>
                    {b}
                  </option>
                ))}
              </select>
            </div>
          </div>
        ) : (
          <div className="wb-form-row">
            <div className="field grow">
              <label htmlFor={ids.host}>{t("device.link.host")}</label>
              <input
                id={ids.host}
                className="input"
                value={host}
                placeholder="192.168.1.20"
                autoComplete="off"
                spellCheck={false}
                onChange={(e) => setHost(e.target.value)}
              />
            </div>
            <div className="field wb-field-port">
              <label htmlFor={ids.tcpPort}>{t("device.link.tcpPort")}</label>
              <input
                id={ids.tcpPort}
                className="input"
                inputMode="numeric"
                value={tcpPort}
                autoComplete="off"
                onChange={(e) => setTcpPort(e.target.value)}
              />
            </div>
          </div>
        )}
        {modbus && (
          <div className="wb-form-row">
            <div className="field wb-field-port">
              <label htmlFor={ids.unit}>{t("device.modbus.unit")}</label>
              <input
                id={ids.unit}
                className="input"
                inputMode="numeric"
                value={unit}
                autoComplete="off"
                onChange={(e) => setUnit(e.target.value)}
              />
            </div>
            {type === "serial" && (
              <div className="field">
                <label htmlFor={ids.parity}>{t("device.modbus.parity")}</label>
                <select id={ids.parity} className="select" value={parity} onChange={(e) => setParity(e.target.value as Parity)}>
                  {(["none", "even", "odd"] as Parity[]).map((p) => (
                    <option key={p} value={p}>
                      {t(`device.modbus.parity.${p}`)}
                    </option>
                  ))}
                </select>
              </div>
            )}
          </div>
        )}
        {modbus && unit.trim() !== "" && unitValue === null && <div className="ws-field-error">{t("device.error.unit")}</div>}
        {type === "tcp" && host.trim() !== "" && hostError && <div className="ws-field-error">{t(hostError)}</div>}
        {type === "tcp" && tcpPort.trim() !== "" && tcpPortValue === null && (
          <div className="ws-field-error">{t("device.error.port")}</div>
        )}
        {live && !unchanged && (
          <div className="ws-note warn">
            <IconAlertTriangle size={16} aria-hidden />
            <div>{t("device.link.liveNote")}</div>
          </div>
        )}
        {error && (
          <div className="ws-field-error" role="alert">
            {errorText(t, error)}
          </div>
        )}
      </div>
    </Dialog>
  );
}

// ── change model ──

export function ChangeModelDialog({ device, onClose }: { device: DeviceInfo; onClose(): void }) {
  const t = useT();
  const selectId = useId();
  const profiles = useApp((s) => s.profiles);
  const current = useProfile(device.config.profile);
  const usedBy = useApp((s) => Object.values(s.programs).filter((p) => p.defaultDevice === device.config.id).length);
  const [chosen, setChosen] = useState(device.config.profile);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<ApiError | null>(null);
  const live = device.connection !== "disconnected";
  const choices = modelChoices(profiles, device.config);
  const next = choices.find((p) => p.id === chosen);
  const changed = next !== undefined && chosen !== device.config.profile;
  const currentName = current?.name ?? device.config.profile;

  // Grouped by kind, in the order the profiles come.
  const groups: { kind: ProfileInfo["kind"]; items: ProfileInfo[] }[] = [];
  for (const p of choices) {
    const group = groups.find((g) => g.kind === p.kind);
    if (group) group.items.push(p);
    else groups.push({ kind: p.kind, items: [p] });
  }

  const save = async () => {
    if (busy || !next || !changed) return;
    setBusy(true);
    setError(null);
    try {
      // The core changes the model of a disconnected device only.
      if (live) await api.disconnectDevice(device.config.id);
      await api.updateDevice(asModel(device.config, current, next));
      // The old name says which device changed, even when the name follows the model.
      const name = device.config.name;
      if (live) {
        try {
          await api.connectDevice(device.config.id);
        } catch (e) {
          // The model is changed either way: the dialog has nothing left to do. Often the
          // port answers as another model again, and the toast says so.
          ui.toast("warning", t("device.model.savedOffline", { name, model: next.name }), errorText(t, toApiError(e)));
          onClose();
          return;
        }
      }
      ui.toast("success", t("device.model.saved", { name, model: next.name }));
      onClose();
    } catch (e) {
      setError(toApiError(e));
    } finally {
      setBusy(false);
    }
  };

  if (device.config.link.type === "simulated") {
    return (
      <Dialog
        open
        title={t("device.model.title", { name: device.config.name })}
        onClose={onClose}
        width={420}
        footer={
          <button type="button" className="btn" onClick={onClose}>
            {t("common.close")}
          </button>
        }
      >
        <div className="ws-note">
          <IconInfoCircle size={16} aria-hidden />
          <div>{t("device.model.simulated", { model: currentName })}</div>
        </div>
      </Dialog>
    );
  }

  return (
    <Dialog
      open
      title={t("device.model.title", { name: device.config.name })}
      onClose={onClose}
      busy={busy}
      width={460}
      footer={
        <>
          <button type="button" className="btn" onClick={onClose} disabled={busy}>
            {t("common.cancel")}
          </button>
          <button type="button" className="btn primary" onClick={() => void save()} disabled={busy || !changed}>
            {t(live ? "device.model.saveLive" : "device.model.save")}
          </button>
        </>
      }
    >
      <div className="wb-form">
        <div className="field">
          <label htmlFor={selectId}>{t("device.model.label")}</label>
          <select
            id={selectId}
            className="select"
            data-autofocus
            value={chosen}
            onChange={(e) => {
              setChosen(e.target.value);
              setError(null);
            }}
          >
            {!current && <option value={device.config.profile}>{t("device.model.current", { model: currentName })}</option>}
            {groups.map((group) => (
              <optgroup key={group.kind} label={t(`kind.${group.kind}`)}>
                {group.items.map((p) => (
                  <option key={p.id} value={p.id}>
                    {p.id === device.config.profile ? t("device.model.current", { model: p.name }) : p.name}
                  </option>
                ))}
              </optgroup>
            ))}
          </select>
        </div>
        <div className="ws-hint">{t("device.model.hint", { id: device.config.id })}</div>
        {changed && next.kind !== device.config.kind && <p>{t("device.model.kind", { kind: t(`kind.${next.kind}`) })}</p>}
        {changed && (
          <div className="ws-note">
            <IconInfoCircle size={16} aria-hidden />
            <div>{t("device.model.reset", { model: currentName })}</div>
          </div>
        )}
        {changed && usedBy > 0 && <p className="muted">{t("device.model.programs", { n: usedBy })}</p>}
        {changed && live && (
          <div className="ws-note warn">
            <IconAlertTriangle size={16} aria-hidden />
            <div>{t("device.model.liveNote")}</div>
          </div>
        )}
        {error && (
          <div className="ws-field-error" role="alert">
            {errorText(t, error)}
          </div>
        )}
      </div>
    </Dialog>
  );
}

// ── remove ──

export function RemoveDeviceDialog({ device, onClose }: { device: DeviceInfo; onClose(): void }) {
  const t = useT();
  const [busy, setBusy] = useState(false);
  const usedBy = useApp((s) => Object.values(s.programs).filter((p) => p.defaultDevice === device.config.id).length);

  const remove = async () => {
    if (busy) return;
    setBusy(true);
    try {
      await api.removeDevice(device.config.id);
      onClose();
    } catch (e) {
      ui.toastError(e);
      setBusy(false);
    }
  };

  return (
    <Dialog
      open
      title={t("device.remove.title", { name: device.config.name })}
      onClose={onClose}
      strict
      busy={busy}
      width={420}
      footer={
        <>
          <button type="button" className="btn" data-autofocus onClick={onClose} disabled={busy}>
            {t("common.cancel")}
          </button>
          <button type="button" className="btn danger" onClick={() => void remove()} disabled={busy}>
            {t("device.remove.yes")}
          </button>
        </>
      }
    >
      <p>{t(device.connection === "disconnected" ? "device.remove.body" : "device.remove.bodyLive")}</p>
      {usedBy > 0 && <p className="muted">{t("device.remove.programs", { n: usedBy })}</p>}
    </Dialog>
  );
}
