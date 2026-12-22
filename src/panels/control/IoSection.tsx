// One panel for the controller and its independently addressed tool flange.
import { useState } from "react";
import { elbotCalibration } from "../../api";
import { OutputMode } from "./OutputMode";
import { Address, IoNames, PinMap, pinAddress } from "./IoNames";
import type { DeviceInfo, IoPoint, RobotState } from "../../api/types";
import { NumberField } from "../../components/NumberField";
import { Segmented } from "../../components/Segmented";
import { formatPlain, inRange } from "../../components/format";
import { useT } from "../../i18n";
import type { DeviceActions } from "./useDeviceActions";

interface WriteProps {
  reason: string | null;
  actions: DeviceActions;
}

function DigitalOutputs({ points, flange, reason, actions }: WriteProps & { points: IoPoint[]; flange?: boolean }) {
  const t = useT();
  return (
    <div className="ctl-io-list">
      {points.map(point => {
        const { index, value } = point;
        const address = pinAddress(point, false, flange);
        const key = `out-${address}`;
        return (
          <div key={key} className="ctl-io-row">
            <Address name={address} title={t("control.io.kind.digitalOut", { n: index })} />
            <Segmented
              label={t("control.io.output", { name: address })}
              options={[{ value: "on", label: t("common.on") }, { value: "off", label: t("common.off") }]}
              value={value == null ? null : value ? "on" : "off"}
              disabled={reason != null || actions.isPending(key)}
              title={reason ?? undefined}
              onChange={(next) => void actions.run(key, flange
                ? { type: "setFlangeOutput", index, on: next === "on" }
                : { type: "setOutput", index, analog: false, value: next === "on" ? 1 : 0 })}
            />
          </div>
        );
      })}
    </div>
  );
}

function Inputs({ points, flange }: { points: IoPoint[]; flange?: boolean }) {
  const t = useT();
  return (
    <div className="ctl-io-inputs">
      {points.map(point => {
        const { analog, index, value } = point;
        const name = pinAddress(point, true, flange);
        return (
          <span key={name} className="ctl-io-input" data-on={!analog && !!value} data-known={value != null}
            title={t(analog ? "control.io.kind.analogIn" : "control.io.kind.digitalIn", { n: index })}>
            <Address name={name} />
            <span className="mono">{value == null ? "—" : formatPlain(value)}</span>
          </span>
        );
      })}
    </div>
  );
}

function Level({ point, bits, reason, actions, elbot }: WriteProps & { point: IoPoint; bits: number; elbot: boolean }) {
  const t = useT();
  const [draft, setDraft] = useState<number | null>(null);
  const name = pinAddress(point, false);
  const key = `out-${name}`;
  const max = 2 ** bits - 1;
  const blocked = reason != null || actions.isPending(key);
  const valid = draft != null && inRange(draft, 0, max) && (!elbot || Number.isInteger(draft));
  const send = async (value: number) => {
    if (blocked) return;
    const sent = await actions.run(key, bits === 16
      ? { type: "setOutput16", index: point.index, value }
      : { type: "setOutput", analog: true, index: point.index, value });
    if (sent) setDraft(null);
  };
  const last = point.word16 ?? point.value;
  const range = `0–${max}`;
  return (
    <div className="ctl-io-level">
      <div className="ctl-io-row">
        <Address name={name} title={elbot ? range : t("control.io.kind.pwm", { n: point.index })}>
          {!elbot && <span className="ctl-io-kind">PWM</span>}
        </Address>
        <NumberField
          label={t("control.io.pwm", { name })}
          value={draft}
          onChange={setDraft}
          onEnter={() => { if (valid) void send(draft); }}
          min={0}
          max={max}
          integer={elbot}
          placeholder={range}
          title={range}
          disabled={blocked}
          width="84px"
        />
        <button className="btn sm" type="button" disabled={blocked || !valid} title={reason ?? undefined}
          onClick={() => { if (valid) void send(draft); }}>{t("control.io.set")}</button>
        {elbot && (
          <button className="btn sm" type="button" disabled={blocked} title={reason ?? t("control.io.reset", { name })}
            aria-label={t("control.io.reset", { name })} onClick={() => void send(0)}>{t("control.io.zero")}</button>
        )}
      </div>
      <span className="ctl-field-note">{t("control.io.last")} · <span className="mono">
        {last == null ? "—" : last === 0 ? "0" : `${formatPlain(last)} / ${point.word16 == null ? 255 : 65535}`}
      </span></span>
    </div>
  );
}

