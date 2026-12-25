import { useEffect } from "react";
import { IconAlertTriangle, IconExternalLink, IconRosetteDiscountCheck } from "@tabler/icons-react";
import { ErrorNote } from "../../components/ErrorNote";
import type { StorePlugin } from "../../api/types";
import { onCoreEvent } from "../../store/events";
import { loadStore, useStore } from "./catalog";
import { Icon, Permissions } from "./PluginDetails";
import { api } from "../../api";
import { useT } from "../../i18n";
import { useApp } from "../../store/app";
import { ui } from "../../store/ui";
import { localText } from "./bridge";

/** Where authors learn how to get a plugin into the store. */
const AUTHOR_GUIDE = "https://github.com/trungdoanhong/DeltaXSoftwarePro/blob/main/plugins/README.md";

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

export function Store({ onInstall }: { onInstall(id: string): void }) {
  const t = useT();
  const lang = useApp((s) => s.settings?.language ?? "en");
  const { view, reading, failed } = useStore();
  useEffect(() => {
    void loadStore(true);
    // Installed versions changed: show Install, Update or Installed again.
    return onCoreEvent("plugins", () => void loadStore(false));
  }, []);
  const time = (ms: number) => new Date(ms).toLocaleString(lang === "vi" ? "vi-VN" : "en-GB", { dateStyle: "medium", timeStyle: "short" });
  if (!view && failed) return <ErrorNote error={failed} />;
  if (!view) return <div className="plg-frame-note muted">{t("plugins.store.loading")}</div>;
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
