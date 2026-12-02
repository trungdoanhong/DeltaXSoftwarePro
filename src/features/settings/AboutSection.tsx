// Settings → About: version, where the data lives, licence, documentation.
// OWNER: ui-workspace.
import { IconBook, IconFolderOpen } from "@tabler/icons-react";
import { api } from "../../api";
import { useT } from "../../i18n";
import { useApp } from "../../store/app";
import { ui } from "../../store/ui";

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

      <div className="row">
        <button type="button" className="btn" onClick={() => api.openExternal(DOCS_URL).catch(ui.toastError)}>
          <IconBook size={15} /> {t("about.docs")}
        </button>
        <span className="muted small selectable">docs.deltaxrobot.com</span>
      </div>
    </>
  );
}
