// The Plugins panel: the plugins of this computer (install from a file, turn on and off,
// remove, open), and, opened for one plugin, that plugin's page.
// OWNER: ui-plugins.

import { useEffect, useState } from "react";
import { IconAlertTriangle, IconPackageImport, IconPlugConnected, IconShieldLock } from "@tabler/icons-react";
import { create } from "zustand";
import { api } from "../../api";
import { isRemoteDoor } from "../../api/remote";
import { PLUGIN_FILE_EXTENSION, type PluginInfo, type PluginPermission, type PluginPreview } from "../../api/types";
import { useT } from "../../i18n";
import { useApp } from "../../store/app";
import { ui } from "../../store/ui";
import { openPanel, type PanelProps } from "../../workspace/panels";
import { Dialog } from "../ui/Dialog";
import { localText } from "./bridge";
import { PluginFrame } from "./PluginFrame";
import "./plugins.css";

interface PluginsState {
  list: PluginInfo[] | null;
  failed: string | null;
}

const usePlugins = create<PluginsState>(() => ({ list: null, failed: null }));

async function refresh() {
  try {
    usePlugins.setState({ list: await api.pluginList(), failed: null });
  } catch (e) {
    usePlugins.setState({ failed: typeof (e as Error)?.message === "string" ? (e as Error).message : String(e) });
  }
}

/** Open the page of a plugin in a tab of its own. */
export function openPlugin(plugin: PluginInfo, lang: string) {
  openPanel("plugins", { plugin: plugin.manifest.id, title: localText(plugin.manifest.name, lang) }, plugin.manifest.id);
}

