// "+ Add device": the ways in — a port the app detected, a network address, a PLC or I/O
// module, a text device, or a simulator. Each one connects and selects the device; the
// dialog closes on success.
// OWNER: ui-workspace.
import { useCallback, useEffect, useId, useRef, useState } from "react";
import { IconAlertTriangle, IconLoader2, IconPlugConnected, IconRefresh, IconUsb } from "@tabler/icons-react";
import { api } from "../../api";
import { isDeclined } from "../../api/connectGate";
import { toApiError } from "../../api/errors";
import type { ApiError, DetectedDevice, DeviceInfo, LinkConfig, ProfileInfo } from "../../api/types";
import { Segmented } from "../../components/Segmented";
import { Dialog } from "../../components/Dialog";
import { ErrorNote } from "../../components/ErrorNote";
import { shortPort, errorText } from "../../components/format";
import { useT } from "../../i18n";
import { useApp } from "../../store/app";
import { ui } from "../../store/ui";
import { Modbus, TextDevice, type WayProps } from "./AddLineDevice";
import { hostProblem, parseTcpPort } from "./deviceForm";
import { detectedConnection } from "./detectedConnection";
import { DeviceIcon } from "../../components/DeviceIcon";
import { ModelSelect } from "../../components/ModelSelect";
import { modelPicks } from "../../components/modelPicks";

type Way = "detected" | "network" | "plc" | "text" | "simulator";

export function AddDeviceDialog({ onClose }: { onClose(): void }) {
  const t = useT();
  const [way, setWay] = useState<Way>("detected");
  /** Key of the connection attempt that is running ("" = none). One at a time. */
  const [busy, setBusy] = useState("");
  const [error, setError] = useState<{ key: string; error: ApiError } | null>(null);

  /** Run one connection attempt; on success select the device and close. */
  const connect = async (key: string, attempt: () => Promise<DeviceInfo>) => {
    if (busy) return;
    setBusy(key);
    setError(null);
    try {
      const device = await attempt();
      ui.setActiveDevice(device.config.id);
      ui.toast("success", t("device.add.done", { name: device.config.name }));
      onClose();
    } catch (e) {
      if (!isDeclined(e)) setError({ key, error: toApiError(e) });
      setBusy("");
    }
  };

  const failure = (key: string) =>
    error?.key !== key ? null : way === "detected" ? (
      <ErrorNote
        error={error.error}
        text={error.error.code === "notRecognized" ? t("device.add.unverified") : undefined}
      />
    ) : (
      <div className="ws-field-error" role="alert">
        {errorText(error.error, t)}
      </div>
    );

  return (
    <Dialog open title={t("device.add.title")} onClose={onClose} busy={busy !== ""} width={660} className="wb-add">
      <div className="wb-add-ways">
        <Segmented<Way>
          label={t("device.add.way")}
          value={way}
          options={[
            { value: "detected", label: t("device.add.detected") },
            { value: "network", label: t("device.add.network") },
            { value: "plc", label: t("device.add.plc") },
            { value: "text", label: t("device.add.text") },
            { value: "simulator", label: t("device.add.simulator") },
          ]}
          onChange={(value) => {
            if (busy) return;
            setWay(value);
            setError(null);
          }}
        />
      </div>
      {way === "detected" && <Detected busy={busy} connect={connect} failure={failure} onShow={onClose} clearError={() => setError(null)} />}
      {way === "network" && <Network busy={busy} connect={connect} failure={failure} />}
      {way === "plc" && <Modbus busy={busy} connect={connect} failure={failure} />}
      {way === "text" && <TextDevice busy={busy} connect={connect} failure={failure} />}
      {way === "simulator" && <Simulator busy={busy} connect={connect} failure={failure} />}
    </Dialog>
  );
}

// ── detected ports ──

