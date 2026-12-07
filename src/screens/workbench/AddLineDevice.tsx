// "+ Add device" for what stands beside the robot on a line: a PLC or I/O module that
// speaks Modbus (TCP or RTU), and a device that sends lines of text (barcode reader, scale).
// OWNER: ui-workspace.
import { useEffect, useId, useState, type ReactNode } from "react";
import { IconLoader2, IconPlugConnected } from "@tabler/icons-react";
import { api } from "../../api";
import type { DeviceInfo, LinkConfig, Parity, PortInfo } from "../../api/types";
import { Segmented } from "../../features/ui/controls";
import { useT } from "../../i18n";
import { useApp } from "../../store/app";
import { BAUD_RATES, hostProblem, parseTcpPort, parseUnit } from "./deviceForm";

export interface WayProps {
  busy: string;
  connect(key: string, attempt: () => Promise<DeviceInfo>): Promise<void>;
  failure(key: string): ReactNode;
}

type Transport = "tcp" | "serial";

/** The ports of this computer, listed again when the pane opens. */
function usePorts(): PortInfo[] {
  const ports = useApp((s) => s.ports);
  useEffect(() => {
    let alive = true;
    api.listPorts().then(
      (list) => alive && useApp.setState({ ports: list }),
      () => {},
    );
    return () => {
      alive = false;
    };
  }, []);
  return ports;
}

function PortSelect({ id, ports, value, disabled, onChange }: { id: string; ports: PortInfo[]; value: string; disabled: boolean; onChange(port: string): void }) {
  const t = useT();
  return (
    <select id={id} className="select" value={value} disabled={disabled} onChange={(e) => onChange(e.target.value)}>
      {ports.length === 0 && <option value="">{t("device.link.port.none")}</option>}
      {ports.map((p) => (
        <option key={p.name} value={p.name}>
          {p.label && p.label !== p.name ? `${p.name} — ${p.label}` : p.name}
        </option>
      ))}
    </select>
  );
}

function BaudSelect({ id, value, disabled, onChange }: { id: string; value: number; disabled: boolean; onChange(baud: number): void }) {
  return (
    <select id={id} className="select" value={String(value)} disabled={disabled} onChange={(e) => onChange(Number(e.target.value))}>
      {BAUD_RATES.map((b) => (
        <option key={b} value={String(b)}>
          {b}
        </option>
      ))}
    </select>
  );
}

function ConnectRow({ busy, me, onClick }: { busy: string; me: string; onClick(): void }) {
  const t = useT();
  return (
    <div className="wb-form-actions">
      <button type="button" className="btn primary" disabled={busy !== ""} onClick={onClick}>
        {busy === me ? <IconLoader2 size={15} className="ws-spin" aria-hidden /> : <IconPlugConnected size={15} aria-hidden />}
        {t(busy === me ? "connection.connecting" : "common.connect")}
      </button>
    </div>
  );
}

// ── PLC or I/O module (Modbus) ──

export function Modbus({ busy, connect, failure }: WayProps) {
  const t = useT();
  const ids = { host: useId(), port: useId(), unit: useId(), serial: useId(), baud: useId(), parity: useId() };
  const ports = usePorts();
  const [transport, setTransport] = useState<Transport>("tcp");
  const [host, setHost] = useState("");
  const [port, setPort] = useState("502");
  const [unit, setUnit] = useState("1");
  const [serial, setSerial] = useState("");
  const [baud, setBaud] = useState(9600);
  const [parity, setParity] = useState<Parity>("none");
  const [touched, setTouched] = useState(false);
  const off = busy !== "";
  const key = "modbus";

  const serialPort = serial || ports[0]?.name || "";
  const hostError = hostProblem(host);
  const portValue = parseTcpPort(port);
  const unitValue = parseUnit(unit);
  const link: LinkConfig | null =
    unitValue === null
      ? null
      : transport === "tcp"
        ? hostError === null && portValue !== null
          ? { type: "modbusTcp", host: host.trim(), port: portValue, unit: unitValue }
          : null
        : serialPort
          ? { type: "modbusRtu", port: serialPort, baud, parity, unit: unitValue }
          : null;

  const submit = () => {
    setTouched(true);
    if (link) void connect(key, () => api.quickConnect(link, "modbus-io"));
  };
  const onEnter = (e: { key: string }) => {
    if (e.key === "Enter") submit();
  };

  const unitField = (
    <div className="field wb-field-port">
      <label htmlFor={ids.unit}>{t("device.modbus.unit")}</label>
      <input
        id={ids.unit}
        className="input"
        inputMode="numeric"
        value={unit}
        autoComplete="off"
        disabled={off}
        onChange={(e) => setUnit(e.target.value)}
        onKeyDown={onEnter}
      />
    </div>
  );

  return (
    <div className="wb-add-pane">
      <div className="wb-add-intro">{t("device.add.plc.intro")}</div>
      <div className="wb-form">
        <Segmented<Transport>
          label={t("device.link.type")}
          value={transport}
          options={[
            { value: "tcp", label: t("device.modbus.tcp") },
            { value: "serial", label: t("device.modbus.rtu") },
          ]}
          onChange={(value) => {
            if (!off) setTransport(value);
          }}
        />
        {transport === "tcp" ? (
          <div className="wb-form-row">
            <div className="field grow">
              <label htmlFor={ids.host}>{t("device.link.host")}</label>
              <input
                id={ids.host}
                className="input"
                data-autofocus
                value={host}
                placeholder="192.168.1.10"
                autoComplete="off"
                spellCheck={false}
                disabled={off}
                onChange={(e) => setHost(e.target.value)}
                onKeyDown={onEnter}
              />
            </div>
            <div className="field wb-field-port">
              <label htmlFor={ids.port}>{t("device.link.tcpPort")}</label>
              <input
                id={ids.port}
                className="input"
                inputMode="numeric"
                value={port}
                autoComplete="off"
                disabled={off}
                onChange={(e) => setPort(e.target.value)}
                onKeyDown={onEnter}
              />
            </div>
            {unitField}
          </div>
        ) : (
          <>
            <div className="wb-form-row">
              <div className="field grow">
                <label htmlFor={ids.serial}>{t("device.link.port")}</label>
                <PortSelect id={ids.serial} ports={ports} value={serialPort} disabled={off} onChange={setSerial} />
              </div>
              {unitField}
            </div>
            <div className="wb-form-row">
              <div className="field">
                <label htmlFor={ids.baud}>{t("device.link.baud")}</label>
                <BaudSelect id={ids.baud} value={baud} disabled={off} onChange={setBaud} />
              </div>
              <div className="field">
                <label htmlFor={ids.parity}>{t("device.modbus.parity")}</label>
                <select id={ids.parity} className="select" value={parity} disabled={off} onChange={(e) => setParity(e.target.value as Parity)}>
                  {(["none", "even", "odd"] as Parity[]).map((p) => (
                    <option key={p} value={p}>
                      {t(`device.modbus.parity.${p}`)}
                    </option>
                  ))}
                </select>
              </div>
            </div>
          </>
        )}
        <div className="ws-hint">{t("device.modbus.unit.hint")}</div>
        {touched && transport === "tcp" && hostError && <div className="ws-field-error">{t(hostError)}</div>}
        {transport === "tcp" && (touched || port.trim() !== "") && portValue === null && (
          <div className="ws-field-error">{t("device.error.port")}</div>
        )}
        {(touched || unit.trim() !== "") && unitValue === null && <div className="ws-field-error">{t("device.error.unit")}</div>}
        {touched && transport === "serial" && !serialPort && <div className="ws-field-error">{t("device.error.noPort")}</div>}
        {failure(key)}
        <ConnectRow busy={busy} me={key} onClick={submit} />
      </div>
    </div>
  );
}

