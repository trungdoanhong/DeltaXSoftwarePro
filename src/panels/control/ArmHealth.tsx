import { taskReporter } from "../../workspace/tasks";
import { api } from "../../api";
import type { DeviceInfo, ProfileInfo, RobotState } from "../../api/types";
import { useT } from "../../i18n";
import { openPanel } from "../../workspace/panels";
import { HomeSetup } from "./HomeSetup";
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
  const reading = !!readReason || robot.moving || device.queue.inFlight != null || device.queue.pending > 0 || actions.isPending("drives");
  const read = (command: "M463" | "Angle") => actions.call("drives", async () => {
    const done = taskReporter();
    const record = await api.sendCommandWait(device.config.id, command);
    if (record.error) throw record.error;
    if (command === "Angle") done("anglesRead", device.config.id);
    else done("driveRead", record.replies.some(s => /robot_stop=1\b/.test(s)) ? "stopped" : device.config.id);
  });
  return <>
    <div className="arm-bar">
      <strong>{t(device.config.profile === "elbot" ? "arm.homeSetup" : "arm.reference")}</strong>
      <span className={warning || !connected ? "chip warn" : "chip ok"}>
        {t("arm." + (!connected ? "unknown" : warning ?? "verified"))}
      </span>
    </div>
    {drives?.fault && <div role="alert" className="ctl-note selectable">{drives.fault}</div>}
    {device.config.profile === "elbot" ?
      <HomeSetup key={device.config.id} device={device} robot={robot} reason={reason} /> :
      <p className="ctl-hint">{warning === "fault" ? t("error.driveFault") : t("arm.recovery")}</p>}
    <div className="arm-bar">
      <strong>{t("arm.servo")}</strong>
      {device.config.profile === "elbot" &&
        <button className="btn sm" onClick={() => void read("Angle")} title={readReason ?? "Angle"}
          disabled={reading}>{t("arm.readAngles")}</button>}
      <button className="btn sm" onClick={() => void read("M463")} title={readReason ?? "M463"}
        disabled={reading}>{t("arm.refresh")} · M463</button>
    </div>
    <div className="arm-options">
      {profile.joints?.map((limit, i) => {
        const value = connected && (robot.positionTrusted || device.config.profile === "elbot") ? robot.joints?.[i] : null;
        const word = drives?.statusWords?.[i];
        const state = driveStatus(word);
        const edge = robot.positionTrusted && nearLimit(limit, value ?? undefined);
        return <div key={i} className="arm-servo">
          <strong>J{i + 1}</strong>
          <span className="mono" data-unverified={!robot.positionTrusted}>{value != null ? value.toFixed(2) + "°" : "—"}</span>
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
