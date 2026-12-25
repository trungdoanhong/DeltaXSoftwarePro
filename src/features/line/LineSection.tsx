// Settings → Line control: the PLC door (a PLC runs and stops the cell over Modbus TCP),
// and the inputs that work as Start / Stop buttons and as the watched emergency stop.
// The door belongs to this computer; the buttons are kept with the project.
// OWNER: ui-line.
import { useCallback, useEffect, useId, useRef, useState } from "react";
import { IconAlertTriangle, IconShieldLock } from "@tabler/icons-react";
import { api } from "../../api";
import type { LineInput, LineSettings, LineSetup, LineStatus, Settings } from "../../api/types";
import { errorText } from "../../components/format";
import { doorKey } from "../production/model";
import { useT } from "../../i18n";
import { applyEvents, useApp } from "../../store/app";
import { onCoreEvent } from "../../store/events";
import { ui } from "../../store/ui";
import { Group, Row } from "../settings/parts";
import { CommitNumber } from "../../components/NumberField";
import { LIMITS } from "../settings/limits";
import { Segmented } from "../../components/Segmented";
import { Switch } from "../../components/Switch";
import { Dialog } from "../../components/Dialog";
import { clockTime } from "../../components/platform";
import { PLC_MAP } from "./plcMap";
import { knownSignals } from "./signals";
import "./line.css";

type Button = "start" | "stop" | "estop";

/** The setup of the project and what the line reads now; both follow the core's events. */
function useLine() {
  const [setup, setSetup] = useState<LineSetup | null>(null);
  const [status, setStatus] = useState<LineStatus | null>(null);
  const serial = useRef(0);

  const reload = useCallback(() => {
    const ticket = ++serial.current;
    void Promise.all([api.lineSetup(), api.lineStatus()]).then(
      ([nextSetup, nextStatus]) => {
        if (ticket !== serial.current) return;
        setSetup(nextSetup);
        setStatus(nextStatus);
      },
      (e) => ticket === serial.current && ui.toastError(e),
    );
  }, []);

  useEffect(() => {
    reload();
    const off = [onCoreEvent("line", reload), onCoreEvent("project", reload)];
    return () => {
      serial.current++;
      off.forEach((stop) => stop());
    };
  }, [reload]);

  return { setup, status, setSetup, reload };
}

