// The Plugins panel: the plugins of this computer (install from a file, turn on and off,
// remove, open), the plugin store (install and update reviewed plugins), and, opened for one
// plugin, that plugin's page.
// OWNER: ui-plugins.

import { useEffect, useMemo, useState } from "react";
import {
  IconAlertTriangle,
  IconBan,
  IconCode,
  IconExternalLink,
  IconHandStop,
  IconPackageImport,
  IconPlugConnected,
  IconRefresh,
  IconRosetteDiscountCheck,
  IconShieldLock,
} from "@tabler/icons-react";
import { create } from "zustand";
import { api } from "../../api";
import { isRemoteDoor } from "../../api/remote";
import { manifestLevel } from "../../api/pluginTypes";
import {
  PLUGIN_FILE_EXTENSION,
  type PluginInfo,
  type PluginManifest,
  type PluginPermission,
  type PluginPreview,
  type PluginStoreView,
  type StorePlugin,
} from "../../api/types";
import { Segmented } from "../../components/Segmented";
import { useT } from "../../i18n";
import { useApp } from "../../store/app";
import { onCoreEvent } from "../../store/events";
import { ui } from "../../store/ui";
import { openPanel, type PanelProps } from "../../workspace/panels";
import { Dialog } from "../ui/Dialog";
import { localText } from "./bridge";
import { previews } from "./remotePreview";
import { useAccess } from "../access/accessStore";
import { PluginFrame } from "./PluginFrame";
import "./plugins.css";

interface PluginsState {
  list: PluginInfo[] | null;
  failed: string | null;
}

const usePlugins = create<PluginsState>(() => ({ list: null, failed: null }));

function message(e: unknown): string {
  return typeof (e as Error)?.message === "string" ? (e as Error).message : String(e);
}

export async function refreshPlugins() {
  return refresh();
}

async function refresh() {
  try {
    usePlugins.setState({ list: await api.pluginList(), failed: null });
  } catch (e) {
    usePlugins.setState({ failed: message(e) });
  }
}

/** Keep the installed list current: the core says when it changed (the store may withdraw one). */
function usePluginEvents() {
  useEffect(() => onCoreEvent("plugins", () => void refresh()), []);
}

/** The installed plugins, kept current while a component shows them (read once at first). */
export function useInstalledPlugins(): PluginInfo[] {
  const list = usePlugins((s) => s.list);
  usePluginEvents();
  useEffect(() => {
    if (!list && !isRemoteDoor) void refresh();
  }, [list]);
  return list ?? [];
}

/** Remote engineers only see bundled samples. Never query the remote installed list. */
export function usePanelPlugins(load = false) {
  const role = useAccess((s) => s.status?.role);
  const installed = usePlugins((s) => s.list);
  useEffect(() => {
    if (load && !isRemoteDoor && !installed) void refresh();
  }, [load, installed]);
  return useMemo(() => {
    if (isRemoteDoor) return role === "engineer" ? previews.map((p) => p.plugin) : [];
    return installed?.filter((p) => p.enabled && !p.withdrawn) ?? [];
  }, [installed, role]);
}

interface StoreState {
  view: PluginStoreView | null;
  reading: boolean;
  failed: string | null;
}

const useStore = create<StoreState>(() => ({ view: null, reading: false, failed: null }));

/** Read what the store offers; with `fresh`, the store's list is read again first. */
async function loadStore(fresh: boolean) {
  if (fresh) useStore.setState({ reading: true });
  try {
    useStore.setState({ view: await api.pluginStore(fresh), failed: null });
  } catch (e) {
    useStore.setState({ failed: message(e) });
  } finally {
    if (fresh) useStore.setState({ reading: false });
  }
}

/** Where authors learn how to get a plugin into the store. */
const AUTHOR_GUIDE = "https://github.com/trungdoanhong/DeltaXSoftwarePro/blob/main/plugins/README.md";
/** The starter kit for making a plugin, with an AI assistant or by hand. */
const STARTER_KIT = "https://github.com/trungdoanhong/DeltaXSoftwarePro/tree/main/plugins/starter";