// ── text device (barcode reader, scale…) ──

export function TextDevice({ busy, connect, failure }: WayProps) {
  const t = useT();
  const ids = { host: useId(), port: useId(), serial: useId(), baud: useId() };
  const ports = usePorts();
  const [transport, setTransport] = useState<Transport>("serial");
  const [host, setHost] = useState("");
  const [port, setPort] = useState("");
  const [serial, setSerial] = useState("");
  const [baud, setBaud] = useState(9600);
  const [touched, setTouched] = useState(false);
  const off = busy !== "";
  const key = "text";

  const serialPort = serial || ports[0]?.name || "";
  const hostError = hostProblem(host);
  const portValue = parseTcpPort(port);
  const link: LinkConfig | null =
    transport === "tcp"
      ? hostError === null && portValue !== null
        ? { type: "tcp", host: host.trim(), port: portValue }
        : null
      : serialPort
        ? { type: "serial", port: serialPort, baud }
        : null;

  const submit = () => {
    setTouched(true);
    if (link) void connect(key, () => api.quickConnect(link, "generic"));
  };
  const onEnter = (e: { key: string }) => {
    if (e.key === "Enter") submit();
  };

  return (
    <div className="wb-add-pane">
      <div className="wb-add-intro">{t("device.add.text.intro")}</div>
      <div className="wb-form">
        <Segmented<Transport>
          label={t("device.link.type")}
          value={transport}
          options={[
            { value: "serial", label: t("device.link.serial") },
            { value: "tcp", label: t("device.link.tcp") },
          ]}
          onChange={(value) => {
            if (!off) setTransport(value);
          }}
        />
        {transport === "serial" ? (
          <div className="wb-form-row">
            <div className="field grow">
              <label htmlFor={ids.serial}>{t("device.link.port")}</label>
              <PortSelect id={ids.serial} ports={ports} value={serialPort} disabled={off} onChange={setSerial} />
            </div>
            <div className="field">
              <label htmlFor={ids.baud}>{t("device.link.baud")}</label>
              <BaudSelect id={ids.baud} value={baud} disabled={off} onChange={setBaud} />
            </div>
          </div>
        ) : (
          <div className="wb-form-row">
            <div className="field grow">
              <label htmlFor={ids.host}>{t("device.link.host")}</label>
              <input
                id={ids.host}
                className="input"
                data-autofocus
                value={host}
                placeholder="192.168.1.30"
                autoComplete="off"
                spellCheck={false}
                disabled={off}
                onChange={(e) => setHost(e.target.value)}
                onKeyDown={onEnter}
              />
            </div>
            <div className="field wb-field-port">
              <label htmlFor={ids.port}>{t("device.link.tcpPort")}</label>
              <input
                id={ids.port}
                className="input"
                inputMode="numeric"
                value={port}
                placeholder="9004"
                autoComplete="off"
                disabled={off}
                onChange={(e) => setPort(e.target.value)}
                onKeyDown={onEnter}
              />
            </div>
          </div>
        )}
        <div className="ws-hint">{t("device.add.text.hint")}</div>
        {touched && transport === "tcp" && hostError && <div className="ws-field-error">{t(hostError)}</div>}
        {transport === "tcp" && (touched || port.trim() !== "") && portValue === null && (
          <div className="ws-field-error">{t("device.error.port")}</div>
        )}
        {touched && transport === "serial" && !serialPort && <div className="ws-field-error">{t("device.error.noPort")}</div>}
        {failure(key)}
        <ConnectRow busy={busy} me={key} onClick={submit} />
      </div>
    </div>
  );
}
