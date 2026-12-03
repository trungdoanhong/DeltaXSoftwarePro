// Controls for the devices that are not robots: conveyor, encoder, slider, and the hint
// shown for a generic device. OWNER: ui-core.
import {
  IconHome,
  IconPlayerPlayFilled,
  IconPlayerStopFilled,
  IconRefresh,
  IconTerminal2,
} from "@tabler/icons-react";
import { useEffect, useState } from "react";
import { api } from "../../api";
import type {
  CellState,
  ConveyorMode,
  ConveyorState,
  DeviceInfo,
  EncoderState,
  ProfileInfo,
  Settings,
  SliderState,
} from "../../api/types";
import { Collapsible } from "../../components/Collapsible";
import { NumberField } from "../../components/NumberField";
import { Segmented } from "../../components/Segmented";
import { Spinner } from "../../components/Spinner";
import { formatCoord, formatPlain, formatTime, inRange } from "../../components/format";
import { useT } from "../../i18n";
import { openPanel } from "../../workspace/panels";
import { deviceBlock, motionBlock, readBlock } from "./guard";
import type { DeviceActions } from "./useDeviceActions";

interface CommonProps {
  device: DeviceInfo;
  profile: ProfileInfo;
  cell: CellState;
  actions: DeviceActions;
}

function Readout({ label, value, unit }: { label: string; value: string; unit?: string }) {
  return (
    <div className="ctl-readout">
      <span className="label">{label}</span>
      <span className="ctl-readout-value selectable">
        {value}
        {unit ? <span className="ctl-unit">{unit}</span> : null}
      </span>
    </div>
  );
}

// ── conveyor ──

