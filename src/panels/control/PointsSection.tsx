// Taught points: save where the robot is under a name, go back there, and add a move to it to
// the open program in one click. Points are project variables (point3), so a program reads
// them as #P1.X and re-teaching a point moves every line that uses it. OWNER: ui-core.
import { taskReporter } from "../../workspace/tasks";
import { IconEdit, IconPlus, IconArrowRight, IconMapPinPlus, IconRefresh, IconTextPlus, IconTrash } from "@tabler/icons-react";
import { useMemo, useState } from "react";
import { api } from "../../api";
import type { Point3, RobotState } from "../../api/types";
import { formatCoord } from "../../components/format";
import { useT } from "../../i18n";
import { useApp } from "../../store/app";
import { programInsert } from "../../store/programInsert";
import { ui } from "../../store/ui";
import { cleanName, isValidName } from "../variables/values";
import { hasTurn, moveLine, nextPointName, pointFromPosition, pointTarget, taughtPoints } from "./points";
import type { DeviceActions } from "./useDeviceActions";

interface Props {
  robot: RobotState;
  /** Why the robot cannot move now (tooltip on Go), or null. */
  /** A six-joint arm: a point keeps the tool's turn too. */
  arm?: boolean;
  onAppend?: (name: string) => void;
  onEdit?: (name: string) => void;
  captureBlocked?: string | null;
  moveReason: string | null;
  actions: DeviceActions;
}

