import { useState } from "react";
import { IconAlertTriangle, IconCode, IconRosetteDiscountCheck } from "@tabler/icons-react";
import type { PluginInfo, PluginPreview } from "../../api/types";
import { Dialog } from "../../components/Dialog";
import { openPlugin, refreshPlugins } from "./catalog";
import { Icon, Permissions } from "./PluginDetails";
import { api } from "../../api";
import { useT } from "../../i18n";
import { useApp } from "../../store/app";
import { ui } from "../../store/ui";
import { localText } from "./bridge";

function size(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(0)} KB`;
  return `${(bytes / 1024 / 1024).toFixed(1)} MB`;
}

/** Where a plugin to install comes from: a file, or the store. */
export type InstallFrom = { path: string } | { store: string };

export function InstallDialog({ from, preview, onClose }: { from: InstallFrom; preview: PluginPreview; onClose(): void }) {
  const t = useT();
  const lang = useApp((s) => s.settings?.language ?? "en");
  const [busy, setBusy] = useState(false);
  const m = preview.manifest;
  const name = localText(m.name, lang);
  const install = async () => {
    setBusy(true);
    try {
      const info = "store" in from ? await api.pluginStoreInstall(from.store) : await api.pluginInstall(from.path);
      await refreshPlugins();
      ui.toast("success", t("plugins.installed", { name, version: info.manifest.version }));
      onClose();
      if (info.enabled) openPlugin(info, lang);
    } catch (e) {
      ui.toastError(e);
    } finally {
      setBusy(false);
    }
  };
  return (
    <Dialog
      open
      strict
      busy={busy}
      title={t("plugins.preview.title")}
      onClose={onClose}
      width={520}
      footer={
        <>
          <button className="btn" onClick={onClose} disabled={busy}>
            {t("common.cancel")}
          </button>
          <button className="btn primary" onClick={() => void install()} disabled={busy || !!preview.needsDeveloperMode} data-autofocus>
            {t("plugins.preview.install")}
          </button>
        </>
      }
    >
      <div className="plg-preview">
        <div className="row plg-head">
          <Icon icon={preview.icon} size={48} />
          <div className="col grow">
            <strong className="plg-name">{name}</strong>
            <span className="small muted">
              {t("plugins.version", { version: m.version })} · {t("plugins.by", { author: m.author })}
            </span>
          </div>
        </div>
        <p className="plg-desc">{localText(m.description, lang)}</p>
        {preview.installed && (
          <p className="small muted">
            {preview.installed === m.version ? t("plugins.preview.same") : t("plugins.preview.upgrade", { version: preview.installed })}
          </p>
        )}
        <Permissions preview={preview} />
        {preview.needsDeveloperMode && (
          <div className="plg-bad small">
            <IconCode size={15} stroke={1.8} aria-hidden />
            <span>{t("plugins.preview.needsDeveloper")}</span>
          </div>
        )}
        {preview.tier ? (
          <div className="plg-ok small">
            <IconRosetteDiscountCheck size={15} stroke={1.8} aria-hidden />
            <span>{t(`plugins.preview.${preview.tier}`)}</span>
          </div>
        ) : (
          <div className="plg-warn small">
            <IconAlertTriangle size={15} stroke={1.8} aria-hidden />
            <span>{t("plugins.preview.unreviewed")}</span>
          </div>
        )}
        {/* For whoever checks a file by hand; folded away from everyone else. */}
        <details className="small faint plg-hash">
          <summary>{t("plugins.preview.details")}</summary>
          <div className="mono">
            {t("plugins.preview.size", { size: size(preview.size) })}
            {preview.helperSize ? ` · ${t("plugins.preview.helperSize", { size: size(preview.helperSize) })}` : ""}
          </div>
          <div className="mono">{t("plugins.preview.hash", { hash: preview.sha256.slice(0, 16) })}</div>
        </details>
      </div>
    </Dialog>
  );
}

export function RemoveDialog({ plugin, onClose }: { plugin: PluginInfo; onClose(): void }) {
  const t = useT();
  const lang = useApp((s) => s.settings?.language ?? "en");
  const [busy, setBusy] = useState(false);
  const name = localText(plugin.manifest.name, lang);
  const remove = async () => {
    setBusy(true);
    try {
      await api.pluginUninstall(plugin.manifest.id);
      await refreshPlugins();
      ui.toast("info", t("plugins.removed", { name }));
      onClose();
    } catch (e) {
      ui.toastError(e);
    } finally {
      setBusy(false);
    }
  };
  return (
    <Dialog
      open
      strict
      busy={busy}
      title={t("plugins.removeTitle", { name })}
      onClose={onClose}
      footer={
        <>
          <button className="btn" onClick={onClose} disabled={busy} data-autofocus>
            {t("common.cancel")}
          </button>
          <button className="btn danger" onClick={() => void remove()} disabled={busy}>
            {t("plugins.remove")}
          </button>
        </>
      }
    >
      <p>{t("plugins.removeBody")}</p>
    </Dialog>
  );
}
