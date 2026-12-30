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
  const [scan, setScan] = useState<{ key: string; rows: DetectedDevice[] } | null>(null);
  const [editing, setEditing] = useState(false);
  const id = device.config.id;
  // Port names can be reused. Hide old suggestions immediately, even before the effect runs.
  const key = JSON.stringify([id, port, silent, ports.map((p) => [p.name, p.vid, p.pid, p.serialNumber])]);
  const rows = scan?.key === key ? scan.rows : null;

  useEffect(() => {
    let current = true;
    setScan(null);
    api
      .scanDevices()
      .then((found) => current && setScan({ key, rows: found }))
      .catch(() => current && setScan({ key, rows: [] }));
    return () => {
      current = false;
    };
  }, [key]);

  const found = rows ? portSuggestions(device, rows, devices, profiles) : [];
  const nameOf = (other: string) => devices.find((d) => d.config.id === other)?.config.name ?? other;
  const what = (s: PortSuggestion) =>
    profiles.find((p) => p.id === s.profile)?.name ?? t(`kind.${device.config.kind}`);
  // What answers on the saved port instead, when the scan saw something there.
  const there = silent ? rows?.find((r) => r.port.name === port)?.probe : undefined;
  const thereName = there ? (profiles.find((p) => p.id === there.profile)?.name ?? t(`kind.${there.kind}`)) : null;
  const connecting = actions.isPending("connect");

  const use = (s: PortSuggestion) =>
    void actions.call("connect", async () => {
      await api.updateDevice({ ...device.config, link: { type: "serial", port: s.port, baud: s.baud } });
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
              {t(s.profile ? "control.port.found" : "control.port.partial", { what: what(s), port: shortPort(s.port) })}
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
