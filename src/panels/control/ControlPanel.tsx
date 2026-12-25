// Control panel: manual control of the active device, built from its profile and live
// state. Controls that cannot work right now are disabled and say why; Stop always works.
// OWNER: ui-core.
import { IconPlayerStopFilled, IconPlugConnected } from "@tabler/icons-react";
import { deviceInUse } from "../../store/inUse";
import { api } from "../../api";
import { isInterlock } from "../../api/motionReadiness";
import type { CellState, DeviceInfo, HomeState, ProfileInfo, Settings } from "../../api/types";
import { DeviceIcon } from "../../components/DeviceIcon";
import { Spinner } from "../../components/Spinner";
import { ConnectionChip, HomeChip } from "../../components/StateChip";
import { errorText, missingPort } from "../../components/format";
import { useT } from "../../i18n";
import { useApp, useDevices, useProfile } from "../../store/app";
import { ui, useUi } from "../../store/ui";
import type { PanelProps } from "../../workspace/panels";
import "./ControlPanel.css";
import { SignalsControl, TextControl } from "../../features/line/SignalsControl";
import { ConveyorControl, EncoderControl, GenericControl, SliderControl } from "./OtherControls";
import { PortMissing } from "./PortMissing";
import { useControlArrival } from "./navigation";
import { RobotControl } from "./RobotControl";
import { silentPort, unpluggedPort } from "./portSearch";
import { canStop, deviceBlock, type DeviceBlock } from "./guard";
import { useDeviceActions, type DeviceActions } from "./useDeviceActions";

export function ControlPanel(_props: PanelProps) {
  useControlArrival();
  const t = useT();
  const activeId = useUi((s) => s.activeDevice);
  const devices = useDevices();
  const device = deviceInUse(devices, activeId);

  if (!device) {
    return (
      <div className="ctl">
        <div className="ctl-empty">
          <IconPlugConnected size={28} stroke={1.4} aria-hidden />
          <p className="ctl-empty-title">{t("control.empty.title")}</p>
          <p>{t("control.empty.text")}</p>
          <button type="button" className="btn primary" onClick={() => ui.openAddDevice()}>
            {t("control.empty.button")}
          </button>
        </div>
      </div>
    );
  }
  return <DeviceControl key={device.config.id} device={device} devices={devices} />;
}

function DeviceControl({ device, devices }: { device: DeviceInfo; devices: DeviceInfo[] }) {
  const t = useT();
  const id = device.config.id;
  const profile = useProfile(device.config.profile);
  const cell = useApp((s) => s.cell);
  const settings = useApp((s) => s.settings);
  const actions = useDeviceActions(id);
  const block = deviceBlock(device, cell);
  const connected = device.connection === "connected";
  const linking = block === "connecting" || actions.isPending("connect");
  const homed: HomeState | null = connected
    ? (device.state.robot?.homed ?? device.state.slider?.homed ?? null)
    : null;

  return (
    <div className="ctl" tabIndex={-1}>
      <header className="ctl-head">
        <span className="ctl-head-icon" data-kind={device.config.kind}>
          <DeviceIcon kind={device.config.kind} size={18} />
        </span>
        {devices.length > 1 ? (
          <select
            className="select ctl-device"
            aria-label={t("control.device")}
            value={id}
            onChange={(e) => ui.setActiveDevice(e.target.value)}
          >
            {devices.map((d) => (
              <option key={d.config.id} value={d.config.id}>
                {d.config.name}
              </option>
            ))}
          </select>
        ) : (
          <span className="ctl-name" title={profile?.name}>
            {device.config.name}
          </span>
        )}
        <span className="ctl-chips">
          <ConnectionChip state={device.connection} />
          {connected && homed !== "homing" && device.state.robot?.stopped ? (
            <span className="chip warn">{t("op.phase.needsHome")}</span>
          ) : homed ? <HomeChip state={homed} /> : null}
          {connected && device.state.robot?.stopIgnored ? (
            <span
              className="chip warn"
              tabIndex={0}
              title={`${t("control.stopIgnored.title")}\n${t("control.stopIgnored.detail")}`}
              aria-label={`${t("control.stopIgnored.title")}. ${t("control.stopIgnored.detail")}`}
            >
              {t("control.stopIgnored.chip")}
            </span>
          ) : null}
          {connected && device.state.robot?.tracking ? (
            <TrackingChip velocity={device.state.robot.tracking.velocity} />
          ) : null}
          {device.config.kind === "robot" && settings?.safety.limitSpeed ? (
            <button
              type="button"
              className="chip accent ctl-chip-button"
              title={t("control.speedCap.title", { speed: settings.safety.speedLimit })}
              onClick={() => ui.openSettings("safety")}
            >
              {t("control.speedCap.chip", { speed: settings.safety.speedLimit })}
            </button>
          ) : null}
          {device.config.link.type === "simulated" ? <span className="chip">{t("common.simulated")}</span> : null}
        </span>
        <span className="ctl-head-actions">
          {connected ? (
            <button
              type="button"
              className="btn ghost sm"
              disabled={actions.isPending("disconnect")}
              onClick={() => void actions.call("disconnect", () => api.disconnectDevice(id))}
            >
              {t("common.disconnect")}
            </button>
          ) : (
            <button
              type="button"
              className="btn primary sm"
              disabled={linking}
              onClick={() => void actions.call("connect", () => api.connectDevice(id))}
            >
              {linking ? <Spinner size={12} /> : null}
              {t("common.connect")}
            </button>
          )}
          <button
            type="button"
            // Not red: the red STOP (Esc) is the one that halts everything.
            className="btn sm ctl-stop"
            disabled={!canStop(device)}
            title={t("control.stopHint")}
            onClick={() => void actions.call("stop", () => api.stopDevice(id))}
          >
            <IconPlayerStopFilled size={13} aria-hidden />
            {t("control.stop")}
          </button>
        </span>
      </header>

      <div className="ctl-scroll scroll">
        {block ? <Banner block={block} device={device} cell={cell} actions={actions} /> : null}
        {profile && settings ? (
          <KindControl device={device} profile={profile} cell={cell} settings={settings} actions={actions} />
        ) : (
          <div className="ctl-empty">
            <p>{t("control.noProfile", { profile: device.config.profile })}</p>
          </div>
        )}
      </div>
    </div>
  );
}

