// The signal table of a PLC or I/O module: a name for every address the cell uses. Saved
// with the device in the project; a connected device reads the new table at once.
// OWNER: ui-line.
import { useId, useState } from "react";
import { IconInfoCircle, IconPlus, IconTrash } from "@tabler/icons-react";
import { api } from "../../api";
import { toApiError } from "../../api/errors";
import type { ApiError, DeviceInfo, SignalArea, SignalData } from "../../api/types";
import { useT } from "../../i18n";
import { ui } from "../../store/ui";
import { Dialog } from "../../components/Dialog";
import {
  AREAS,
  MAX_SIGNALS,
  POLL_MS,
  REGISTER_DATA,
  hasWideSignal,
  isBitArea,
  newRow,
  parsePollMs,
  rowProblem,
  toRows,
  toTable,
  type SignalRow,
} from "./signals";
import "./line.css";

export function SignalsDialog({ device, onClose }: { device: DeviceInfo; onClose(): void }) {
  const t = useT();
  const pollId = useId();
  const table = device.config.options.signals;
  const [rows, setRows] = useState<SignalRow[]>(() => toRows(table));
  const [poll, setPoll] = useState(String(table?.pollMs ?? POLL_MS.usual));
  const [lowWordFirst, setLowWordFirst] = useState(table?.lowWordFirst ?? false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<ApiError | null>(null);
  /** Rows are only marked wrong once the user tried to save or left them. */
  const [checked, setChecked] = useState<ReadonlySet<number>>(() => new Set());
  const [tried, setTried] = useState(false);

  const id = device.config.id;
  const next = toTable(rows, poll, lowWordFirst);
  const pollOk = parsePollMs(poll) !== null;
  const firstWrong = rows.find((row) => (tried || checked.has(row.key)) && rowProblem(row, rows) !== null);
  const wide = hasWideSignal(rows);

  const patch = (key: number, change: Partial<SignalRow>) => {
    setRows((list) => list.map((row) => (row.key === key ? { ...row, ...change } : row)));
    setError(null);
  };
  const leave = (key: number) => setChecked((set) => new Set(set).add(key));

  const save = async () => {
    setTried(true);
    if (busy || !next) return;
    setBusy(true);
    setError(null);
    try {
      await api.setDeviceSignals(id, next);
      ui.toast("success", t("signals.saved", { name: device.config.name }));
      onClose();
    } catch (e) {
      setError(toApiError(e));
      setBusy(false);
    }
  };

  return (
    <Dialog
      open
      title={t("signals.title", { name: device.config.name })}
      onClose={onClose}
      busy={busy}
      strict
      width={720}
      className="ln-signals"
      footer={
        <>
          <button type="button" className="btn" onClick={onClose} disabled={busy}>
            {t("common.cancel")}
          </button>
          <button type="button" className="btn primary" onClick={() => void save()} disabled={busy || (tried && !next)}>
            {t("common.save")}
          </button>
        </>
      }
    >
      <p className="ln-intro">{t("signals.intro", { read: `#${id}.PartReady`, write: `${id} Gripper=1` })}</p>
      {rows.length === 0 ? (
        <div className="ln-empty">{t("signals.none")}</div>
      ) : (
        <div className="ln-table-scroll">
          <table className="ln-table">
            <thead>
              <tr>
                <th>{t("signals.col.name")}</th>
                <th>{t("signals.col.area")}</th>
                <th>{t("signals.col.address")}</th>
                <th>{t("signals.col.data")}</th>
                <th>{t("signals.col.scale")}</th>
                <th aria-label={t("signals.remove")} />
              </tr>
            </thead>
            <tbody>
              {rows.map((row, index) => {
                const bit = isBitArea(row.area);
                const wrong = (tried || checked.has(row.key)) && rowProblem(row, rows) !== null;
                return (
                  <tr key={row.key} className={wrong ? "is-wrong" : undefined} onBlur={() => leave(row.key)}>
                    <td>
                      <input
                        className="input mono"
                        value={row.name}
                        placeholder="PartReady"
                        maxLength={32}
                        autoComplete="off"
                        spellCheck={false}
                        data-autofocus={index === rows.length - 1 && row.name === "" ? "" : undefined}
                        aria-label={t("signals.col.name")}
                        aria-invalid={wrong}
                        disabled={busy}
                        onChange={(e) => patch(row.key, { name: e.target.value })}
                      />
                    </td>
                    <td>
                      <select
                        className="select"
                        value={row.area}
                        aria-label={t("signals.col.area")}
                        disabled={busy}
                        onChange={(e) => patch(row.key, { area: e.target.value as SignalArea })}
                      >
                        {AREAS.map((area) => (
                          <option key={area} value={area}>
                            {t(`signals.area.${area}`)}
                          </option>
                        ))}
                      </select>
                    </td>
                    <td>
                      <input
                        className="input ln-address"
                        inputMode="numeric"
                        value={row.address}
                        autoComplete="off"
                        aria-label={t("signals.col.address")}
                        disabled={busy}
                        onChange={(e) => patch(row.key, { address: e.target.value })}
                      />
                    </td>
                    <td>
                      {bit ? (
                        <span className="muted">{t("signals.data.bit")}</span>
                      ) : (
                        <select
                          className="select"
                          value={row.data}
                          aria-label={t("signals.col.data")}
                          disabled={busy}
                          onChange={(e) => patch(row.key, { data: e.target.value as SignalData })}
                        >
                          {REGISTER_DATA.map((data) => (
                            <option key={data} value={data}>
                              {t(`signals.data.${data}`)}
                            </option>
                          ))}
                        </select>
                      )}
                    </td>
                    <td>
                      {bit ? (
                        <span className="muted">—</span>
                      ) : (
                        <input
                          className="input ln-scale"
                          inputMode="decimal"
                          value={row.scale}
                          placeholder="1"
                          autoComplete="off"
                          aria-label={t("signals.col.scale")}
                          disabled={busy}
                          onChange={(e) => patch(row.key, { scale: e.target.value })}
                        />
                      )}
                    </td>
                    <td>
                      <button
                        type="button"
                        className="ws-icon-btn"
                        title={t("signals.remove")}
                        aria-label={`${t("signals.remove")} ${row.name}`}
                        disabled={busy}
                        onClick={() => {
                          setRows((list) => list.filter((other) => other.key !== row.key));
                          setError(null);
                        }}
                      >
                        <IconTrash size={14} />
                      </button>
                    </td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        </div>
      )}
      {firstWrong && (
        <div className="ws-field-error" role="alert">
          {firstWrong.name.trim() ? `${firstWrong.name.trim()}: ` : ""}
          {t(rowProblem(firstWrong, rows) ?? "")}
        </div>
      )}
      <div className="ln-table-foot">
        <button
          type="button"
          className="btn sm"
          disabled={busy || rows.length >= MAX_SIGNALS}
          onClick={() => setRows((list) => [...list, newRow(list)])}
        >
          <IconPlus size={13} aria-hidden />
          {t("signals.add")}
        </button>
        <span className="ln-foot-fields">
          <label htmlFor={pollId}>{t("signals.poll")}</label>
          <input
            id={pollId}
            className="input ln-poll"
            inputMode="numeric"
            value={poll}
            autoComplete="off"
            aria-invalid={!pollOk}
            disabled={busy}
            onChange={(e) => setPoll(e.target.value)}
          />
          <span className="muted">ms</span>
          {wide && (
            <label className="ln-check">
              <input type="checkbox" checked={lowWordFirst} disabled={busy} onChange={(e) => setLowWordFirst(e.target.checked)} />
              {t("signals.lowWordFirst")}
            </label>
          )}
        </span>
      </div>
      {!pollOk && <div className="ws-field-error">{t("signals.error.poll", POLL_MS)}</div>}
      <div className="ws-note ln-note">
        <IconInfoCircle size={16} aria-hidden />
        <div>{t("signals.addressNote")}</div>
      </div>
      {error && (
        <div className="ws-field-error" role="alert">
          {error.message}
        </div>
      )}
    </Dialog>
  );
}
