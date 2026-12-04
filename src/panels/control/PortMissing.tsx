// The not-connected banner of a device whose saved serial port is not plugged in: says which
// port is missing, looks for the device on the other ports (handshake only, as the start
// screen does), and offers the port it answers on. One click saves that port and connects.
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

export function PortMissing({ device, port, actions }: { device: DeviceInfo; port: string; actions: DeviceActions }) {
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
  }, [id, port, portNames]);

  const found = rows ? portSuggestions(device, rows, devices) : [];
  const nameOf = (other: string) => devices.find((d) => d.config.id === other)?.config.name ?? other;
  const what = (s: PortSuggestion) =>
    profiles.find((p) => p.id === (s.profile ?? device.config.profile))?.name ?? t(`kind.${device.config.kind}`);
  const baud = device.config.link.type === "serial" ? device.config.link.baud : 115200;
  const connecting = actions.isPending("connect");

  const use = (s: PortSuggestion) =>
    void actions.call("connect", async () => {
      await api.updateDevice({ ...device.config, link: { type: "serial", port: s.port, baud } });
      await api.connectDevice(id);
    });

  return (
    <div className="ctl-banner" data-tone="warn" role="status">
      <div className="ctl-banner-text">
        <strong>{t("control.port.missing", { port: shortPort(port) })}</strong>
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