function Detected({ busy, connect, failure, onShow, clearError }: WayProps & { onShow(): void; clearError(): void }) {
  const t = useT();
  const profiles = useApp((s) => s.profiles);
  const devices = useApp((s) => s.devices);
  const autoProbe = useApp((s) => s.settings?.safety.autoProbePorts ?? true);
  const [found, setFound] = useState<DetectedDevice[] | null>(null);
  const [scanError, setScanError] = useState<ApiError | null>(null);
  const [scanning, setScanning] = useState(false);
  /** Model chosen by hand for ports that did not identify themselves. */
  const [chosen, setChosen] = useState<Record<string, string>>({});
  const seq = useRef(0);

  const scan = useCallback(async () => {
    const mine = ++seq.current;
    // A COM number can refer to a different device after a rescan.
    setFound(null);
    setChosen({});
    setScanning(true);
    setScanError(null);
    try {
      const list = await api.scanDevices();
      if (mine === seq.current) setFound(list);
    } catch (e) {
      if (mine === seq.current) setScanError(toApiError(e));
    } finally {
      if (mine === seq.current) setScanning(false);
    }
  }, []);

  useEffect(() => {
    void scan();
    return () => {
      seq.current++;
    };
  }, [scan]);

  const profileName = (id: string | null) => profiles.find((p) => p.id === id)?.name ?? id ?? "";

  return (
    <div className="wb-add-pane">
      <div className="wb-add-head">
        <div className="wb-add-intro">{t(autoProbe ? "device.add.detected.intro" : "device.add.detected.introManual")}</div>
        <button type="button" className="btn sm" onClick={() => { clearError(); void scan(); }} disabled={scanning || busy !== ""}>
          {scanning ? <IconLoader2 size={13} className="ws-spin" aria-hidden /> : <IconRefresh size={13} aria-hidden />}
          {t("device.add.scan")}
        </button>
      </div>
      {scanError && (
        <div className="ws-note bad">
          <IconAlertTriangle size={16} aria-hidden />
          <div>{errorText(scanError, t)}</div>
        </div>
      )}
      {found === null && !scanError && (
        <div className="wb-add-empty">
          <IconLoader2 size={18} className="ws-spin" aria-hidden />
          {t("device.add.scanning")}
        </div>
      )}
      {found !== null && found.length === 0 && (
        <div className="wb-add-empty">
          <IconUsb size={22} stroke={1.5} aria-hidden />
          <div className="wb-add-empty-title">{t("device.add.none.title")}</div>
          <div>{t("device.add.none.hint")}</div>
        </div>
      )}
      {found !== null && found.length > 0 && (
        <ul className="wb-add-list">
          {found.map((item) => {
            const key = `port:${item.port.name}`;
            const bound = item.device ? devices[item.device] : undefined;
            const probe = item.probe;
            const kind = probe?.kind ?? bound?.config.kind;
            const { conflict, unmatched, detected, choices, selected } = detectedConnection(
              item, bound, profiles, chosen[item.port.name] ?? "",
            );
            const link: LinkConfig = probe?.link ?? { type: "serial", port: item.port.name, baud: selected?.baud ?? 115200 };
            const label = item.port.label && item.port.label !== item.port.name ? item.port.label : (item.port.product ?? "");
            return (
              <li key={item.port.name} className="wb-add-item">
                <span className="wb-add-item-icon" aria-hidden>
                  {kind ? <DeviceIcon kind={kind} /> : <IconUsb size={18} stroke={1.6} />}
                </span>
                <div className="wb-add-item-text">
                  <div className="wb-add-item-title">
                    <span className="mono" title={item.port.name}>
                      {shortPort(item.port.name)}
                    </span>
                    {label && <span className="wb-add-item-sub">{label}</span>}
                  </div>
                  {unmatched && probe ? (
                    <div className="wb-add-item-note is-bad">
                      {probe.identity.model || probe.profile || t(`kind.${probe.kind}`)}
                      {probe.identity.firmware ? ` · ${t("device.add.firmware", { version: probe.identity.firmware })}` : ""}
                      {" · "}{t("device.add.unmatched")}
                    </div>
                  ) : bound && conflict && probe ? (
                    <div className="wb-add-item-note is-bad">
                      {t("device.add.conflict", {
                        found: profileName(probe.profile) || t(`kind.${probe.kind}`),
                        saved: bound.config.name,
                      })}
                    </div>
                  ) : bound ? (
                    <div className="wb-add-item-note">
                      {t("device.add.inProject", { name: bound.config.name })} · {t(`connection.${bound.connection}`)}
                    </div>
                  ) : probe ? (
                    <div className={`wb-add-item-note${detected ? " is-ok" : ""}`}>
                      {detected?.name ?? t("device.add.partial", { kind: t(`kind.${probe.kind}`) })}
                      {probe.identity.firmware ? ` · ${t("device.add.firmware", { version: probe.identity.firmware })}` : ""}
                    </div>
                  ) : item.error?.code === "notRecognized" ? (
                    // Not a fault: something else (or nothing) is on this port. Said as on the start screen.
                    <div className="wb-add-item-note">{t("start.card.noAnswer")}</div>
                  ) : item.error ? (
                    <div className="wb-add-item-note is-bad">{errorText(item.error, t)}</div>
                  ) : (
                    <div className="wb-add-item-note">{t(autoProbe ? "start.card.noAnswer" : "device.add.notChecked")}</div>
                  )}
                </div>
                <div className="wb-add-item-actions">
                  {bound ? (
                    !conflict && !unmatched && (bound.connection === "disconnected" || bound.connection === "lost") ? (
                      <ConnectButton
                        busy={busy === key}
                        disabled={busy !== ""}
                        onClick={() => void connect(key, () => api.connectDevice(bound.config.id))}
                      />
                    ) : (
                      <button
                        type="button"
                        className="btn sm"
                        onClick={() => {
                          ui.setActiveDevice(bound.config.id);
                          onShow();
                        }}
                      >
                        {t("device.add.show")}
                      </button>
                    )
                  ) : unmatched ? null : detected ? (
                    <ConnectButton
                      primary
                      busy={busy === key}
                      disabled={busy !== ""}
                      onClick={() => void connect(key, () => api.quickConnect(link, detected.id))}
                    />
                  ) : (
                    <>
                      <ModelSelect
                        className="wb-add-model"
                        label={t("device.add.model")}
                        profiles={choices}
                        value={selected?.id ?? ""}
                        disabled={busy !== ""}
                        placeholder={t("device.add.model.choose")}
                        onChange={(next) => {
                          clearError();
                          setChosen((c) => ({ ...c, [item.port.name]: next }));
                        }}
                      />
                      <ConnectButton
                        busy={busy === key}
                        disabled={busy !== "" || !selected}
                        onClick={() => {
                          if (selected) void connect(key, () => api.quickConnect(link, selected.id));
                        }}
                      />
                    </>
                  )}
                </div>
                {failure(key)}
              </li>
            );
          })}
        </ul>
      )}
    </div>
  );
}