function Icon({ icon, size = 40 }: { icon?: string; size?: number }) {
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

function size(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(0)} KB`;
  return `${(bytes / 1024 / 1024).toFixed(1)} MB`;
}

function Permissions({ preview, plugin }: { preview?: PluginPreview; plugin?: PluginInfo }) {
  const t = useT();
  const manifest = preview?.manifest ?? plugin!.manifest;
  return (
    <div className="plg-perms">
      <div className="label">{t("plugins.may")}</div>
      {manifest.permissions.length === 0 ? (
        <div className="small muted">{t("plugins.mayNothing")}</div>
      ) : (
        <ul>
          {manifest.permissions.map((p) => (
            <li key={p}>
              {permissionText(t, p, manifest.namespace)}
              {preview?.installed && preview.newPermissions.includes(p) && <span className="chip plg-new">{t("plugins.perm.new")}</span>}
            </li>
          ))}
        </ul>
      )}
      <div className="small muted plg-always">
        <IconShieldLock size={14} stroke={1.8} aria-hidden /> {t("plugins.always")}
      </div>
    </div>
  );
}

function InstallDialog({ path, preview, onClose }: { path: string; preview: PluginPreview; onClose(): void }) {
  const t = useT();
  const lang = useApp((s) => s.settings?.language ?? "en");
  const [busy, setBusy] = useState(false);
  const m = preview.manifest;
  const name = localText(m.name, lang);
  const install = async () => {
    setBusy(true);
    try {
      const info = await api.pluginInstall(path);
      await refresh();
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
          <button className="btn primary" onClick={() => void install()} disabled={busy} data-autofocus>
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
        <div className="plg-warn small">
          <IconAlertTriangle size={15} stroke={1.8} aria-hidden />
          <span>{t("plugins.preview.unreviewed")}</span>
        </div>
        <div className="small faint mono plg-hash">
          {t("plugins.preview.size", { size: size(preview.size) })} · {t("plugins.preview.hash", { hash: preview.sha256.slice(0, 16) })}
        </div>
      </div>
    </Dialog>
  );
}

function RemoveDialog({ plugin, onClose }: { plugin: PluginInfo; onClose(): void }) {
  const t = useT();
  const lang = useApp((s) => s.settings?.language ?? "en");
  const [busy, setBusy] = useState(false);
  const name = localText(plugin.manifest.name, lang);
  const remove = async () => {
    setBusy(true);
    try {
      await api.pluginUninstall(plugin.manifest.id);
      await refresh();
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

function PluginCard({ plugin, onRemove }: { plugin: PluginInfo; onRemove(): void }) {
  const t = useT();
  const lang = useApp((s) => s.settings?.language ?? "en");
  const m = plugin.manifest;
  const name = localText(m.name, lang);
  const toggle = async () => {
    try {
      const next = await api.pluginSetEnabled(m.id, !plugin.enabled);
      await refresh();
      ui.toast("info", t(next.enabled ? "plugins.turnedOn" : "plugins.turnedOff", { name }));
    } catch (e) {
      ui.toastError(e);
    }
  };
  return (
    <div className={`card plg-card${plugin.enabled ? "" : " plg-off"}`}>
      <div className="row plg-head">
        <Icon icon={plugin.icon} />
        <div className="col grow plg-title">
          <strong className="plg-name">{name}</strong>
          <span className="small muted">
            {t("plugins.version", { version: m.version })} · {t("plugins.by", { author: m.author })}
          </span>
        </div>
        <label className="plg-switch small">
          <input type="checkbox" checked={plugin.enabled} onChange={() => void toggle()} />
          {plugin.enabled ? t("plugins.on") : t("plugins.off")}
        </label>
      </div>
      <p className="plg-desc">{localText(m.description, lang)}</p>
      <Permissions plugin={plugin} />
      <div className="row plg-foot">
        <span className="chip plg-source">{t("plugins.source.file")}</span>
        <span className="grow" />
        <button className="btn" onClick={onRemove}>
          {t("plugins.remove")}
        </button>
        <button className="btn primary" disabled={!plugin.enabled} onClick={() => openPlugin(plugin, lang)}>
          {t("plugins.open")}
        </button>
      </div>
    </div>
  );
}

function Manager() {
  const t = useT();
  const { list, failed } = usePlugins();
  const [installing, setInstalling] = useState<{ path: string; preview: PluginPreview } | null>(null);
  const [removing, setRemoving] = useState<PluginInfo | null>(null);

  useEffect(() => {
    void refresh();
  }, []);

  const pick = async () => {
    try {
      const [path] = await api.pickFiles({ title: t("plugins.pick"), extensions: [PLUGIN_FILE_EXTENSION] });
      if (!path) return;
      setInstalling({ path, preview: await api.pluginInspect(path) });
    } catch (e) {
      ui.toastError(e);
    }
  };

  return (
    <div className="plg scroll">
      <div className="plg-top row">
        <p className="small muted grow plg-lead">{t("plugins.lead")}</p>
        <button className="btn primary" onClick={() => void pick()}>
          <IconPackageImport size={16} stroke={1.8} aria-hidden /> {t("plugins.install")}
        </button>
      </div>
      {failed && <div className="plg-frame-note muted">{failed}</div>}
      {list && list.length === 0 && (
        <div className="plg-empty">
          <IconPlugConnected size={32} stroke={1.4} aria-hidden />
          <div>{t("plugins.empty")}</div>
          <div className="small muted">{t("plugins.empty.hint")}</div>
        </div>
      )}
      <div className="plg-list">
        {list?.map((p) => <PluginCard key={p.manifest.id} plugin={p} onRemove={() => setRemoving(p)} />)}
      </div>
      {installing && <InstallDialog path={installing.path} preview={installing.preview} onClose={() => setInstalling(null)} />}
      {removing && <RemoveDialog plugin={removing} onClose={() => setRemoving(null)} />}
    </div>
  );
}

function PluginPage({ id }: { id: string }) {
  const t = useT();
  const { list } = usePlugins();
  useEffect(() => {
    if (!list) void refresh();
  }, [list]);
  if (!list) return <div className="plg-frame-note muted">{t("plugins.frame.loading")}</div>;
  const plugin = list.find((p) => p.manifest.id === id);
  const note = !plugin ? t("plugins.frame.missing") : !plugin.enabled ? t("plugins.frame.off") : null;
  if (note || !plugin) {
    return (
      <div className="plg-frame-note">
        <p className="muted">{note}</p>
        <button className="btn" onClick={() => openPanel("plugins")}>
          {t("plugins.frame.manage")}
        </button>
      </div>
    );
  }
  return <PluginFrame plugin={plugin} />;
}

export function PluginsPanel({ params }: PanelProps) {
  const t = useT();
  if (isRemoteDoor) return <div className="plg-frame-note muted">{t("plugins.remoteOnly")}</div>;
  const id = typeof params?.plugin === "string" ? params.plugin : null;
  return id ? <PluginPage id={id} /> : <Manager />;
}