export function LineSection({ settings }: { settings: Settings }) {
  const t = useT();
  const { setup: stored, status, setSetup, reload } = useLine();
  // A damaged setup is chosen as a whole and saved with one button: saving a single row would
  // unlock the cell while its emergency stop is still missing.
  const damaged = !!status?.setupProblem;
  const [draft, setDraft] = useState<LineSetup | null>(null);
  const setup = damaged ? (draft ?? stored) : stored;
  useEffect(() => {
    if (!damaged) setDraft(null);
  }, [damaged]);
  const lock = useApp((s) => s.cell.interlock ?? null);
  const [busy, setBusy] = useState(false);
  const [confirm, setConfirm] = useState(false);
  const line = settings.line;
  const devices = useApp((s) => s.devices);
  const order = useApp((s) => s.deviceOrder);
  const profiles = useApp((s) => s.profiles);
  const known = knownSignals(
    order.map((device) => devices[device]).filter(Boolean),
    profiles,
  );

  const changeDoor = async (next: LineSettings) => {
    setBusy(true);
    try {
      const saved = await api.setLineSettings(next);
      applyEvents([{ kind: "settings", settings: saved }]);
      reload();
    } catch (e) {
      ui.toastError(e);
    } finally {
      setBusy(false);
    }
  };

  const changeSetup = async (next: LineSetup): Promise<boolean> => {
    setBusy(true);
    try {
      setSetup(await api.setLineSetup(next));
      reload();
      return true;
    } catch (e) {
      ui.toastError(e);
      return false;
    } finally {
      setBusy(false);
    }
  };

  const editSetup = async (next: LineSetup): Promise<boolean> => {
    if (!damaged) return changeSetup(next);
    setDraft(next);
    return true;
  };

  const door = !line.plcDoor ? "off" : status?.plcError ? "error" : status?.plcListening ? "running" : "starting";

  return (
    <>
      <h3 className="set-h">{t("settings.line")}</h3>
      <p className="set-p">{t("line.intro")}</p>

      <Group title={t("line.plc")}>
        <Row label={t("line.plc.enable")} hint={t("line.plc.enable.hint")}>
          <Switch
            warn
            label={t("line.plc.enable")}
            checked={line.plcDoor}
            disabled={busy}
            onChange={(on) => {
              // Letting something else run the cell is confirmed; closing the door never is.
              if (on) setConfirm(true);
              else void changeDoor({ ...line, plcDoor: false });
            }}
          />
        </Row>
        <Row label={t("line.plc.status")}>
          <span className={`set-status is-${door}`}>
            <span className="set-status-dot" aria-hidden />
            {door === "error"
              ? t("line.plc.status.error", { error: status?.plcError ?? "" })
              : t(`line.plc.status.${door}`, { port: status?.plcPort ?? line.plcPort })}
          </span>
        </Row>
        <Row label={t("line.plc.port")} hint={t("line.plc.port.hint")} htmlFor="set-line-port">
          <CommitNumber
            id="set-line-port"
            value={line.plcPort}
            {...LIMITS.port}
            integer
            disabled={busy}
            onCommit={(plcPort) => void changeDoor({ ...line, plcPort })}
          />
        </Row>
        <Row label={t("line.plc.onlyFrom")} hint={t("line.plc.onlyFrom.hint")} htmlFor="set-line-from">
          <TextField
            id="set-line-from"
            value={line.plcOnlyFrom ?? ""}
            placeholder={t("line.plc.onlyFrom.any")}
            disabled={busy}
            onCommit={(text) => void changeDoor({ ...line, plcOnlyFrom: text || null })}
          />
        </Row>
        {line.plcDoor && (
          <Row label={t("line.plc.clients")}>
            <span className="selectable">
              {status && status.plcClients.length > 0 ? status.plcClients.join(", ") : t("line.plc.clients.none")}
            </span>
          </Row>
        )}
        <details className="ln-map">
          <summary>{t("line.map")}</summary>
          <p className="set-row-hint">{t("line.map.intro")}</p>
          <table className="ln-table ln-map-table">
            <thead>
              <tr>
                <th>{t("line.map.col.area")}</th>
                <th>{t("line.map.col.address")}</th>
                <th>{t("line.map.col.what")}</th>
              </tr>
            </thead>
            <tbody>
              {PLC_MAP.map((row) => (
                <tr key={`${row.area}:${row.address}`}>
                  <td>{t(`line.map.area.${row.area}`)}</td>
                  <td className="mono">{row.address}</td>
                  <td>{t(`line.map.${row.what}`)}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </details>
      </Group>

      <Group title={t("line.buttons")}>
        <p className="set-row-hint ln-group-hint">{t("line.buttons.hint")}</p>
        {known.length === 0 ? <p className="set-row-hint ln-group-hint">{t("line.signal.noneKnown")}</p> : null}
        {!setup ? (
          <div className="muted set-off-hint">{t("common.loading")}</div>
        ) : (
          <>
            {(["start", "stop", "estop"] as Button[]).map((button) => (
              <SignalRow
                key={button}
                button={button}
                signal={setup[button]}
                known={known}
                input={status?.[button] ?? null}
                estopOkHigh={setup.estopOkHigh}
                disabled={busy}
                onCommit={(signal) => editSetup({ ...setup, [button]: signal })}
              />
            ))}
            {setup.estop && (
              <Row label={t("line.estop.contact")} hint={t("line.estop.contact.hint")}>
                <Segmented<"closed" | "open">
                  label={t("line.estop.contact")}
                  value={setup.estopOkHigh ? "closed" : "open"}
                  options={[
                    { value: "closed", label: t("line.estop.contact.closed") },
                    { value: "open", label: t("line.estop.contact.open") },
                  ]}
                  onChange={(value) => {
                    if (!busy) void editSetup({ ...setup, estopOkHigh: value === "closed" });
                  }}
                />
              </Row>
            )}
            {damaged ? (
              <div className="ws-note bad set-note" role="alert">
                <IconAlertTriangle size={16} aria-hidden />
                <div>
                  <p>{t("line.setup.damaged")}</p>
                  <button type="button" className="btn sm" disabled={busy} onClick={() => void changeSetup(setup)}>
                    {t("line.setup.save")}
                  </button>
                </div>
              </div>
            ) : lock ? (
              <div className="ws-note bad set-note" role="alert">
                <IconAlertTriangle size={16} aria-hidden />
                <div>{t(`control.banner.${lock.reason}`)}</div>
              </div>
            ) : null}
          </>
        )}
        <div className="ws-note warn set-note">
          <IconShieldLock size={16} aria-hidden />
          <div>{t("line.estop.notSafety")}</div>
        </div>
      </Group>

      <Group title={t("line.commands")}>
        {!status || status.commands.length === 0 ? (
          <div className="set-row-hint set-off-hint">{t("line.commands.none")}</div>
        ) : (
          <ul className="ln-commands">
            {status.commands.map((command, index) => (
              <li key={`${command.at}:${index}`} className={command.error ? "is-refused" : undefined}>
                <span className="mono">{clockTime(command.at)}</span>
                <span>{t(doorKey(command.door))}</span>
                <span className="mono">{command.what}</span>
                <span className="ln-command-result">
                  {command.error ? t("line.commands.refused", { reason: errorText(command.error, t) }) : t("line.commands.done")}
                </span>
              </li>
            ))}
          </ul>
        )}
      </Group>

      <Dialog
        open={confirm}
        title={t("line.plc.confirm.title")}
        onClose={() => setConfirm(false)}
        strict
        width={440}
        footer={
          <>
            <button type="button" className="btn" data-autofocus onClick={() => setConfirm(false)}>
              {t("common.cancel")}
            </button>
            <button
              type="button"
              className="btn primary"
              onClick={() => {
                setConfirm(false);
                void changeDoor({ ...line, plcDoor: true });
              }}
            >
              {t("line.plc.confirm.yes")}
            </button>
          </>
        }
      >
        <p>{t("line.plc.confirm.body", { port: line.plcPort })}</p>
        <p className="muted">{t("line.plc.confirm.network")}</p>
      </Dialog>
    </>
  );
}

/** One button: the signal it listens to, and what that signal reads now. */
function SignalRow({
  button,
  signal,
  known,
  input,
  estopOkHigh,
  disabled,
  onCommit,
}: {
  button: Button;
  signal: string | null;
  /** Every input the project's devices offer. */
  known: string[];
  input: LineInput | null;
  estopOkHigh: boolean;
  disabled: boolean;
  onCommit(signal: string | null): Promise<boolean>;
}) {
  const t = useT();
  const id = useId();
  let now: string | null = null;
  let bad = false;
  if (signal && input) {
    if (input.value === null) {
      now = t("line.signal.unreadable", { problem: input.problem ?? "" });
      bad = true;
    } else if (button === "estop") {
      const pressed = (input.value !== 0) !== estopOkHigh;
      now = t(pressed ? "line.signal.estop.pressed" : "line.signal.estop.ok", { value: input.value });
      bad = pressed;
    } else {
      now = t("line.signal.now", { value: input.value });
    }
  }

  return (
    <Row label={t(`line.${button}`)} hint={t(`line.${button}.hint`)} htmlFor={id}>
      <div className="ln-signal">
        {/* A list, not a text: the inputs of the project's devices are all there is to listen to. */}
        <select
          id={id}
          className="select mono"
          value={signal ?? ""}
          disabled={disabled}
          onChange={(e) => void onCommit(e.target.value || null)}
        >
          <option value="">{t("line.signal.none")}</option>
          {known.map((name) => (
            <option key={name} value={name}>
              {name}
            </option>
          ))}
          {signal && !known.includes(signal) ? <option value={signal}>{t("line.signal.missing", { name: signal })}</option> : null}
        </select>
        {now && <div className={`ln-signal-now${bad ? " is-bad" : ""}`}>{now}</div>}
      </div>
    </Row>
  );
}

/** A text that is saved when the field is left or Enter is pressed. */
function TextField({
  id,
  value,
  placeholder,
  mono,
  disabled,
  onCommit,
}: {
  id: string;
  value: string;
  placeholder?: string;
  mono?: boolean;
  disabled?: boolean;
  onCommit(text: string): void;
}) {
  const [text, setText] = useState(value);
  const editing = useRef(false);
  useEffect(() => {
    if (!editing.current) setText(value);
  }, [value]);
  const commit = () => {
    const next = text.trim();
    if (next !== value) onCommit(next);
    else setText(value);
  };
  return (
    <input
      id={id}
      className={`input ln-text-field${mono ? " mono" : ""}`}
      value={text}
      placeholder={placeholder}
      autoComplete="off"
      spellCheck={false}
      disabled={disabled}
      onChange={(e) => setText(e.target.value)}
      onFocus={() => {
        editing.current = true;
      }}
      onBlur={() => {
        editing.current = false;
        commit();
      }}
      onKeyDown={(e) => {
        if (e.key === "Enter") commit();
      }}
    />
  );
}
