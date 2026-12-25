// Control panel of a PLC or I/O module (its signals, live, with a switch or a field for
// the ones that can be written) and of a text device (the last line it sent).
// OWNER: ui-line.
import { useState } from "react";
import { parseNumber } from "../../components/format";
import { IconPencil, IconPlugConnected, IconTerminal2 } from "@tabler/icons-react";
import type { CellState, DeviceInfo, SignalDef, TextState } from "../../api/types";
import { useT } from "../../i18n";
import { deviceBlock } from "../../panels/control/guard";
import type { DeviceActions } from "../../panels/control/useDeviceActions";
import { openPanel } from "../../workspace/panels";
import { Switch } from "../../components/Switch";
import { clockTime } from "../../components/platform";
import { SignalsDialog } from "./SignalsDialog";
import { isBitArea, isWritable, valueText } from "./signals";
import "./line.css";

interface Props {
  device: DeviceInfo;
  cell: CellState;
  actions: DeviceActions;
}

export function SignalsControl({ device, cell, actions }: Props) {
  const t = useT();
  const [editing, setEditing] = useState(false);
  const id = device.config.id;
  const signals = device.config.options.signals?.signals ?? [];
  const values = device.state.signals?.values ?? {};
  const block = deviceBlock(device, cell);
  const reason = block ? t(`control.block.${block}`) : null;
  const connected = device.connection === "connected";
  const writable = signals.find((def) => isWritable(def.area));

  if (signals.length === 0) {
    return (
      <div className="ctl-empty">
        <IconPlugConnected size={28} stroke={1.4} aria-hidden />
        <p className="ctl-empty-title">{t("signals.empty.title")}</p>
        <p>{t("signals.empty.text")}</p>
        <button type="button" className="btn primary" onClick={() => setEditing(true)}>
          {t("signals.empty.button")}
        </button>
        {editing && <SignalsDialog device={device} onClose={() => setEditing(false)} />}
      </div>
    );
  }

  return (
    <div className="ln-ctl">
      <div className="ln-ctl-head">
        <span className="label">{t("signals.count", { n: signals.length })}</span>
        {device.config.profile !== "welder-sim" && (
          <button type="button" className="btn ghost sm" onClick={() => setEditing(true)}>
            <IconPencil size={13} aria-hidden />
            {t("signals.edit")}
          </button>
        )}
      </div>
      <ul className="ln-list">
        {signals.map((def) => (
          <SignalLine
            key={def.name}
            def={def}
            value={connected ? values[def.name] : undefined}
            reason={reason}
            actions={actions}
          />
        ))}
      </ul>
      <p className="ln-ctl-hint">
        {writable
          ? t("signals.usage", { read: `#${id}.${signals[0].name}`, write: `${id} ${writable.name}=1` })
          : t("signals.usage.read", { read: `#${id}.${signals[0].name}` })}
      </p>
      {editing && <SignalsDialog device={device} onClose={() => setEditing(false)} />}
    </div>
  );
}

function SignalLine({
  def,
  value,
  reason,
  actions,
}: {
  def: SignalDef;
  value: number | undefined;
  reason: string | null;
  actions: DeviceActions;
}) {
  const t = useT();
  const [text, setText] = useState("");
  const bit = isBitArea(def.area);
  const writable = isWritable(def.area);
  const key = `signal:${def.name}`;
  const pending = actions.isPending(key);
  const typed = parseNumber(text);
  const write = (next: number) => actions.run(key, { type: "writeSignal", name: def.name, value: next });

  return (
    <li className="ln-line">
      <span className="ln-line-name">
        <span className="mono selectable">{def.name}</span>
        <span className="ln-line-where">
          {t(`signals.area.${def.area}`)} {def.address}
        </span>
      </span>
      {bit ? (
        <span className={`ln-bit${value === undefined ? "" : value !== 0 ? " is-on" : " is-off"}`}>
          <span className="ln-bit-dot" aria-hidden />
          {value === undefined ? "—" : t(value !== 0 ? "signals.on" : "signals.off")}
        </span>
      ) : (
        <span className="ln-value mono selectable">{valueText(value)}</span>
      )}
      <span className="ln-line-write" title={reason ?? undefined}>
        {!writable ? (
          <span className="muted">{t("signals.readOnly")}</span>
        ) : bit ? (
          <Switch
            label={t("signals.write", { name: def.name })}
            checked={value !== undefined && value !== 0}
            disabled={reason !== null || pending || value === undefined}
            onChange={(on) => void write(on ? 1 : 0)}
          />
        ) : (
          <>
            <input
              className="input ln-write-input"
              inputMode="decimal"
              value={text}
              placeholder={valueText(value)}
              autoComplete="off"
              aria-label={t("signals.write", { name: def.name })}
              disabled={reason !== null || pending}
              onChange={(e) => setText(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter" && typed !== null) void write(typed).then((ok) => ok && setText(""));
              }}
            />
            <button
              type="button"
              className="btn sm"
              disabled={reason !== null || pending || typed === null}
              onClick={() => typed !== null && void write(typed).then((ok) => ok && setText(""))}
            >
              {t("signals.set")}
            </button>
          </>
        )}
      </span>
    </li>
  );
}

/** A text device (barcode reader, scale…): the last line it sent by itself. */
export function TextControl({ device, text }: { device: DeviceInfo; text: TextState }) {
  const t = useT();
  const id = device.config.id;
  const connected = device.connection === "connected";
  return (
    <div className="ln-ctl">
      <div className="ln-text">
        <span className="label">{t("textDevice.last")}</span>
        <div className="ln-text-line mono selectable">{connected && text.line !== null ? text.line : "—"}</div>
        <div className="ln-text-facts">
          {t("textDevice.count", { n: connected ? text.count : 0 })}
          {connected && text.at !== null ? ` · ${clockTime(text.at)}` : ""}
        </div>
      </div>
      <p className="ln-ctl-hint">
        {t("textDevice.usage", { text: `#${id}.Text`, value: `#${id}.Value`, count: `#${id}.Count` })}
      </p>
      <div className="ln-ctl-head">
        <span />
        <button type="button" className="btn ghost sm" onClick={() => openPanel("console")}>
          <IconTerminal2 size={13} aria-hidden />
          {t("control.generic.openConsole")}
        </button>
      </div>
    </div>
  );
}