interface Props extends WriteProps {
  device?: DeviceInfo;
  robot: RobotState;
  elbot: boolean;
  readReason: string | null;
}

export function IoSection({ device, robot, elbot, readReason, ...write }: Props) {
  const t = useT();
  const [bits, setBits] = useState(8);
  const [modeBusy, setModeBusy] = useState(false);
  const modePanel = device && elbot && device.connection === "connected" ? elbotCalibration : null;
  const outputs = modePanel && modeBusy ? { ...write, reason: t("control.io.mode.busy") } : write;
  const digital = robot.outputs.filter((p) => !p.analog);
  const levels = robot.outputs.filter((p) => p.analog);
  return (
    <IoNames.Provider value={device?.config.options.ioNames ?? {}}>
      <div className="ctl-section ctl-io">
        {device && elbot && <PinMap device={device} robot={robot} />}
        {digital.length > 0 && (
          <div className="ctl-io-group">
            <h4>{t(elbot ? "control.io.controller" : "control.io.outputs")}</h4>
            {modePanel && device && (
              <OutputMode key={device.config.id} device={device} robot={robot} remote={modePanel}
                reason={write.reason} setBusy={setModeBusy} />
            )}
            <DigitalOutputs points={digital} {...outputs} />
          </div>
        )}
        {levels.length > 0 && (
          <div className="ctl-io-group">
            {elbot && <>
              <div className="ctl-io-head">
                <h4>{t("control.io.levels")} · PWM</h4>
                <Segmented label={t("control.io.bits")} value={bits} onChange={setBits}
                  options={[{ value: 8, label: "8 bit" }, { value: 16, label: "16 bit" }]} />
              </div>
              <div className="ctl-field-note">{t("control.io.dac", { max: 2 ** bits - 1 })}</div>
            </>}
            <div className="ctl-io-list" data-wide={elbot}>
              {levels.map((point) => (
                <Level key={`${bits}-${point.index}`} point={point} bits={bits} elbot={elbot} {...outputs} />
              ))}
            </div>
          </div>
        )}
        {robot.inputs.length > 0 && (
          <div className="ctl-io-group">
            <div className="ctl-io-head">
              <h4>{t("control.io.inputs")}</h4>
              <button type="button" className="btn sm"
                disabled={readReason != null || write.actions.isPending("readInputs")}
                title={readReason ?? undefined}
                onClick={() => void write.actions.run("readInputs", { type: "readInputs" })}>
                {t(elbot ? "control.io.readAll" : "control.io.read")}
              </button>
            </div>
            <Inputs points={robot.inputs.filter((p) => !p.analog)} />
            {robot.inputs.some((p) => p.analog) && <Inputs points={robot.inputs.filter((p) => p.analog)} />}
            {robot.inputs.every((p) => p.value == null) && <div className="ctl-field-note">{t("control.io.notRead")}</div>}
            {elbot && <div className="ctl-field-note">{t("control.io.monitor")}</div>}
          </div>
        )}
        {!!robot.flangeOutputs?.length && (
          <div className="ctl-io-group">
            <h4>{t("control.io.flange")}</h4>
            <DigitalOutputs points={robot.flangeOutputs} flange {...write} />
            <Inputs points={robot.flangeInputs ?? []} flange />
          </div>
        )}
        {elbot && !device && <div className="ctl-field-note">{t("control.io.commanded")}</div>}
      </div>
    </IoNames.Provider>
  );
}