export function ConveyorControl({ device, profile, cell, actions, conveyor }: CommonProps & { conveyor: ConveyorState }) {
  const t = useT();
  const id = device.config.id;
  const block = deviceBlock(device, cell);
  const reason = block ? t(`control.block.${block}`) : null;
  const maxSpeed = profile.motion?.max.feed ?? undefined;
  const [speed, setSpeed] = useState<number | null>(profile.motion?.default.feed ?? 50);
  const [position, setPosition] = useState<number | null>(null);
  const [moveSpeed, setMoveSpeed] = useState<number | null>(null);

  const speedOk = speed != null && speed > 0 && inRange(speed, 0, maxSpeed);
  const moveOk = position != null && (moveSpeed == null || (moveSpeed > 0 && inRange(moveSpeed, 0, maxSpeed)));
  const modes = profile.conveyorModes.filter((m) => m !== "unknown");
  const run = (direction: 1 | -1) => {
    if (speedOk && !reason) void actions.run("run", { type: "conveyorRun", speed: direction * speed });
  };
  const move = () => {
    if (moveOk && !reason) void actions.run("moveTo", { type: "conveyorMoveTo", position, speed: moveSpeed });
  };

  return (
    <div className="ctl-simple">
      <section className="ctl-readouts">
        <Readout
          label={t("control.conveyor.mode")}
          value={t(`control.conveyor.mode.${conveyor.mode}`)}
        />
        <Readout
          label={t("control.conveyor.speed")}
          value={conveyor.speed != null ? formatPlain(conveyor.speed, 1) : "—"}
          unit="mm/s"
        />
        <Readout
          label={t("control.conveyor.position")}
          value={conveyor.position != null ? formatCoord(conveyor.position, 1) : "—"}
          unit="mm"
        />
        {conveyor.running ? (
          <span className="chip accent">
            <Spinner size={11} />
            {t("control.conveyor.running")}
          </span>
        ) : null}
      </section>

      <section className="ctl-block">
        <div className="ctl-block-title">
          <h3>{t("control.conveyor.runTitle")}</h3>
        </div>
        <div className="ctl-line">
          <div className="ctl-field">
            <label className="label" htmlFor={`${id}-speed`}>
              {t("control.conveyor.speed")}
            </label>
            <NumberField
              id={`${id}-speed`}
              label={t("control.conveyor.speed")}
              value={speed}
              onChange={setSpeed}
              onEnter={() => run(1)}
              min={0}
              max={maxSpeed}
              unit="mm/s"
              width="112px"
              title={maxSpeed != null ? t("control.rangeUpTo", { max: formatPlain(maxSpeed) }) : undefined}
            />
          </div>
          <button
            type="button"
            className="btn primary"
            disabled={reason != null || !speedOk || actions.isPending("run")}
            title={reason ?? undefined}
            onClick={() => run(1)}
          >
            <IconPlayerPlayFilled size={14} aria-hidden />
            {t("control.conveyor.forward")}
          </button>
          <button
            type="button"
            className="btn"
            disabled={reason != null || !speedOk || actions.isPending("run")}
            title={reason ?? undefined}
            onClick={() => run(-1)}
          >
            {t("control.conveyor.reverse")}
          </button>
          <button
            type="button"
            className="btn"
            disabled={device.connection !== "connected"}
            onClick={() => void actions.call("stop", () => api.stopDevice(id))}
          >
            <IconPlayerStopFilled size={14} aria-hidden />
            {t("common.stop")}
          </button>
        </div>
      </section>

      <Collapsible id={`${id}.conveyor.move`} title={t("control.conveyor.moveTitle")}>
        <div className="ctl-section">
          <div className="ctl-line">
            <div className="ctl-field">
              <label className="label" htmlFor={`${id}-pos`}>
                {t("control.conveyor.target")}
              </label>
              <NumberField
                id={`${id}-pos`}
                label={t("control.conveyor.target")}
                value={position}
                onChange={setPosition}
                onEnter={move}
                unit="mm"
                width="112px"
              />
            </div>
            <div className="ctl-field">
              <label className="label" htmlFor={`${id}-pos-speed`}>
                {t("control.conveyor.speed")}
              </label>
              <NumberField
                id={`${id}-pos-speed`}
                label={t("control.conveyor.speed")}
                value={moveSpeed}
                onChange={setMoveSpeed}
                onEnter={move}
                min={0}
                max={maxSpeed}
                unit="mm/s"
                width="112px"
                placeholder="—"
              />
            </div>
            <button
              type="button"
              className="btn primary"
              disabled={reason != null || !moveOk || actions.isPending("moveTo")}
              title={reason ?? undefined}
              onClick={move}
            >
              {t("control.conveyor.move")}
            </button>
          </div>
          <p className="ctl-foot-note">{t("control.conveyor.moveHint")}</p>
        </div>
      </Collapsible>

      {modes.length ? (
        <Collapsible
          id={`${id}.conveyor.mode`}
          title={t("control.conveyor.modeTitle")}
          hint={t(`control.conveyor.mode.${conveyor.mode}`)}
        >
          <div className="ctl-section">
            <Segmented<ConveyorMode>
              label={t("control.conveyor.modeTitle")}
              options={modes.map((mode) => ({
                value: mode,
                label: t(`control.conveyor.mode.${mode}`),
                title: t(`control.conveyor.modeHint.${mode}`),
              }))}
              value={conveyor.mode}
              disabled={reason != null || actions.isPending("mode")}
              title={reason ?? undefined}
              onChange={(mode) => void actions.run("mode", { type: "conveyorSetMode", mode })}
            />
            <p className="ctl-foot-note">{t("control.conveyor.modeNote")}</p>
          </div>
        </Collapsible>
      ) : null}
    </div>
  );
}

// ── encoder ──

