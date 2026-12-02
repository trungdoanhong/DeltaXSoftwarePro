// Settings → About: version, updates, where the data lives, licence, documentation.
// OWNER: ui-workspace.
import { IconBook, IconDownload, IconFolderOpen, IconRefresh } from "@tabler/icons-react";
import { useEffect } from "react";
import { api } from "../../api";
import { ErrorNote } from "../../components/ErrorNote";
import { Spinner } from "../../components/Spinner";
import { useT } from "../../i18n";
import { useApp } from "../../store/app";
import { ui } from "../../store/ui";
import { Group } from "./parts";
import { checkForUpdate, installUpdate, useInstallBlocker, useUpdate } from "./updates";

export const DOCS_URL = "https://docs.deltaxrobot.com";

function reveal(path: string) {
  api.revealPath(path).catch(ui.toastError);
}

export function AboutSection() {
  const t = useT();
  const info = useApp((s) => s.appInfo);
  return (
    <>
      <div className="set-about">
        <div className="set-about-mark" aria-hidden>
          Δ
        </div>
        <div>
          <div className="set-about-name">{info?.name ?? t("app.name")}</div>
          <div className="muted selectable">
            {t("about.version", { version: info?.version ?? "…" })}
            {info?.debugBuild ? ` · ${t("about.debugBuild")}` : ""}
          </div>
        </div>
      </div>
      <p className="set-p">{t("about.tagline")}</p>

      <dl className="set-dl">
        {info && (
          <>
            <dt>{t("about.system")}</dt>
            <dd className="selectable">
              {info.os} · {info.arch}
            </dd>
            <dt>{t("about.projectsDir")}</dt>
            <dd>
              <span className="set-path selectable" title={info.projectsDir}>
                {info.projectsDir}
              </span>
              <button type="button" className="btn sm" onClick={() => reveal(info.projectsDir)}>
                <IconFolderOpen size={14} /> {t("about.reveal")}
              </button>
            </dd>
            <dt>{t("about.dataDir")}</dt>
            <dd>
              <span className="set-path selectable" title={info.dataDir}>
                {info.dataDir}
              </span>
              <button type="button" className="btn sm" onClick={() => reveal(info.dataDir)}>
                <IconFolderOpen size={14} /> {t("about.reveal")}
              </button>
            </dd>
          </>
        )}
        <dt>{t("about.licence")}</dt>
        <dd>Apache-2.0</dd>
      </dl>

      <Updates />

      <div className="row">
        <button type="button" className="btn" onClick={() => api.openExternal(DOCS_URL).catch(ui.toastError)}>
          <IconBook size={15} /> {t("about.docs")}
        </button>
        <span className="muted small selectable">docs.deltaxrobot.com</span>
      </div>
    </>
  );
}

/** Check for a newer release and install it. Installing restarts the app, so it waits until
 * no device is connected and no program runs (the core enforces the same). */
function Updates() {
  const t = useT();
  const { check, checking, installing, error } = useUpdate();
  const blocker = useInstallBlocker();
  useEffect(() => {
    if (!useUpdate.getState().check) void checkForUpdate();
  }, []);

  let status: string;
  if (checking) status = t("update.checking");
  else if (!check) status = "";
  else if (check.status === "notConfigured") status = t("update.notConfigured");
  else if (check.status === "upToDate") status = t("update.upToDate");
  else status = t("update.available", { version: check.version });

  const blockedText =
    blocker?.kind === "program"
      ? t("update.blockedProgram")
      : blocker?.kind === "devices"
        ? t("update.blockedDevices", { names: blocker.names.join(", ") })
        : null;

  return (
    <Group title={t("update.title")}>
      <div className="set-update">
        <div className="row">
          {checking && <Spinner size={14} />}
          <span className={check?.status === "available" ? "set-update-new" : "muted"} role="status">
            {status}
          </span>
          {check?.status !== "notConfigured" && (
            <button type="button" className="btn sm" disabled={checking || installing} onClick={() => void checkForUpdate()}>
              <IconRefresh size={14} /> {t("update.check")}
            </button>
          )}
        </div>
        {check?.status === "available" && (
          <>
            {check.notes && (
              <details className="set-update-notes">
                <summary>{t("update.notes")}</summary>
                <div className="selectable">{check.notes}</div>
              </details>
            )}
            <div className="row">
              <button
                type="button"
                className="btn primary"
                disabled={installing || !!blocker}
                onClick={() => void installUpdate()}
              >
                {installing ? <Spinner size={14} /> : <IconDownload size={15} />} {t("update.install")}
              </button>
              <span className="muted small">{installing ? t("update.installing") : blockedText}</span>
            </div>
          </>
        )}
        {error && <ErrorNote error={error} />}
      </div>
    </Group>
  );
}