export function PointsSection({ robot, arm = false, moveReason, actions, onAppend, onEdit, captureBlocked }: Props) {
  const t = useT();
  const vars = useApp((s) => s.vars);
  const points = useMemo(() => taughtPoints(vars), [vars]);
  const [draft, setDraft] = useState("");
  const [armed, setArmed] = useState<string | null>(null);

  const here = captureBlocked ? null : pointFromPosition(robot.position, arm);
  const suggested = nextPointName(vars);
  const name = cleanName(draft) || suggested;
  const existing = Object.values(vars).find((v) => v.name.toLowerCase() === name.toLowerCase());
  const problem = !isValidName(name)
    ? t("control.points.badName")
    : existing && existing.value.type !== "point3"
      ? t("control.points.nameTaken", { name: existing.name })
      : null;
  const saveReason = captureBlocked ?? (here == null ? t("control.positionUnknown") : problem);

  const save = async (target: string) => {
    if (!here) return;
    try {
      const record = taskReporter();
      await api.setVar(target, here, true);
      record("taught", target);
      setDraft("");
    } catch (e) {
      ui.toastError(e);
    }
  };

  const remove = async (target: string) => {
    setArmed(null);
    try {
      await api.deleteVar(target);
    } catch (e) {
      ui.toastError(e);
    }
  };

  const insert = async (target: string, point: Point3) => {
    const line = moveLine(target, point);
    if (programInsert.insertLine(line)) {
      ui.toast("success", t("control.points.inserted", { name: target }), line);
      return;
    }
    try {
      await navigator.clipboard.writeText(line);
      ui.toast("info", t("control.points.copied"), line);
    } catch {
      ui.toast("warning", t("control.points.noProgram"), line);
    }
  };

  return (
    <div className="ctl-section ctl-points">
      <div className="ctl-line">
        <input
          className="input ctl-points-name" data-task="point"
          value={draft}
          placeholder={suggested}
          aria-label={t("control.points.name")}
          title={problem ?? t("control.points.name")}
          aria-invalid={problem != null}
          spellCheck={false}
          onChange={(e) => setDraft(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Enter" && saveReason == null) void save(name);
          }}
        />
        <button
          type="button"
          className="btn primary sm"
          disabled={saveReason != null}
          title={saveReason ?? t("control.points.saveHint")}
          onClick={() => void save(name)}
        >
          <IconMapPinPlus size={15} aria-hidden />
          {existing && !problem ? t("control.points.replace", { name: existing.name }) : t("control.points.save")}
        </button>
      </div>

      {points.length === 0 ? (
        <p className="ctl-foot-note">{t("control.points.empty")}</p>
      ) : (
        <ul className="ctl-points-list" aria-label={t("control.points.title")}>
          {points.map(({ name: pointName, point }) => (
            <li key={pointName} className="ctl-point">
              <span className="ctl-point-name selectable">{pointName}</span>
              <span className="ctl-point-xyz selectable">
                X{formatCoord(point.x)} Y{formatCoord(point.y)} Z{formatCoord(point.z)}
                {hasTurn(point) ? ` W${formatCoord(point.w ?? 0)} U${formatCoord(point.u ?? 0)} V${formatCoord(point.v ?? 0)}` : null}
              </span>
              <span className="ctl-point-actions">
                {onAppend && <button type="button" className="btn sm" disabled={!hasTurn(point)}
                  title={t(hasTurn(point) ? "arm.append" : "arm.missing", { name: pointName })}
                  aria-label={t("arm.append", { name: pointName })} onClick={() => onAppend(pointName)}>
                  <IconPlus size={15} aria-hidden />{t("arm.path")}
                </button>}
                {onEdit && hasTurn(point) && <button type="button" className="btn ghost sm icon"
                  title={t("arm.edit", { name: pointName })} aria-label={t("arm.edit", { name: pointName })}
                  onClick={() => onEdit(pointName)}><IconEdit size={15} aria-hidden /></button>}
                <button
                  type="button"
                  className="btn ghost sm ctl-point-btn"
                  disabled={moveReason != null || actions.isPending(`point-${pointName}`)}
                  title={moveReason ?? t("control.points.go", { name: pointName })}
                  aria-label={t("control.points.go", { name: pointName })}
                  onClick={() =>
                    void actions.run(`point-${pointName}`, {
                      type: "moveTo",
                      target: pointTarget(point),
                      relative: false,
                      motion: null,
                    })
                  }
                >
                  <IconArrowRight size={15} aria-hidden />
                  <span className="ctl-point-label">{t("control.points.goShort")}</span>
                </button>
                <button
                  type="button"
                  className="btn ghost sm ctl-point-btn"
                  title={t("control.points.insert", { line: moveLine(pointName, point) })}
                  aria-label={t("control.points.insert", { line: moveLine(pointName, point) })}
                  onClick={() => void insert(pointName, point)}
                >
                  <IconTextPlus size={15} aria-hidden />
                  <span className="ctl-point-label">{t("control.points.insertShort")}</span>
                </button>
                <button
                  type="button"
                  className="btn ghost sm ctl-point-btn"
                  disabled={here == null}
                  title={here == null ? t("control.positionUnknown") : t("control.points.update", { name: pointName })}
                  aria-label={t("control.points.update", { name: pointName })}
                  onClick={() => void save(pointName)}
                >
                  <IconRefresh size={15} aria-hidden />
                  <span className="ctl-point-label">{t("control.points.updateShort")}</span>
                </button>
                <button
                  type="button"
                  // Apart from the others: a slip of the pointer must not land on it.
                  className={`btn ghost sm ctl-point-delete ${armed === pointName ? "danger" : "icon"}`}
                  title={t("control.points.delete", { name: pointName })}
                  aria-label={armed === pointName ? t("control.points.confirmDelete") : t("control.points.delete", { name: pointName })}
                  onBlur={() => setArmed((a) => (a === pointName ? null : a))}
                  onClick={() => (armed === pointName ? void remove(pointName) : setArmed(pointName))}
                >
                  {armed === pointName ? t("control.points.confirmDelete") : <IconTrash size={15} aria-hidden />}
                </button>
              </span>
            </li>
          ))}
        </ul>
      )}
      <CheckedSwitch />
      <p className="ctl-foot-note">{t("control.points.hint")}</p>
    </div>
  );
}

/**
 * The project's `#Checked`, made by the New project templates: their programs stop at their
 * first line on a real robot until someone says the positions were checked on the machine.
 * A switch instead of editing the program; the program still reads the variable.
 */
function CheckedSwitch() {
  const t = useT();
  const entry = useApp((s) => Object.values(s.vars).find((v) => v.name.toLowerCase() === "checked"));
  const [busy, setBusy] = useState(false);
  if (!entry || (entry.value.type !== "number" && entry.value.type !== "bool")) return null;
  const on = Number(entry.value.value) === 1;
  const change = async (next: boolean) => {
    setBusy(true);
    try {
      await api.setVar(entry.name, { type: "number", value: next ? 1 : 0 }, true);
    } catch (e) {
      ui.toastError(e);
    } finally {
      setBusy(false);
    }
  };
  return (
    <label className="ctl-checked" title={t("control.points.checked.hint")}>
      <input type="checkbox" checked={on} disabled={busy} onChange={(e) => void change(e.target.checked)} />
      <span>
        {t("control.points.checked")}
        <small>{t("control.points.checked.hint")}</small>
      </span>
    </label>
  );
}