export function EncoderControl({ device, cell, actions, encoder }: CommonProps & { encoder: EncoderState }) {
  const t = useT();
  const id = device.config.id;
  const block = deviceBlock(device, cell);
  const reason = block ? t(`control.block.${block}`) : null;
  const readBlocked = readBlock(block);
  const readReason = readBlocked ? t(`control.block.${readBlocked}`) : null;
  const [interval, setIntervalMs] = useState<number | null>(encoder.autoReportMs || 100);
  useEffect(() => {
    if (encoder.autoReportMs) setIntervalMs(encoder.autoReportMs);
  }, [encoder.autoReportMs]);
  const reporting = (encoder.autoReportMs ?? 0) > 0;
  const intervalOk = interval != null && inRange(interval, 10, 60000);

  return (
    <div className="ctl-simple">
      <section className="ctl-readouts">
        <Readout
          label={t("control.encoder.position")}
          value={encoder.position != null ? formatCoord(encoder.position) : "—"}
          unit="mm"
        />
        <span className="ctl-foot-note">
          {encoder.updatedAt != null
            ? t("control.encoder.updated", { time: formatTime(encoder.updatedAt, false) })
            : t("control.encoder.never")}
        </span>
        {reporting ? (
          <span className="chip accent">{t("control.encoder.reporting", { ms: encoder.autoReportMs ?? 0 })}</span>
        ) : null}
      </section>

      <section className="ctl-block">
        <div className="ctl-line">
          <button
            type="button"
            className="btn primary"
            disabled={readReason != null || actions.isPending("read")}
            title={readReason ?? undefined}
            onClick={() => void actions.run("read", { type: "encoderRead" })}
          >
            <IconRefresh size={15} aria-hidden />
            {t("control.encoder.read")}
          </button>
          <button
            type="button"
            className="btn"
            disabled={reason != null || actions.isPending("reset")}
            title={reason ?? t("control.encoder.resetHint")}
            onClick={() => void actions.run("reset", { type: "encoderReset" })}
          >
            {t("control.encoder.reset")}
          </button>
        </div>
      </section>

      <Collapsible
        id={`${id}.encoder.auto`}
        title={t("control.encoder.autoTitle")}
        hint={reporting ? `${encoder.autoReportMs} ms` : t("common.off")}
      >
        <div className="ctl-section">
          <div className="ctl-line">
            <div className="ctl-field">
              <label className="label" htmlFor={`${id}-interval`}>
                {t("control.encoder.interval")}
              </label>
              <NumberField
                id={`${id}-interval`}
                label={t("control.encoder.interval")}
                value={interval}
                onChange={setIntervalMs}
                min={10}
                max={60000}
                unit="ms"
                width="112px"
                title={t("control.range", { min: 10, max: 60000 })}
              />
            </div>
            <button
              type="button"
              className="btn"
              disabled={reason != null || !intervalOk || actions.isPending("auto")}
              title={reason ?? (intervalOk ? undefined : t("control.range", { min: 10, max: 60000 }))}
              onClick={() => {
                if (interval != null) void actions.run("auto", { type: "encoderAutoReport", intervalMs: interval });
              }}
            >
              {t("control.encoder.start")}
            </button>
            <button
              type="button"
              className="btn"
              disabled={reason != null || !reporting || actions.isPending("auto")}
              title={reason ?? (reporting ? undefined : t("control.encoder.notReporting"))}
              onClick={() => void actions.run("auto", { type: "encoderAutoReport", intervalMs: 0 })}
            >
              {t("control.encoder.stopAuto")}
            </button>
          </div>
          <p className="ctl-foot-note">{t("control.encoder.autoHint")}</p>
        </div>
      </Collapsible>
    </div>
  );
}

// ── slider ──