function ConnectButton({
  busy,
  disabled,
  primary,
  onClick,
}: {
  busy: boolean;
  disabled: boolean;
  primary?: boolean;
  onClick(): void;
}) {
  const t = useT();
  return (
    <button type="button" className={`btn sm${primary ? " primary" : ""}`} disabled={disabled} onClick={onClick}>
      {busy ? <IconLoader2 size={13} className="ws-spin" aria-hidden /> : <IconPlugConnected size={13} aria-hidden />}
      {t(busy ? "connection.connecting" : "common.connect")}
    </button>
  );
}

// ── network ──

function Network({ busy, connect, failure }: WayProps) {
  const t = useT();
  const ids = { host: useId(), port: useId(), model: useId() };
  const profiles = useApp((s) => s.profiles);
  const networked = profiles.filter((p) => p.tcp !== null);
  const models = networked.length > 0 ? networked : profiles;
  const [model, setModel] = useState(models[0]?.id ?? "");
  const profile = profiles.find((p) => p.id === model);
  const [host, setHost] = useState(profile?.tcp?.host ?? "");
  const [port, setPort] = useState(String(profile?.tcp?.port ?? 8844));
  const [portEdited, setPortEdited] = useState(false);
  const [touched, setTouched] = useState(false);

  const hostError = hostProblem(host);
  const portValue = parseTcpPort(port);
  const ready = hostError === null && portValue !== null;
  const key = "network";

  const submit = () => {
    setTouched(true);
    if (!ready || portValue === null) return;
    const link: LinkConfig = { type: "tcp", host: host.trim(), port: portValue };
    void connect(key, () => api.quickConnect(link, model || undefined));
  };

  return (
    <div className="wb-add-pane">
      <div className="wb-add-intro">{t("device.add.network.intro")}</div>
      <div className="wb-form">
        <div className="wb-form-row">
          <div className="field grow">
            <label htmlFor={ids.host}>{t("device.link.host")}</label>
            <input
              id={ids.host}
              className="input"
              data-autofocus
              value={host}
              placeholder="192.168.1.20"
              autoComplete="off"
              spellCheck={false}
              disabled={busy !== ""}
              onChange={(e) => setHost(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter") submit();
              }}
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
              disabled={busy !== ""}
              onChange={(e) => {
                setPort(e.target.value);
                setPortEdited(true);
              }}
              onKeyDown={(e) => {
                if (e.key === "Enter") submit();
              }}
            />
          </div>
        </div>
        <div className="field">
          <label htmlFor={ids.model}>{t("device.add.model")}</label>
          <ModelSelect
            id={ids.model}
            profiles={models}
            value={model}
            disabled={busy !== ""}
            placeholder={t("device.add.model.auto")}
            onChange={(id) => {
              const next = profiles.find((p) => p.id === id);
              setModel(id);
              // Follow the model's usual port until the operator types one.
              if (!portEdited && next?.tcp) setPort(String(next.tcp.port));
            }}
          />
        </div>
        {touched && hostError && <div className="ws-field-error">{t(hostError)}</div>}
        {(touched || port.trim() !== "") && portValue === null && <div className="ws-field-error">{t("device.error.port")}</div>}
        {failure(key)}
        <div className="wb-form-actions">
          <button type="button" className="btn primary" disabled={busy !== ""} onClick={submit}>
            {busy === key ? <IconLoader2 size={15} className="ws-spin" aria-hidden /> : <IconPlugConnected size={15} aria-hidden />}
            {t(busy === key ? "connection.connecting" : "common.connect")}
          </button>
        </div>
      </div>
    </div>
  );
}

