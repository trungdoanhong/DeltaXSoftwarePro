// Settings → General: language, theme, console, jog defaults.
// OWNER: ui-workspace.
import { useState } from "react";
import { IconPlus, IconX } from "@tabler/icons-react";
import type { JogSettings, Language, Settings, Theme } from "../../api/types";
import { useT } from "../../i18n";
import type { TouchChoice } from "../touch/model";
import { touch, useTouch } from "../touch/touchStore";
import { Segmented } from "../../components/Segmented";
import { Switch } from "../../components/Switch";
import { formatPlain, problemText, type Checked } from "../../components/format";
import { CommitNumber } from "../../components/NumberField";
import { LIMITS } from "./limits";
import { Group, Row } from "./parts";
import { patchSettings } from "./settingsStore";
import { addStep, removeStep } from "./validate";

export function GeneralSection({ settings }: { settings: Settings }) {
  const t = useT();
  const setJog = (jog: JogSettings) => void patchSettings((s) => ({ ...s, jog }));
  const touchChoice = useTouch((s) => s.choice);

  return (
    <>
      <h3 className="set-h">{t("settings.general")}</h3>

      <Group title={t("settings.appearance")}>
        <Row label={t("settings.language")}>
          <Segmented<Language>
            label={t("settings.language")}
            value={settings.language}
            options={[
              { value: "en", label: "English" },
              { value: "vi", label: "Tiếng Việt" },
            ]}
            onChange={(language) => void patchSettings((s) => ({ ...s, language }))}
          />
        </Row>
        <Row label={t("settings.theme")}>
          <Segmented<Theme>
            label={t("settings.theme")}
            value={settings.theme}
            options={[
              { value: "system", label: t("settings.theme.system") },
              { value: "light", label: t("settings.theme.light") },
              { value: "dark", label: t("settings.theme.dark") },
            ]}
            onChange={(theme) => void patchSettings((s) => ({ ...s, theme }))}
          />
        </Row>
        <Row label={t("touch.setting")} hint={t("touch.setting.hint")}>
          <Segmented<TouchChoice>
            label={t("touch.setting")}
            value={touchChoice}
            options={[
              { value: "auto", label: t("touch.choice.auto") },
              { value: "on", label: t("touch.choice.on") },
              { value: "off", label: t("touch.choice.off") },
            ]}
            onChange={(choice) => touch.setChoice(choice)}
          />
        </Row>
      </Group>

      <Group title={t("settings.console")}>
        <Row label={t("settings.console.timestamps")} hint={t("settings.console.timestamps.hint")}>
          <Switch
            label={t("settings.console.timestamps")}
            checked={settings.console.timestamps}
            onChange={(timestamps) => void patchSettings((s) => ({ ...s, console: { ...s.console, timestamps } }))}
          />
        </Row>
        <Row label={t("settings.console.showSystem")} hint={t("settings.console.showSystem.hint")}>
          <Switch
            label={t("settings.console.showSystem")}
            checked={settings.console.showSystem}
            onChange={(showSystem) => void patchSettings((s) => ({ ...s, console: { ...s.console, showSystem } }))}
          />
        </Row>
      </Group>

      <Group title={t("settings.jog")}>
        <JogSteps jog={settings.jog} onChange={setJog} />
        <Row label={t("settings.jog.step")} hint={t("settings.jog.step.hint")} htmlFor="set-jog-step">
          <select
            id="set-jog-step"
            className="select"
            value={String(settings.jog.step)}
            onChange={(e) => setJog({ ...settings.jog, step: Number(e.target.value) })}
          >
            {settings.jog.steps.map((step) => (
              <option key={step} value={String(step)}>
                {formatPlain(step)} mm
              </option>
            ))}
          </select>
        </Row>
        <Row label={t("settings.jog.feed")} hint={t("settings.jog.feed.hint")} htmlFor="set-jog-feed">
          <CommitNumber
            id="set-jog-feed"
            value={settings.jog.feed}
            {...LIMITS.feed}
            unit="mm/s"
            onCommit={(feed) => setJog({ ...settings.jog, feed })}
          />
        </Row>
        <Row label={t("settings.jog.holdFeed")} hint={t("settings.jog.holdFeed.hint")} htmlFor="set-jog-hold-feed">
          <CommitNumber
            id="set-jog-hold-feed"
            value={settings.jog.holdFeed}
            {...LIMITS.feed}
            unit="mm/s"
            onCommit={(holdFeed) => setJog({ ...settings.jog, holdFeed })}
          />
        </Row>
      </Group>

      {/* The "Updates" group (settings.updates.autoCheck) comes back with the updater: this
          build cannot update itself, so it does not offer a switch that does nothing. */}
    </>
  );
}

/** The step sizes the control panel offers: remove with ×, add with the small field. */
function JogSteps({ jog, onChange }: { jog: JogSettings; onChange(jog: JogSettings): void }) {
  const t = useT();
  const [text, setText] = useState("");
  const [problem, setProblem] = useState<Extract<Checked<JogSettings>, { ok: false }> | null>(null);
  const full = jog.steps.length >= LIMITS.maxSteps;

  const add = () => {
    if (!text.trim()) return;
    const result = addStep(jog, text);
    if (!result.ok) {
      setProblem(result);
      return;
    }
    setProblem(null);
    setText("");
    onChange(result.value);
  };

  const remove = (step: number) => {
    const result = removeStep(jog, step);
    if (!result.ok) {
      setProblem(result);
      return;
    }
    setProblem(null);
    onChange(result.value);
  };

  return (
    <div className="set-block">
      <div className="set-row-label">{t("settings.jog.steps")}</div>
      <div className="set-row-hint">{t("settings.jog.steps.hint", { max: LIMITS.maxSteps })}</div>
      <div className="set-steps">
        {jog.steps.map((step) => (
          <span key={step} className="chip set-step">
            {formatPlain(step)}
            <button
              type="button"
              className="set-step-x"
              onClick={() => remove(step)}
              disabled={jog.steps.length <= 1}
              aria-label={t("settings.jog.removeStep", { step: formatPlain(step) })}
              title={t("common.remove")}
            >
              <IconX size={11} />
            </button>
          </span>
        ))}
        {!full && (
          <span className="set-step-add">
            <input
              className="input"
              inputMode="decimal"
              autoComplete="off"
              value={text}
              placeholder={t("settings.jog.addStep")}
              aria-label={t("settings.jog.addStep")}
              onChange={(e) => {
                setText(e.target.value);
                if (problem) setProblem(null);
              }}
              onKeyDown={(e) => {
                if (e.key === "Enter") add();
              }}
            />
            <button type="button" className="btn icon" onClick={add} disabled={!text.trim()} aria-label={t("common.add")} title={t("common.add")}>
              <IconPlus size={14} />
            </button>
          </span>
        )}
      </div>
      {problem && (
        <div className="ws-field-error" role="alert">
          {problemText(t, problem)}
        </div>
      )}
    </div>
  );
}
