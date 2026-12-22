// One panel for the controller and its independently addressed tool flange.
import { useContext, useState } from "react";
import { IconRefresh } from "@tabler/icons-react";
import { elbotCalibration } from "../../api";
import { OutputMode } from "./OutputMode";
import { Address, IoNames, PinNames } from "./IoNames";
import { ioBank, pinAddress } from "./ioBank";
import type { DeviceInfo, IoPoint, RobotState } from "../../api/types";
import { NumberField } from "../../components/NumberField";
import { Segmented } from "../../components/Segmented";
import { formatPlain, inRange } from "../../components/format";
import { useT } from "../../i18n";
import type { DeviceActions } from "./useDeviceActions";
import "./ElbotIo.css";

interface WriteProps {
  reason: string | null;
  actions: DeviceActions;
}

function DigitalOutputs({ points, flange, reason, actions }: WriteProps & { points: IoPoint[]; flange?: boolean }) {
  const t = useT();
  return (
    <div className="ctl-io-list ctl-io-digital">
      {points.map(point => {
        const { index, value } = point;
        const address = pinAddress(point, false, flange);
        const key = `out-${address}`;
        return (
          <div key={key} className="ctl-io-row" data-known={value != null} data-on={!!value}>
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
  const names = useContext(IoNames);
  const named = points.some(p => names[pinAddress(p, true, flange)]);
  return (
    <div className="ctl-io-inputs" data-analog={points[0]?.analog} data-paired={named || flange}>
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
  const [selected, setSelected] = useState<"T0" | "T1">("T0");
  const hasFlange = elbot && !!(robot.flangeOutputs?.length || robot.flangeInputs?.length);
  // Losing a flange snapshot must never put T0 commands under the same pointer.
  const bank = ioBank(robot, elbot && selected === "T1");
  const { digital, levels, inputs, analog, flange } = bank;
  const busy = !!modePanel && modeBusy;
  const outputs = busy && !flange ? { ...write, reason: t("control.io.mode.busy") } : write;
  const unread = [...inputs, ...analog].every(p => p.value == null);
  const reading = write.actions.isPending("readInputs");
  const levelControls = levels.length > 0 && (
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
  );
  return (
    <IoNames.Provider value={device?.config.options.ioNames ?? {}}>
      <div className="ctl-section ctl-io" data-elbot={elbot}>
        {elbot && <div className="ctl-io-head">
          {hasFlange || flange ? <Segmented<"T0" | "T1"> label={t("control.io.bank")} value={flange ? "T1" : "T0"}
            onChange={setSelected} disabled={busy} options={[
              { value: "T0", label: t("control.io.controller") },
              { value: "T1", label: t("control.io.flange") },
            ]} /> : <strong>{t("control.io.controller")}</strong>}
          {device && <PinNames device={device} bank={bank} disabled={busy || (flange && !hasFlange)} />}
        </div>}
        {flange && !hasFlange && <div className="ctl-field-note">{t("control.io.noFlange")}</div>}
        {/* Keep the Remote mode reader mounted across bank changes. Switching banks never sends M12. */}
        {modePanel && device && <div hidden={flange}>
          <div className="ctl-io-group">
            <OutputMode key={device.config.id} device={device} robot={robot} remote={modePanel}
              reason={write.reason} setBusy={setModeBusy} />
          </div>
        </div>}
        {digital.length > 0 && (
          <div className="ctl-io-group">
            <h4>{t(elbot ? "control.io.digital" : "control.io.outputs")}</h4>
            <DigitalOutputs points={digital} flange={flange} {...outputs} />
            {elbot && <div className="ctl-field-note">{t("control.io.commanded")}</div>}
          </div>
        )}
        {!elbot && levelControls}
        {!!(inputs.length || analog.length) && (
          <div className="ctl-io-group">
            <div className="ctl-io-head">
              <h4>
                {t("control.io.inputs")}
                {elbot && unread && <span className="ctl-io-kind">· {t("control.io.notRead")}</span>}
              </h4>
              <button type="button" className="btn sm" disabled={readReason != null || reading}
                aria-busy={reading} title={readReason ?? undefined}
                onClick={() => void write.actions.run("readInputs", { type: "readInputs" })}>
                {elbot && <IconRefresh size={15} aria-hidden />}
                {t(elbot ? "control.io.readAll" : "control.io.read")}
              </button>
            </div>
            {inputs.length > 0 && <Inputs points={inputs} flange={flange} />}
            {analog.length > 0 && <Inputs points={analog} />}
            {!elbot && unread && <div className="ctl-field-note">{t("control.io.notRead")}</div>}
            {elbot && !flange && <div className="ctl-field-note">{t("control.io.monitor")}</div>}
          </div>
        )}
        {elbot && levelControls}
      </div>
    </IoNames.Provider>
  );
}