export function SliderControl({
  device,
  profile,
  cell,
  actions,
  slider,
  settings,
}: CommonProps & { slider: SliderState; settings: Settings }) {
  const t = useT();
  const id = device.config.id;
  const block = deviceBlock(device, cell);
  const reason = block ? t(`control.block.${block}`) : null;
  const moveBlocked = motionBlock(block, slider.homed, settings.safety.requireHome);
  const moveReason = moveBlocked ? t(`control.block.${moveBlocked}`) : null;
  const maxSpeed = profile.motion?.max.feed ?? undefined;
  const maxAccel = profile.motion?.max.accel ?? undefined;
  const [position, setPosition] = useState<number | null>(null);
  const [speed, setSpeed] = useState<number | null>(null);
  const [accel, setAccel] = useState<number | null>(null);

  const homing = slider.homed === "homing" || actions.isPending("home");
  const travel = profile.travel;
  const ok =
    position != null &&
    inRange(position, travel?.min ?? 0, travel?.max) &&
    (speed == null || (speed > 0 && inRange(speed, 0, maxSpeed))) &&
    (accel == null || (accel > 0 && inRange(accel, 0, maxAccel)));
  const move = () => {
    if (ok && !moveReason) void actions.run("moveTo", { type: "sliderMoveTo", position, speed, accel });
  };

  return (
    <div className="ctl-simple">
      <section className="ctl-readouts">
        <Readout
          label={t("control.slider.position")}
          value={slider.position != null ? formatCoord(slider.position, 1) : "—"}
          unit="mm"
        />
        <Readout label={t("control.slider.speed")} value={slider.speed != null ? formatPlain(slider.speed) : "—"} unit="mm/s" />
        {slider.moving ? (
          <span className="chip accent">
            <Spinner size={11} />
            {t("control.moving")}
          </span>
        ) : null}
      </section>

      <section className="ctl-block">
        <div className="ctl-move-top">
          <button
            type="button"
            className={`btn ${moveBlocked === "notHomed" ? "primary" : ""} ctl-home`}
            disabled={reason != null || homing}
            title={reason ?? t("control.slider.homeHint")}
            onClick={() => void actions.run("home", { type: "sliderHome" })}
          >
            {homing ? <Spinner /> : <IconHome size={16} aria-hidden />}
            {t("common.home")}
          </button>
          {moveBlocked === "notHomed" ? <span className="ctl-note">{t("control.slider.homeFirst")}</span> : null}
        </div>
        <div className="ctl-line">
          <div className="ctl-field">
            <label className="label" htmlFor={`${id}-pos`}>
              {t("control.slider.target")}
            </label>
            <NumberField
              id={`${id}-pos`}
              label={t("control.slider.target")}
              value={position}
              onChange={setPosition}
              onEnter={move}
              min={travel?.min ?? 0}
              max={travel?.max}
              unit="mm"
              width="112px"
              disabled={moveReason != null}
              title={travel ? `${formatPlain(travel.min)}–${formatPlain(travel.max)} mm` : undefined}
            />
          </div>
          <button
            type="button"
            className="btn primary"
            disabled={moveReason != null || !ok || actions.isPending("moveTo")}
            title={moveReason ?? undefined}
            onClick={move}
          >
            {t("control.slider.move")}
          </button>
        </div>
      </section>

      <Collapsible id={`${id}.slider.motion`} title={t("control.slider.motionTitle")}>
        <div className="ctl-section">
          <div className="ctl-line">
            <div className="ctl-field">
              <label className="label" htmlFor={`${id}-speed`}>
                {t("control.slider.speed")}
              </label>
              <NumberField
                id={`${id}-speed`}
                label={t("control.slider.speed")}
                value={speed}
                onChange={setSpeed}
                onEnter={move}
                min={0}
                max={maxSpeed}
                unit="mm/s"
                width="112px"
                placeholder={slider.speed != null ? formatPlain(slider.speed) : "—"}
                title={maxSpeed != null ? t("control.rangeUpTo", { max: formatPlain(maxSpeed) }) : undefined}
              />
            </div>
            <div className="ctl-field">
              <label className="label" htmlFor={`${id}-accel`}>
                {t("control.slider.accel")}
              </label>
              <NumberField
                id={`${id}-accel`}
                label={t("control.slider.accel")}
                value={accel}
                onChange={setAccel}
                onEnter={move}
                min={0}
                max={maxAccel}
                unit="mm/s²"
                width="128px"
                placeholder={slider.accel != null ? formatPlain(slider.accel) : "—"}
                title={maxAccel != null ? t("control.rangeUpTo", { max: formatPlain(maxAccel) }) : undefined}
              />
            </div>
          </div>
          <p className="ctl-foot-note">{t("control.slider.motionHint")}</p>
        </div>
      </Collapsible>

      <Collapsible id={`${id}.slider.release`} title={t("control.slider.releaseTitle")}>
        <div className="ctl-section">
          <div className="ctl-section-foot">
            <span className="ctl-foot-note">{t("control.slider.releaseHint")}</span>
            <button
              type="button"
              className="btn sm"
              disabled={reason != null || actions.isPending("release")}
              title={reason ?? undefined}
              onClick={() => void actions.run("release", { type: "sliderRelease" })}
            >
              {t("control.slider.release")}
            </button>
          </div>
        </div>
      </Collapsible>
    </div>
  );
}

// ── generic device ──

export function GenericControl() {
  const t = useT();
  return (
    <div className="ctl-empty">
      <IconTerminal2 size={28} stroke={1.4} aria-hidden />
      <p className="ctl-empty-title">{t("control.generic.title")}</p>
      <p>{t("control.generic.text")}</p>
      <button type="button" className="btn" onClick={() => openPanel("console")}>
        {t("control.generic.openConsole")}
      </button>
    </div>
  );
}
