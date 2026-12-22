import { api } from "../../api";
import type { DeviceInfo, ProfileInfo, RobotState } from "../../api/types";
import { useT } from "../../i18n";
import { openPanel } from "../../workspace/panels";
import { MotorsSection } from "./RobotSections";
import { armWarning, driveStatus, nearLimit } from "./armControl";
import type { DeviceActions } from "./useDeviceActions";

export function ArmHealth({ device, profile, robot, actions, reason, readReason }: {
  device: DeviceInfo; profile: ProfileInfo; robot: RobotState; actions: DeviceActions;
  reason: string | null; readReason: string | null;
}) {
  const t = useT();
  const connected = device.connection === "connected";
  const warning = connected ? armWarning(robot) : null;
  const drives = connected ? robot.drives : null;
  const read = () => actions.call("drives", async () => {
    const record = await api.sendCommandWait(device.config.id, "M463");
    if (record.error) throw record.error;
  });
  return <>
    <div className="arm-bar">
      <strong>{t("arm.reference")}</strong>
      <span className={warning || !connected ? "chip warn" : "chip ok"}>
        {t("arm." + (!connected ? "unknown" : warning ?? "verified"))}
      </span>
    </div>
    {drives?.fault && <div role="alert" className="ctl-note selectable">{drives.fault}</div>}
    <p className="ctl-hint">{warning === "fault" ? t("error.driveFault") : t("arm.recovery")}</p>
    <div className="arm-bar">
      <strong>{t("arm.servo")}</strong>
      <button className="btn sm" onClick={() => void read()} title={readReason ?? "M463"}
        disabled={!!readReason || robot.moving || actions.isPending("drives")}>{t("arm.refresh")} · M463</button>
    </div>
    <div className="arm-options">
      {profile.joints?.map((limit, i) => {
        const value = connected && robot.positionTrusted ? robot.joints?.[i] : null;
        const word = drives?.statusWords?.[i];
        const state = driveStatus(word);
        const edge = nearLimit(limit, value ?? undefined);
        return <div key={i} className="arm-servo">
          <strong>J{i + 1}</strong>
          <span className="mono">{value != null ? value.toFixed(2) + "°" : "—"}</span>
          <span className="mono">{word != null ? "0x" + word.toString(16).toUpperCase() : "—"}</span>
          <span className={state === "fault" ? "chip warn" : "chip"}>{t("arm." + state)}</span>
          {edge && <span className="ctl-note">{t("arm.edge")} · {limit.min}° … {limit.max}°</span>}
        </div>;
      })}
    </div>
    <p className="ctl-hint">{t("arm.last")}</p>
    <MotorsSection profile={profile} robot={robot} reason={reason} actions={actions} />
    <button className="btn sm" onClick={() => openPanel("console")}>{t("arm.console")}</button>
  </>;
}
