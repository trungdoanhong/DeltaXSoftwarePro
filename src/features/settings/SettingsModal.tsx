// Settings dialog (General, Safety, Access, AI control, Line control, About). Shown when ui.settingsOpen, on top
// of whichever screen is showing. Every change applies and saves at once; Esc closes.
// OWNER: ui-workspace.
import type { ReactNode } from "react";
import { IconAdjustments, IconInfoCircle, IconKey, IconPlugConnected, IconShieldCheck, IconSparkles } from "@tabler/icons-react";
import { useT } from "../../i18n";
import { useApp } from "../../store/app";
import { SETTINGS_SECTIONS, ui, useUi, type SettingsSection } from "../../store/ui";
import { AccessSection } from "../access/AccessSection";
import { Dialog } from "../../components/Dialog";
import { AboutSection } from "./AboutSection";
import { AiSection } from "./AiSection";
import { GeneralSection } from "./GeneralSection";
import { LineSection } from "../line/LineSection";
import { SafetySection } from "./SafetySection";
import "./settings.css";

const ICONS: Record<SettingsSection, ReactNode> = {
  general: <IconAdjustments size={16} />,
  safety: <IconShieldCheck size={16} />,
  access: <IconKey size={16} />,
  ai: <IconSparkles size={16} />,
  line: <IconPlugConnected size={16} />,
  about: <IconInfoCircle size={16} />,
};

export function SettingsModal() {
  const t = useT();
  const open = useUi((s) => s.settingsOpen);
  const section = useUi((s) => s.settingsSection);
  const settings = useApp((s) => s.settings);

  return (
    <Dialog open={open} onClose={ui.closeSettings} title={t("common.settings")} width={800} flush className="set-dialog">
      <div className="set-layout">
        <nav className="set-nav" aria-label={t("common.settings")}>
          {SETTINGS_SECTIONS.map((id) => (
            <button
              key={id}
              type="button"
              className={section === id ? "is-on" : ""}
              aria-current={section === id ? "page" : undefined}
              onClick={() => ui.openSettings(id)}
            >
              {ICONS[id]}
              <span>{t(`settings.${id}`)}</span>
            </button>
          ))}
          <div className="set-nav-foot">{t("settings.autosave")}</div>
        </nav>
        <div className="set-page" key={section}>
          {!settings ? (
            <div className="muted">{t("common.loading")}</div>
          ) : (
            <>
              {section === "general" && <GeneralSection settings={settings} />}
              {section === "safety" && <SafetySection settings={settings} />}
              {section === "access" && <AccessSection />}
              {section === "ai" && <AiSection />}
              {section === "line" && <LineSection settings={settings} />}
              {section === "about" && <AboutSection />}
            </>
          )}
        </div>
      </div>
    </Dialog>
  );
}
