// The Plugins panel: the plugins of this computer (install from a file, turn on and off,
// remove, open), the plugin store (install and update reviewed plugins), and, opened for one
// plugin, that plugin's page.
// OWNER: ui-plugins.

import { Fragment, useState } from "react";
import { ErrorNote } from "../../components/ErrorNote";
import { IconBan, IconCode, IconExternalLink, IconPackageImport, IconPlugConnected, IconRefresh } from "@tabler/icons-react";
import { isRemoteDoor } from "../../api/remote";
import { PLUGIN_FILE_EXTENSION, type PluginInfo, type PluginPreview } from "../../api/types";
import { Segmented } from "../../components/Segmented";
import { openPanel, type PanelProps } from "../../workspace/panels";
import { useAccess } from "../access/accessStore";
import { loadStore, openPlugin, refreshPlugins, usePluginCatalog, useStore } from "./catalog";
import { Icon, Permissions } from "./PluginDetails";
import { InstallDialog, RemoveDialog, type InstallFrom } from "./PluginDialogs";
import { Store } from "./PluginStore";
import { previews } from "./remotePreview";
import { PluginFrame } from "./PluginFrame";
import { api } from "../../api";
import { useT } from "../../i18n";
import { useApp } from "../../store/app";
import { ui } from "../../store/ui";
import { localText } from "./bridge";
import "./plugins.css";

/** The starter kit for making a plugin, with an AI assistant or by hand. */
const STARTER_KIT = "https://github.com/trungdoanhong/DeltaXSoftwarePro/tree/main/plugins/starter";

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
      await refreshPlugins();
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
      await refreshPlugins();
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

function PluginCard({ plugin, onRemove }: { plugin: PluginInfo; onRemove(): void }) {
  const t = useT();
  const lang = useApp((s) => s.settings?.language ?? "en");
  const m = plugin.manifest;
  const name = localText(m.name, lang);
  const withdrawn = plugin.withdrawn;
  const toggle = async () => {
    try {
      const next = await api.pluginSetEnabled(m.id, !plugin.enabled);
      await refreshPlugins();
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

function Manager() {
  const t = useT();
  const { list, failed } = usePluginCatalog();
  const reading = useStore((s) => s.reading);
  const [tab, setTab] = useState<"installed" | "store">("installed");
  const [installing, setInstalling] = useState<{ from: InstallFrom; preview: PluginPreview } | null>(null);
  const [removing, setRemoving] = useState<PluginInfo | null>(null);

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
          {failed && <ErrorNote error={failed} />}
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
  const { list } = usePluginCatalog();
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
      <div className="small">{t(preview.live ? "plugins.previewLive" : "plugins.previewOnly")}</div>
      <PluginFrame key={id} plugin={preview.plugin} preview={preview} />
    </div>
  );
  return (
    <div className="plg scroll">
      {[true, false].map((live) => (
        <Fragment key={String(live)}>
          <strong className="plg-name">{t(live ? "plugins.liveTitle" : "plugins.previewTitle")}</strong>
          <p className="plg-lead muted">{t(live ? "plugins.previewLive" : "plugins.previewOnly")}</p>
          <div className="plg-list">
            {previews.filter((p) => p.live === live).map(({ plugin }) => {
              const m = plugin.manifest;
              return (
                <div key={m.id} className="card plg-card">
                  <div className="row plg-head">
                    <Icon icon={plugin.icon} />
                    <div className="col grow plg-title">
                      <strong className="plg-name">{localText(m.name, lang)}</strong>
                      <span className="small muted">{m.version}</span>
                    </div>
                    <button className={live ? "btn primary sm" : "btn sm"} onClick={() => openPlugin(plugin, lang)}>{t("plugins.open")}</button>
                  </div>
                  <p className="plg-desc muted">{localText(m.description, lang)}</p>
                </div>
              );
            })}
          </div>
        </Fragment>
      ))}
    </div>
  );
}

export function PluginsPanel({ params }: PanelProps) {
  const id = typeof params?.plugin === "string" ? params.plugin : null;
  if (isRemoteDoor) return <RemotePlugins id={id} />;
  return id ? <PluginPage id={id} /> : <Manager />;
}
