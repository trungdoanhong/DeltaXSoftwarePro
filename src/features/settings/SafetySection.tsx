// Settings → Safety. Every switch says what happens when it is on and what you give up
// when it is off; the page ends with what this app is not.
// OWNER: ui-workspace.
import { IconShieldExclamation } from "@tabler/icons-react";
import type { SafetySettings, Settings } from "../../api/types";
import { useT } from "../../i18n";
import { Switch } from "../../components/Switch";
import { CommitNumber } from "../../components/NumberField";
import { LIMITS } from "./limits";
import { Group, Row } from "./parts";
import { patchSettings } from "./settingsStore";
import { formatDuration, inSeconds, secondsToMs } from "./validate";

export function SafetySection({ settings }: { settings: Settings }) {
  const t = useT();
  const safety = settings.safety;
  const set = (patch: Partial<SafetySettings>) => void patchSettings((s) => ({ ...s, safety: { ...s.safety, ...patch } }));

  return (
    <>
      <h3 className="set-h">{t("settings.safety")}</h3>

      <Group title={t("settings.safety.motion")}>
        <Row
          label={t("settings.safety.requireHome")}
          hint={t(safety.requireHome ? "settings.safety.requireHome.on" : "settings.safety.requireHome.off")}
        >
          <Switch label={t("settings.safety.requireHome")} checked={safety.requireHome} onChange={(requireHome) => set({ requireHome })} />
        </Row>
        <Row
          label={t("settings.safety.cautious")}
          hint={t(safety.cautiousMotion ? "settings.safety.cautious.on" : "settings.safety.cautious.off")}
        >
          <Switch
            label={t("settings.safety.cautious")}
            checked={safety.cautiousMotion}
            onChange={(cautiousMotion) => set({ cautiousMotion })}
          />
        </Row>
        <Row
          label={t("settings.safety.limitSpeed")}
          hint={
            safety.limitSpeed
              ? t("settings.safety.limitSpeed.on", { speed: safety.speedLimit })
              : t("settings.safety.limitSpeed.off")
          }
        >
          <Switch
            label={t("settings.safety.limitSpeed")}
            checked={safety.limitSpeed}
            onChange={(limitSpeed) => set({ limitSpeed })}
          />
        </Row>
        <Row label={t("settings.safety.speedLimit")} htmlFor="set-speed-limit">
          <CommitNumber
            id="set-speed-limit"
            value={safety.speedLimit}
            {...LIMITS.feed}
            unit="mm/s"
            onCommit={(speedLimit) => set({ speedLimit })}
          />
        </Row>
      </Group>

      <Group title={t("settings.safety.timeouts")}>
        <Row
          label={t("settings.safety.commandTimeout")}
          hint={t("settings.safety.commandTimeout.hint", { time: formatDuration(safety.commandTimeoutMs) })}
          htmlFor="set-command-timeout"
        >
          <CommitNumber
            id="set-command-timeout"
            value={safety.commandTimeoutMs / 1000}
            {...inSeconds(LIMITS.commandTimeoutMs)}
            unit="s"
            onCommit={(seconds) => set({ commandTimeoutMs: secondsToMs(seconds) })}
          />
        </Row>
        <Row
          label={t("settings.safety.motionTimeout")}
          hint={t("settings.safety.motionTimeout.hint", { time: formatDuration(safety.motionTimeoutMs) })}
          htmlFor="set-motion-timeout"
        >
          <CommitNumber
            id="set-motion-timeout"
            value={safety.motionTimeoutMs / 1000}
            {...inSeconds(LIMITS.motionTimeoutMs)}
            unit="s"
            onCommit={(seconds) => set({ motionTimeoutMs: secondsToMs(seconds) })}
          />
        </Row>
      </Group>

      <Group title={t("settings.safety.ports")}>
        <Row
          label={t("settings.safety.autoProbe")}
          hint={t(safety.autoProbePorts ? "settings.safety.autoProbe.on" : "settings.safety.autoProbe.off")}
        >
          <Switch
            label={t("settings.safety.autoProbe")}
            checked={safety.autoProbePorts}
            onChange={(autoProbePorts) => set({ autoProbePorts })}
          />
        </Row>
      </Group>

      <div className="ws-note warn set-note">
        <IconShieldExclamation size={16} aria-hidden />
        <div>
          <strong>{t("settings.safety.notSafety.title")}</strong> {t("settings.safety.notSafety.body")}
        </div>
      </div>
    </>
  );
}
