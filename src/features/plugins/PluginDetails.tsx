import { IconAlertTriangle, IconCode, IconHandStop, IconPlugConnected, IconShieldLock } from "@tabler/icons-react";
import { manifestLevel } from "../../api/pluginTypes";
import type { PluginManifest, PluginPermission, PluginPreview } from "../../api/types";
import { useT } from "../../i18n";

export function Icon({ icon, size = 40 }: { icon?: string; size?: number }) {
  if (!icon) {
    return (
      <span className="plg-icon plg-icon-none" style={{ width: size, height: size }} aria-hidden>
        <IconPlugConnected size={size * 0.55} stroke={1.6} />
      </span>
    );
  }
  // An <img> never runs what an SVG holds.
  const src = icon.startsWith("data:") ? icon : `data:image/svg+xml;charset=utf-8,${encodeURIComponent(icon)}`;
  return <img className="plg-icon" src={src} width={size} height={size} alt="" />;
}

function permissionText(t: ReturnType<typeof useT>, permission: PluginPermission, namespace: string) {
  return t(`plugins.perm.${permission}`, { ns: namespace });
}

export function Permissions({ preview, manifest: given }: { preview?: PluginPreview; manifest?: PluginManifest }) {
  const t = useT();
  const manifest = preview?.manifest ?? given!;
  const level = manifestLevel(manifest);
  const asks = (p: PluginPermission) => manifest.permissions.includes(p);
  const isNew = (p: PluginPermission) => !!preview?.installed && preview.newPermissions.includes(p);
  return (
    <div className="plg-perms">
      <div className="label">{t("plugins.may")}</div>
      {manifest.permissions.length === 0 ? (
        <div className="small muted">{t("plugins.mayNothing")}</div>
      ) : (
        <ul>
          {manifest.permissions.map((p) => (
            <li key={p} className={p === "devices.control" || p === "helper" ? "plg-perm-strong" : undefined}>
              {permissionText(t, p, manifest.namespace)}
              {isNew(p) && <span className="chip plg-new">{t("plugins.perm.new")}</span>}
              {p === "network" && (
                <ul className="plg-addresses">
                  {(manifest.network ?? []).map((address) => (
                    <li key={address} className="mono">
                      {address}
                      {!!preview?.installed && preview.newNetwork?.includes(address) && <span className="chip plg-new">{t("plugins.perm.new")}</span>}
                    </li>
                  ))}
                </ul>
              )}
            </li>
          ))}
        </ul>
      )}
      {manifest.panel && <div className="small muted">{t("plugins.panelOffered")}</div>}
      {asks("camera.read") && asks("network") && (
        <div className="plg-warn small">
          <IconAlertTriangle size={15} stroke={1.8} aria-hidden />
          <span>{t("plugins.warn.picturesLeave")}</span>
        </div>
      )}
      {asks("devices.control") && (
        <div className="plg-warn small">
          <IconHandStop size={15} stroke={1.8} aria-hidden />
          <span>{t("plugins.warn.control")}</span>
        </div>
      )}
      {asks("helper") && (
        <div className="plg-bad small">
          <IconCode size={15} stroke={1.8} aria-hidden />
          <span>{t("plugins.warn.helper")}</span>
        </div>
      )}
      <div className="small muted plg-always">
        <IconShieldLock size={14} stroke={1.8} aria-hidden /> {t(level === "helper" ? "plugins.always.helper" : "plugins.always")}
      </div>
    </div>
  );
}