// ── simulator ──

function Simulator({ busy, connect, failure }: WayProps) {
  const t = useT();
  const profiles = useApp((s) => s.profiles);
  const simulated = profiles.filter((p) => p.simulated);
  // One card per robot: a robot made in sizes (Delta X S) has a button per size.
  const picks = modelPicks(simulated);

  return (
    <div className="wb-add-pane">
      <div className="wb-add-intro">{t("device.add.simulator.intro")}</div>
      {simulated.length === 0 ? (
        <div className="wb-add-empty">{t("device.add.simulator.none")}</div>
      ) : (
        <ul className="wb-add-sims">
          {picks.map((pick, index) => {
            const first = simulated.find((p) => p.id === pick.key) as ProfileInfo;
            const keys = pick.sizes.map((size) => `sim:${size.id}`);
            const starting = keys.includes(busy);
            const icon = (
              <span className="wb-add-item-icon" aria-hidden>
                {starting ? <IconLoader2 size={18} className="ws-spin" /> : <DeviceIcon kind={pick.kind} />}
              </span>
            );
            const title = (
              <span className="wb-add-item-title">
                {pick.name}
                <span className="chip">{t(`kind.${pick.kind}`)}</span>
              </span>
            );
            if (pick.sizes.length === 1) {
              return (
                <li key={pick.key}>
                  <button
                    type="button"
                    className="wb-add-sim"
                    data-autofocus={index === 0 ? "" : undefined}
                    disabled={busy !== ""}
                    onClick={() => void connect(keys[0], () => api.startDemo(first.id))}
                  >
                    {icon}
                    <span className="wb-add-item-text">
                      {title}
                      <span className="wb-add-item-note">{first.description}</span>
                    </span>
                  </button>
                  {failure(keys[0])}
                </li>
              );
            }
            const mm = pick.sizes.map((size) => size.mm).join(", ");
            return (
              <li key={pick.key}>
                <div className="wb-add-sim is-sized">
                  {icon}
                  <span className="wb-add-item-text">
                    {title}
                    {/* "400 mm working diameter" of the first size, said for all of them. */}
                    <span className="wb-add-item-note">{first.description.replace(/\b\d{3,4} mm\b/, `${mm} mm`)}</span>
                    <span className="wb-add-sizes" role="group" aria-label={t("model.size.of", { name: pick.name })}>
                      {pick.sizes.map((size, i) => (
                        <button
                          key={size.id}
                          type="button"
                          className="btn sm"
                          data-autofocus={index === 0 && i === 0 ? "" : undefined}
                          disabled={busy !== ""}
                          onClick={() => void connect(`sim:${size.id}`, () => api.startDemo(size.id))}
                        >
                          {t("model.size.mm", { mm: size.mm })}
                        </button>
                      ))}
                    </span>
                  </span>
                </div>
                {keys.map((key) => (
                  <span key={key}>{failure(key)}</span>
                ))}
              </li>
            );
          })}
        </ul>
      )}
    </div>
  );
}