/** Open the page of a plugin in a tab of its own. */
export function openPlugin(plugin: PluginInfo, lang: string) {
  openPanel("plugins", { plugin: plugin.manifest.id, title: localText(plugin.manifest.name, lang) }, plugin.manifest.id, plugin.manifest.panel?.place);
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

function Permissions({ preview, manifest: given }: { preview?: PluginPreview; manifest?: PluginManifest }) {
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

/** Let a plugin with `devices.control` control the cell, or not. */
function ControlSwitch({ plugin }: { plugin: PluginInfo }) {
  const t = useT();
  const lang = useApp((s) => s.settings?.language ?? "en");
  const name = localText(plugin.manifest.name, lang);
  const [busy, setBusy] = useState(false);
  const toggle = async () => {
    setBusy(true);
    try {
      const next = await api.pluginSetControl(plugin.manifest.id, !plugin.control);
      await refresh();
      ui.toast(next.control ? "warning" : "info", t(next.control ? "plugins.control.turnedOn" : "plugins.control.turnedOff", { name }));
    } catch (e) {
      ui.toastError(e);
    } finally {
      setBusy(false);
    }
  };
  return (
    <div className={`plg-control${plugin.control ? " is-on" : ""}`}>
      <label className="plg-switch small">
        <input type="checkbox" checked={!!plugin.control} disabled={busy || !plugin.enabled} onChange={() => void toggle()} />
        <strong>{t("plugins.control.switch")}</strong>
      </label>
      <div className="small muted">{t(plugin.control ? "plugins.control.onHint" : "plugins.control.offHint")}</div>
    </div>
  );
}

/** How the app runs a plugin's helper program. */
function HelperState({ plugin }: { plugin: PluginInfo }) {
  const t = useT();
  const developer = useApp((s) => s.settings?.plugins?.developerMode ?? false);
  const run = plugin.helperRun;
  const why = !plugin.enabled
    ? t("plugins.helper.off")
    : !run && plugin.source === "file" && !developer
      ? t("plugins.helper.needsDeveloper")
      : null;
  return (
    <div className="plg-helper small">
      <div className="row">
        <IconCode size={14} stroke={1.8} aria-hidden />
        <span className="mono grow plg-helper-cmd">{run?.commandLine ?? [plugin.manifest.helper?.command, ...(plugin.manifest.helper?.args ?? [])].join(" ")}</span>
        <span className={`chip plg-helper-state is-${run?.state ?? "stopped"}`}>{why ? t("plugins.helper.notRunning") : t(`plugins.helper.state.${run?.state ?? "stopped"}`)}</span>
      </div>
      {why && <div className="muted">{why}</div>}
      {run?.problem && <div className="muted">{run.problem}</div>}
      {plugin.manifest.helper?.finder && <div className="muted">{t("plugins.helper.finder")}</div>}
      {run && run.output.length > 0 && (
        <details>
          <summary className="muted">{t("plugins.helper.output")}</summary>
          <pre className="mono plg-helper-out">{run.output.slice(-20).join("\n")}</pre>
        </details>
      )}
    </div>
  );
}

/** Developer mode: plugins with a helper program may come from a file. */
function DeveloperMode() {
  const t = useT();
  const on = useApp((s) => s.settings?.plugins?.developerMode ?? false);
  const [busy, setBusy] = useState(false);
  const toggle = async () => {
    setBusy(true);
    try {
      await api.pluginSetDeveloperMode(!on);
      await refresh();
    } catch (e) {
      ui.toastError(e);
    } finally {
      setBusy(false);
    }
  };
  return (
    <div className={`card plg-developer${on ? " is-on" : ""}`}>
      <label className="plg-switch small">
        <input type="checkbox" checked={on} disabled={busy} onChange={() => void toggle()} />
        <strong>{t("plugins.developer")}</strong>
      </label>
      <div className="small muted">{t("plugins.developer.hint")}</div>
    </div>
  );
}

/** Where a plugin to install comes from: a file, or the store. */
type InstallFrom = { path: string } | { store: string };

function InstallDialog({ from, preview, onClose }: { from: InstallFrom; preview: PluginPreview; onClose(): void }) {
  const t = useT();
  const lang = useApp((s) => s.settings?.language ?? "en");
  const [busy, setBusy] = useState(false);
  const m = preview.manifest;
  const name = localText(m.name, lang);
  const install = async () => {
    setBusy(true);
    try {
      const info = "store" in from ? await api.pluginStoreInstall(from.store) : await api.pluginInstall(from.path);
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
  const withdrawn = plugin.withdrawn;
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
          <input type="checkbox" checked={plugin.enabled} disabled={!!withdrawn && !plugin.enabled} onChange={() => void toggle()} />
          {plugin.enabled ? t("plugins.on") : t("plugins.off")}
        </label>
      </div>
      {withdrawn && (
        <div className="plg-bad small">
          <IconBan size={15} stroke={1.8} aria-hidden />
          <span>
            {t("plugins.withdrawn", { reason: localText(withdrawn.reason, lang) })} {t("plugins.withdrawn.hint")}
          </span>
        </div>
      )}
      <p className="plg-desc">{localText(m.description, lang)}</p>
      <button className="btn primary" disabled={!plugin.enabled || !!withdrawn} onClick={() => openPlugin(plugin, lang)}>
        {t("plugins.open")}
      </button>
      <details className="plg-grants" open={m.permissions.some((p) => p === "devices.control" || p === "helper" || p === "network")}>
        <summary>{t("plugins.grants", { count: m.permissions.length })}</summary>
        <Permissions manifest={m} />
      </details>
      {m.permissions.includes("devices.control") && <ControlSwitch plugin={plugin} />}
      {m.helper && <HelperState plugin={plugin} />}
      <div className="row plg-foot">
        {plugin.tier ? (
          <span className="chip plg-source plg-reviewed">{t(`plugins.source.${plugin.tier}`)}</span>
        ) : (
          <span className="chip plg-source">{t("plugins.source.file")}</span>
        )}
        <span className="grow" />
        <button className="btn" onClick={onRemove}>
          {t("plugins.remove")}
        </button>
      </div>
    </div>
  );
}

function StoreCard({ plugin, onInstall }: { plugin: StorePlugin; onInstall(): void }) {
  const t = useT();
  const lang = useApp((s) => s.settings?.language ?? "en");
  const m = plugin.manifest;
  const current = plugin.installed === m.version;
  return (
    <div className="card plg-card">
      <div className="row plg-head">
        <Icon icon={plugin.icon} />
        <div className="col grow plg-title">
          <strong className="plg-name">{localText(m.name, lang)}</strong>
          <span className="small muted">
            {t("plugins.version", { version: m.version })} · {t("plugins.by", { author: m.author })}
          </span>
        </div>
        <span className={`chip plg-tier plg-tier-${plugin.tier}`}>
          <IconRosetteDiscountCheck size={14} stroke={1.8} aria-hidden /> {t(`plugins.tier.${plugin.tier}`)}
        </span>
      </div>
      <p className="plg-desc">{localText(m.description, lang)}</p>
      <Permissions manifest={m} />
      <div className="row plg-foot">
        <span className="small muted">
          {plugin.installed && !current ? t("plugins.store.otherInstalled", { version: plugin.installed }) : t("plugins.store.published", { date: plugin.published })}
        </span>
        <span className="grow" />
        {current ? (
          <button className="btn" disabled>
            {t("plugins.store.isInstalled")}
          </button>
        ) : (
          <button className="btn primary" onClick={onInstall}>
            {plugin.update ? t("plugins.store.update", { version: m.version }) : t("plugins.store.install")}
          </button>
        )}
      </div>
    </div>
  );
}

function Store({ onInstall }: { onInstall(id: string): void }) {
  const t = useT();
  const lang = useApp((s) => s.settings?.language ?? "en");
  const { view, reading, failed } = useStore();
  useEffect(() => {
    void loadStore(true);
    // Installed versions changed: show Install, Update or Installed again.
    return onCoreEvent("plugins", () => void loadStore(false));
  }, []);
  const time = (ms: number) => new Date(ms).toLocaleString(lang === "vi" ? "vi-VN" : "en-GB", { dateStyle: "medium", timeStyle: "short" });
  if (!view) return <div className="plg-frame-note muted">{failed ?? t("plugins.store.loading")}</div>;
  if (!view.configured) return <div className="plg-frame-note muted">{t("plugins.store.notSetUp")}</div>;
  return (
    <>
      <div className="small muted plg-status" aria-live="polite">
        {reading
          ? t("plugins.store.loading")
          : view.checkedAt
            ? t("plugins.store.checked", { n: view.sequence, time: time(view.checkedAt) })
            : t("plugins.store.never")}
      </div>
      {view.error && !reading && (
        <div className="plg-warn small">
          <IconAlertTriangle size={15} stroke={1.8} aria-hidden />
          <span>
            {t("plugins.store.error", { error: view.error })}
            {view.checkedAt ? ` ${t("plugins.store.kept", { time: time(view.checkedAt) })}` : ""}
          </span>
        </div>
      )}
      {view.checkedAt && view.plugins.length === 0 && <div className="plg-empty muted">{t("plugins.store.empty")}</div>}
      <div className="plg-list">
        {view.plugins.map((p) => (
          <StoreCard key={p.manifest.id} plugin={p} onInstall={() => onInstall(p.manifest.id)} />
        ))}
      </div>
      <div>
        <button className="btn ghost small" onClick={() => void api.openExternal(AUTHOR_GUIDE).catch(ui.toastError)}>
          <IconExternalLink size={14} stroke={1.8} aria-hidden /> {t("plugins.store.guide")}
        </button>
      </div>
    </>
  );
}

function Manager() {
  const t = useT();
  const { list, failed } = usePlugins();
  const reading = useStore((s) => s.reading);
  const [tab, setTab] = useState<"installed" | "store">("installed");
  const [installing, setInstalling] = useState<{ from: InstallFrom; preview: PluginPreview } | null>(null);
  const [removing, setRemoving] = useState<PluginInfo | null>(null);
  usePluginEvents();

  useEffect(() => {
    void refresh();
  }, []);

  const pick = async () => {
    try {
      const [path] = await api.pickFiles({ title: t("plugins.pick"), extensions: [PLUGIN_FILE_EXTENSION] });
      if (!path) return;
      setInstalling({ from: { path }, preview: await api.pluginInspect(path) });
    } catch (e) {
      ui.toastError(e);
    }
  };

  const fromStore = async (id: string) => {
    try {
      setInstalling({ from: { store: id }, preview: await api.pluginStoreInspect(id) });
    } catch (e) {
      ui.toastError(e);
    }
  };

  return (
    <div className="plg scroll">
      <div className="plg-top row">
        <Segmented
          label={t("plugins.tabs")}
          value={tab}
          onChange={setTab}
          options={[
            { value: "installed", label: list?.length ? `${t("plugins.tab.installed")} (${list.length})` : t("plugins.tab.installed") },
            { value: "store", label: t("plugins.tab.store") },
          ]}
        />
        <span className="grow" />
        {tab === "installed" ? (
          <button className="btn primary" onClick={() => void pick()}>
            <IconPackageImport size={16} stroke={1.8} aria-hidden /> {t("plugins.install")}
          </button>
        ) : (
          <button className="btn" onClick={() => void loadStore(true)} disabled={reading}>
            <IconRefresh size={16} stroke={1.8} aria-hidden /> {t("plugins.store.refresh")}
          </button>
        )}
      </div>
      <p className="small muted plg-lead">{t(tab === "installed" ? "plugins.lead" : "plugins.store.lead")}</p>
      {tab === "installed" ? (
        <>
          {failed && <div className="plg-frame-note muted">{failed}</div>}
          {list && list.length === 0 && (
            <div className="plg-empty">
              <IconPlugConnected size={32} stroke={1.4} aria-hidden />
              <div>{t("plugins.empty")}</div>
              <div className="small muted">{t("plugins.empty.hint")}</div>
              <button type="button" className="btn primary sm" onClick={() => setTab("store")}>
                {t("plugins.empty.store")}
              </button>
            </div>
          )}
          <div className="plg-list">
            {list?.map((p) => <PluginCard key={p.manifest.id} plugin={p} onRemove={() => setRemoving(p)} />)}
          </div>
          <DeveloperMode />
          <div>
            <button className="btn ghost small" onClick={() => void api.openExternal(STARTER_KIT).catch(ui.toastError)}>
              <IconExternalLink size={14} stroke={1.8} aria-hidden /> {t("plugins.make")}
            </button>
          </div>
        </>
      ) : (
        <Store onInstall={(id) => void fromStore(id)} />
      )}
      {installing && <InstallDialog from={installing.from} preview={installing.preview} onClose={() => setInstalling(null)} />}
      {removing && <RemoveDialog plugin={removing} onClose={() => setRemoving(null)} />}
    </div>
  );
}

function PluginPage({ id }: { id: string }) {
  const t = useT();
  const lang = useApp((s) => s.settings?.language ?? "en");
  const { list } = usePlugins();
  usePluginEvents();
  useEffect(() => {
    if (!list) void refresh();
  }, [list]);
  if (!list) return <div className="plg-frame-note muted">{t("plugins.frame.loading")}</div>;
  const plugin = list.find((p) => p.manifest.id === id);
  const note = !plugin
    ? t("plugins.frame.missing")
    : plugin.withdrawn
      ? t("plugins.frame.withdrawn", { reason: localText(plugin.withdrawn.reason, lang) })
      : !plugin.enabled
        ? t("plugins.frame.off")
        : null;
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

function RemotePlugins({ id }: { id: string | null }) {
  const t = useT();
  const lang = useApp(s => s.settings?.language ?? "en");
  const role = useAccess(s => s.status?.role);
  if (role !== "engineer") return null;
  const preview = previews.find(p => p.plugin.manifest.id === id);
  if (preview) return (
    <div className="plg-preview">
      <div className="small">{t("plugins.previewOnly")}</div>
      <PluginFrame key={id} plugin={preview.plugin} preview={preview} />
    </div>
  );
  return (
    <div className="plg scroll">
      <strong className="plg-name">{t("plugins.previewTitle")}</strong>
      <p className="plg-lead muted">{t("plugins.previewOnly")}</p>
      <div className="plg-list">
        {previews.map(({ plugin }) => {
          const m = plugin.manifest;
          return (
            <div key={m.id} className="card plg-card">
              <div className="row plg-head">
                <Icon icon={plugin.icon} />
                <div className="col grow plg-title">
                  <strong className="plg-name">{localText(m.name, lang)}</strong>
                  <span className="small muted">{m.version}</span>
                </div>
                <button className="btn primary sm" onClick={() => openPlugin(plugin, lang)}>{t("plugins.open")}</button>
              </div>
              <p className="plg-desc muted">{localText(m.description, lang)}</p>
            </div>
          );
        })}
      </div>
    </div>
  );
}

export function PluginsPanel({ params }: PanelProps) {
  const id = typeof params?.plugin === "string" ? params.plugin : null;
  if (isRemoteDoor) return <RemotePlugins id={id} />;
  return id ? <PluginPage id={id} /> : <Manager />;
}