interface KindProps {
  device: DeviceInfo;
  profile: ProfileInfo;
  cell: CellState;
  settings: Settings;
  actions: DeviceActions;
}

function KindControl({ device, profile, cell, settings, actions }: KindProps) {
  const { robot, conveyor, encoder, slider, text } = device.state;
  if (device.config.kind === "io") return <SignalsControl device={device} cell={cell} actions={actions} />;
  if (robot) {
    return <RobotControl device={device} profile={profile} robot={robot} cell={cell} settings={settings} actions={actions} />;
  }
  if (conveyor) {
    const belt = <ConveyorControl device={device} profile={profile} cell={cell} actions={actions} conveyor={conveyor} />;
    // An X Conveyor board also reads the encoder on its belt.
    if (!encoder) return belt;
    return (
      <>
        {belt}
        <EncoderControl device={device} profile={profile} cell={cell} actions={actions} encoder={encoder} />
      </>
    );
  }
  if (encoder) {
    return <EncoderControl device={device} profile={profile} cell={cell} actions={actions} encoder={encoder} />;
  }
  if (slider) {
    return (
      <SliderControl device={device} profile={profile} cell={cell} actions={actions} slider={slider} settings={settings} />
    );
  }
  if (text) return <TextControl device={device} text={text} />;
  return <GenericControl />;
}

// ── why manual control is not available, and the way out ──

const TONE: Record<DeviceBlock, "info" | "warn" | "bad"> = {
  connecting: "info",
  notConnected: "info",
  lost: "bad",
  quarantined: "bad",
  estopPressed: "bad",
  estopUnreadable: "bad",
  lineSetupUnreadable: "bad",
  projectOpening: "info",
  fault: "bad",
  programRunning: "info",
  cellBusy: "info",
};

interface BannerProps {
  block: DeviceBlock;
  device: DeviceInfo;
  cell: CellState;
  actions: DeviceActions;
}

function Banner({ block, device, cell, actions }: BannerProps) {
  const t = useT();
  const id = device.config.id;
  const ports = useApp((s) => s.ports);
  // The port list is empty until the first listing: then only a failed connect tells.
  const unplugged =
    block === "notConnected" && (ports.length > 0 || (device.lastError && missingPort(device.lastError)))
      ? unpluggedPort(device, ports)
      : null;
  if (unplugged) return <PortMissing device={device} port={unplugged} actions={actions} />;
  // Plugged in, but it did not answer there: look for it on the other ports too.
  const silent = block === "notConnected" ? silentPort(device) : null;
  if (silent) return <PortMissing device={device} port={silent} actions={actions} silent />;

  let detail: string | null = null;
  if (block === "notConnected" && device.lastError) detail = errorText(device.lastError, t);
  if (block === "quarantined") detail = device.queue.quarantineReason;
  if (isInterlock(block)) detail = cell.interlock?.message ?? null;
  if (block === "fault") detail = cell.fault?.message ?? null;
  const othersHeld = block === "fault" && cell.quarantined.length > 0;

  return (
    <div className="ctl-banner" data-tone={TONE[block]} role={TONE[block] === "bad" ? "alert" : "status"}>
      <div className="ctl-banner-text">
        <strong>{t(`control.banner.${block}`)}</strong>
        {detail ? <span className="ctl-banner-detail selectable">{detail}</span> : null}
        {/* Resetting a fault is a safety decision with its own confirmation: the fault banner
            of the workbench owns it, this panel only points there. */}
        {block === "fault" ? <span>{othersHeld ? t("control.fault.held") : t("control.fault.hint")}</span> : null}
      </div>
      <div className="ctl-banner-actions">
        {block === "connecting" ? <Spinner /> : null}
        {block === "notConnected" || block === "lost" ? (
          <button
            type="button"
            className="btn sm"
            disabled={actions.isPending("connect")}
            onClick={() => void actions.call("connect", () => api.connectDevice(id))}
          >
            {t(block === "lost" ? "control.reconnect" : "common.connect")}
          </button>
        ) : null}
        {block === "quarantined" ? (
          <button
            type="button"
            className="btn sm"
            disabled={actions.isPending("recover")}
            onClick={() => void actions.call("recover", () => api.cellRecoverDevice(id))}
          >
            {actions.isPending("recover") ? <Spinner size={12} /> : null}
            {t("control.reconnect")}
          </button>
        ) : null}
      </div>
    </div>
  );
}

/** The robot follows a conveyor (`SYNC`): the belt speed, and its direction on hover. */
function TrackingChip({ velocity }: { velocity: [number, number, number] }) {
  const t = useT();
  const round = (v: number) => Math.round(v * 10) / 10;
  const speed = round(Math.hypot(...velocity));
  const vector = velocity.map(round).join(", ");
  const title = t("control.tracking.title", { vector });
  return (
    <span className="chip accent" tabIndex={0} title={title} aria-label={title}>
      {t("control.tracking.chip", { speed })}
    </span>
  );
}
