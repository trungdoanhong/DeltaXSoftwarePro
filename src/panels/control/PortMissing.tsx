// The not-connected banner of a device whose saved serial port is not plugged in, or where
// it did not answer (another device is on that port: USB sockets swapped): says which port,
// looks for the device on the other ports (handshake only, as the start screen does), and
// offers the port it answers on. One click saves that port and connects.
// OWNER: ui-core.
import { useEffect, useState } from "react";
import { api } from "../../api";
import type { DetectedDevice, DeviceInfo } from "../../api/types";
import { Spinner } from "../../components/Spinner";
import { shortPort } from "../../components/format";
import { useT } from "../../i18n";
import { EditLinkDialog } from "../../screens/workbench/DeviceDialogs";
import { useApp, useDevices } from "../../store/app";
import { portSuggestions, type PortSuggestion } from "./portSearch";
import type { DeviceActions } from "./useDeviceActions";

export function PortMissing({
  device,
  port,
  actions,
  silent = false,
}: {
  device: DeviceInfo;
  port: string;
  actions: DeviceActions;
  /** The port is plugged in but the device did not answer there. */
  silent?: boolean;
}) {
  const t = useT();
  const ports = useApp((s) => s.ports);
  const profiles = useApp((s) => s.profiles);
  const devices = useDevices();
  const [rows, setRows] = useState<DetectedDevice[] | null>(null);
  const [editing, setEditing] = useState(false);
  const id = device.config.id;
  // Look again when a port comes or goes (the device was plugged in somewhere).
  const portNames = ports.map((p) => p.name).join("\n");

  useEffect(() => {
    let current = true;
    setRows(null);
    api
      .scanDevices()
      .then((found) => current && setRows(found))
      .catch(() => current && setRows([]));
    return () => {
      current = false;
    };
  }, [id, port, portNames, silent]);

  const found = rows ? portSuggestions(device, rows, devices) : [];
  const nameOf = (other: string) => devices.find((d) => d.config.id === other)?.config.name ?? other;
  const what = (s: PortSuggestion) =>
    profiles.find((p) => p.id === (s.profile ?? device.config.profile))?.name ?? t(`kind.${device.config.kind}`);
  const baud = device.config.link.type === "serial" ? device.config.link.baud : 115200;
  // What answers on the saved port instead, when the scan saw something there.
  const there = silent ? rows?.find((r) => r.port.name === port)?.probe : undefined;
  const thereName = there ? (profiles.find((p) => p.id === there.profile)?.name ?? t(`kind.${there.kind}`)) : null;
  const connecting = actions.isPending("connect");

  const use = (s: PortSuggestion) =>
    void actions.call("connect", async () => {
      await api.updateDevice({ ...device.config, link: { type: "serial", port: s.port, baud } });
      await api.connectDevice(id);
    });

  return (
    <div className="ctl-banner" data-tone="warn" role="status">
      <div className="ctl-banner-text">
        <strong>{t(silent ? "control.port.silent" : "control.port.missing", { port: shortPort(port) })}</strong>
        {thereName ? (
          <span className="ctl-banner-detail">{t("control.port.silentOther", { what: thereName, port: shortPort(port) })}</span>
        ) : null}
        {rows === null ? (
          <span className="ctl-banner-detail">{t("control.port.searching")}</span>
        ) : found.length > 0 ? (
          found.map((s) => (
            <span key={s.port} className="ctl-banner-detail selectable">
              {t("control.port.found", { what: what(s), port: shortPort(s.port) })}
              {s.sharedWith ? ` ${t("control.port.shared", { name: nameOf(s.sharedWith) })}` : ""}
            </span>
          ))
        ) : (
          <span className="ctl-banner-detail selectable">
            {t("control.port.none")}{" "}
            {ports.length > 0
              ? t("control.port.list", { ports: ports.map((p) => shortPort(p.name)).join(", ") })
              : t("device.link.port.none")}
          </span>
        )}
      </div>
      <div className="ctl-banner-actions">
        {rows === null || connecting ? <Spinner /> : null}
        {found.map((s) => (
          <button key={s.port} type="button" className="btn sm primary" disabled={connecting} onClick={() => use(s)}>
            {t("control.port.use", { port: shortPort(s.port) })}
          </button>
        ))}
        <button type="button" className="btn sm" disabled={connecting} onClick={() => setEditing(true)}>
          {t("control.port.change")}
        </button>
      </div>
      {editing && <EditLinkDialog device={device} onClose={() => setEditing(false)} />}
    </div>
  );
}
