// What the project counts and when its shifts start; also where the history is cleared.
// The core checks everything again. OWNER: ui-production.
import { useEffect, useMemo, useState } from "react";
import { IconPlus, IconTrash } from "@tabler/icons-react";
import { api } from "../../api";
import { toApiError } from "../../api/errors";
import type { ProductionSetup } from "../../api/types";
import { errorText } from "../../components/format";
import { Dialog } from "../../components/Dialog";
import { useT } from "../../i18n";
import { useApp } from "../../store/app";
import { ui } from "../../store/ui";
import { fieldToMinutes, minutesToField } from "./model";
import "./production.css";

const MAX_SHIFTS = 6;

interface Props {
  open: boolean;
  setup: ProductionSetup | null;
  onClose(): void;
}

export function ProductionSetupDialog({ open, setup, onClose }: Props) {
  const t = useT();
  const vars = useApp((s) => s.vars);
  const [countVar, setCountVar] = useState("");
  const [shifts, setShifts] = useState<string[]>([]);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [clearing, setClearing] = useState(false);

  useEffect(() => {
    if (!open) return;
    setCountVar(setup?.countVar ?? "");
    setShifts((setup?.shifts ?? []).map(minutesToField));
    setError(null);
    setClearing(false);
  }, [open, setup]);

  const numbers = useMemo(
    () =>
      Object.values(vars)
        .filter((v) => v.value.type === "number")
        .map((v) => v.name)
        .sort(),
    [vars],
  );

  const save = async () => {
    const minutes = shifts.map(fieldToMinutes);
    if (minutes.some((m) => m === null)) {
      setError(t("production.setup.badTime"));
      return;
    }
    setBusy(true);
    setError(null);
    try {
      await api.setProductionSetup({ countVar: countVar.trim() || null, shifts: minutes as number[] });
      ui.toast("success", t("production.setup.saved"));
      onClose();
    } catch (e) {
      setError(errorText(toApiError(e), t));
    } finally {
      setBusy(false);
    }
  };

  const clear = async () => {
    setBusy(true);
    setError(null);
    try {
      await api.clearProduction();
      ui.toast("success", t("production.clear.done"));
      onClose();
    } catch (e) {
      setError(errorText(toApiError(e), t));
      setClearing(false);
    } finally {
      setBusy(false);
    }
  };

  const setShift = (index: number, value: string) => setShifts((list) => list.map((s, i) => (i === index ? value : s)));

  return (
    <Dialog
      open={open}
      title={t("production.setup.title")}
      onClose={onClose}
      busy={busy}
      strict
      width={520}
      footer={
        <>
          {error && (
            <span className="ws-field-error prod-foot-error" role="alert">
              {error}
            </span>
          )}
          <button type="button" className="btn" onClick={onClose} disabled={busy}>
            {t("common.cancel")}
          </button>
          <button type="button" className="btn primary" onClick={() => void save()} disabled={busy}>
            {t("common.save")}
          </button>
        </>
      }
    >
      <div className="prod-setup">
        <section className="prod-setup-section">
          <label className="prod-setup-label" htmlFor="prod-count-var">
            {t("production.setup.count")}
          </label>
          <input
            id="prod-count-var"
            className="input prod-var"
            list="prod-count-vars"
            value={countVar}
            placeholder="made"
            spellCheck={false}
            autoCapitalize="off"
            onChange={(e) => setCountVar(e.target.value)}
          />
          <datalist id="prod-count-vars">
            {numbers.map((name) => (
              <option key={name} value={name} />
            ))}
          </datalist>
          <p className="prod-hint">{t("production.setup.countHint")}</p>
          <code className="prod-code">#{countVar.trim().replace(/^#/, "") || "made"} = #{countVar.trim().replace(/^#/, "") || "made"} + 1</code>
        </section>

        <section className="prod-setup-section">
          <div className="prod-setup-label">{t("production.setup.shifts")}</div>
          <p className="prod-hint">{t("production.setup.shiftsHint")}</p>
          {shifts.map((value, index) => (
            <div key={index} className="prod-shift-row">
              <span className="muted">{t("production.setup.shiftN", { n: index + 1 })}</span>
              <input
                className="input"
                type="time"
                value={value}
                aria-label={t("production.setup.shiftStart", { n: index + 1 })}
                onChange={(e) => setShift(index, e.target.value)}
              />
              <button
                type="button"
                className="btn ghost icon"
                aria-label={t("production.setup.removeShift", { n: index + 1 })}
                title={t("production.setup.removeShift", { n: index + 1 })}
                onClick={() => setShifts((list) => list.filter((_, i) => i !== index))}
              >
                <IconTrash size={15} />
              </button>
            </div>
          ))}
          <button
            type="button"
            className="btn ghost prod-add"
            disabled={shifts.length >= MAX_SHIFTS}
            onClick={() => setShifts((list) => [...list, list.length === 0 ? "06:00" : ""])}
          >
            <IconPlus size={15} /> {t("production.setup.addShift")}
          </button>
        </section>

        <section className="prod-setup-section">
          <div className="prod-setup-label">{t("production.clear.title")}</div>
          <p className="prod-hint">{t("production.clear.hint")}</p>
          {clearing ? (
            <div className="prod-clear-confirm" role="alert">
              <span>{t("production.clear.confirm")}</span>
              <button type="button" className="btn" disabled={busy} onClick={() => setClearing(false)}>
                {t("common.cancel")}
              </button>
              <button type="button" className="btn danger" disabled={busy} onClick={() => void clear()}>
                {t("production.clear.yes")}
              </button>
            </div>
          ) : (
            <button type="button" className="btn prod-add" disabled={busy} onClick={() => setClearing(true)}>
              {t("production.clear.button")}
            </button>
          )}
        </section>
      </div>
    </Dialog>
  );
}
