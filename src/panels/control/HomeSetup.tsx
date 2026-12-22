import { useCallback, useEffect, useState } from "react";
import { homeBlock, homePose } from "../../api/elbotHome";
import type { DeviceInfo, RobotState } from "../../api/types";
import { useAccess } from "../../features/access/accessStore";
import { ElbotReview } from "../../features/elbot/ElbotReview";
import { useT } from "../../i18n";

export function HomeSetup({ device, robot, reason }: {
  device: DeviceInfo; robot: RobotState; reason: string | null;
}) {
  const t = useT();
  const engineer = useAccess(s => s.status?.role === "engineer" && !s.offline);
  const [review, setReview] = useState<string | null>(null);
  const [saving, setSaving] = useState<"home" | "drive" | null>(null);
  const [saved, setSaved] = useState(false);
  const close = useCallback(() => setReview(null), []);
  const { id, name, link } = device.config;
  const connected = device.connection === "connected";
  const block = homeBlock(device, robot);
  const blocked = !engineer ? t("arm.homeEngineer") :
    robot.drives?.fault ? t("error.driveFault") :
    block === "stopped" ? t("arm.homeStopped") :
    reason ?? (block === "unavailable" ? t("arm.homeUnavailable") : block === "busy" ? t("error.busy") : null);
  const pose = homePose(device, robot);
  const reviewing = !blocked && review === pose;
  useEffect(() => { if (!reviewing) close(); }, [reviewing, close]);
  useEffect(() => {
    if (!connected || robot.homed !== "unknown") setSaved(false);
  }, [connected, robot.homed]);

  return <section className="arm-options" aria-label={t("arm.homeSetup")}>
    <div className="arm-bar">
      <span>{name}</span>
      <span className={link.type === "simulated" ? "chip" : "chip warn"}>
        {t(link.type === "simulated" ? "arm.sim" : "arm.live")}
      </span>
    </div>
    <p className="ctl-hint">{t("arm.homeExplain")}</p>
    {saved && !reviewing && !saving && <div role="status" className="ctl-note">{t("arm.homeSaved")}</div>}
    {connected && (!robot.positionTrusted || robot.joints?.length !== 6) &&
      <div className="ctl-note">{t("arm.homeUnknown")}</div>}
    {reviewing && robot.joints?.length === 6 &&
      <div className="arm-home-angles mono" data-unverified={!robot.positionTrusted}>{robot.joints.map((angle, i) =>
        <span key={i}>J{i + 1} {angle.toFixed(2)}°</span>)}</div>}
    {saving ? <div role="status">{t("console.elbot.wait")}</div> :
      reviewing ? <ElbotReview device={id} name={name} fault={null} faultLabel={null}
        close={close} saving={setSaving} onSaved={() => setSaved(true)} /> :
      <>
        <button type="button" className="btn" disabled={!!blocked} onClick={() => setReview(pose)}>
          {t("arm.homeReview")}
        </button>
        {blocked && <p className="ctl-hint">{blocked}</p>}
      </>}
  </section>;
}
