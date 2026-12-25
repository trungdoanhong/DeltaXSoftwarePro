// Taught points: save where the robot is under a name, go back there, and add a move to it to
// the open program in one click. Points are project variables (point3), so a program reads
// them as #P1.X and re-teaching a point moves every line that uses it. OWNER: ui-core.
import { taskReporter } from "../../workspace/tasks";
import { IconEdit, IconPlus, IconArrowRight, IconMapPinPlus, IconRefresh, IconTextPlus, IconTrash } from "@tabler/icons-react";
import { useMemo, useState } from "react";
import { api } from "../../api";
import type { DeviceId, Point3, RobotState } from "../../api/types";
import { formatCoord } from "../../components/format";
import { useT } from "../../i18n";
import { useApp, useDevices } from "../../store/app";
import { programInsert } from "../../store/programInsert";
import { ui } from "../../store/ui";
import { cleanName, isValidName } from "../variables/values";
import { hasTurn, moveLine, nextPointName, pointFromPosition, pointFor, pointTarget, taughtPoints } from "./points";
import type { DeviceActions } from "./useDeviceActions";

interface Props {
  /** The robot that is shown: it teaches the points and goes to them. */
  id: DeviceId;
  robot: RobotState;
  /** A six-joint arm: a point keeps the tool's turn too. */
  arm?: boolean;
  onAppend?: (name: string) => void;
  onEdit?: (name: string) => void;
  captureBlocked?: string | null;
  /** Why the robot cannot move now (tooltip on Go), or null. */
  moveReason: string | null;
  actions: DeviceActions;
}

export function PointsSection({ id, robot, arm = false, moveReason, actions, onAppend, onEdit, captureBlocked }: Props) {
  const t = useT();
  const vars = useApp((s) => s.vars);
  const points = useMemo(() => taughtPoints(vars), [vars]);
  const [draft, setDraft] = useState("");
  const [armed, setArmed] = useState<string | null>(null);
  const devices = useDevices();
  const robots = devices.filter((d) => d.config.kind === "robot");
  const robotName = (of: DeviceId) => robots.find((d) => d.config.id === of)?.config.name ?? of;
  // The point nobody knows the robot of, pressed once.
  const [asked, setAsked] = useState<string | null>(null);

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
      await api.setVar(target, here, true, id);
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

  const go = (target: string, point: Point3, whose: ReturnType<typeof pointFor>) => {
    if (whose === "ask" && asked !== target) return setAsked(target);
    setAsked(null);
    void actions.run(`point-${target}`, { type: "moveTo", target: pointTarget(point), relative: false, motion: null });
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
          {points.map(({ name: pointName, point, taughtBy }) => {
            const whose = pointFor(taughtBy, id, robots.map((d) => d.config.id));
            const others = whose === "other" && taughtBy ? t("control.points.otherRobot", { name: pointName, robot: robotName(taughtBy) }) : null;
            return <li key={pointName} className="ctl-point">
              <span className="ctl-point-name selectable">{pointName}</span>
              <span className="ctl-point-xyz selectable">
                X{formatCoord(point.x)} Y{formatCoord(point.y)} Z{formatCoord(point.z)}
                {hasTurn(point) ? ` W${formatCoord(point.w ?? 0)} U${formatCoord(point.u ?? 0)} V${formatCoord(point.v ?? 0)}` : null}
              </span>
              <span className="ctl-point-actions">
                {onAppend && <button type="button" className="btn sm" disabled={!hasTurn(point) || others != null}
                  title={others ?? t(hasTurn(point) ? "arm.append" : "arm.missing", { name: pointName })}
                  aria-label={t("arm.append", { name: pointName })} onClick={() => onAppend(pointName)}>
                  <IconPlus size={15} aria-hidden />{t("arm.path")}
                </button>}
                {onEdit && hasTurn(point) && <button type="button" className="btn ghost sm icon"
                  disabled={others != null} title={others ?? t("arm.edit", { name: pointName })} aria-label={t("arm.edit", { name: pointName })}
                  onClick={() => onEdit(pointName)}><IconEdit size={15} aria-hidden /></button>}
                <button
                  type="button"
                  className="btn ghost sm ctl-point-btn"
                  disabled={moveReason != null || others != null || actions.isPending(`point-${pointName}`)}
                  title={others ?? moveReason ?? t("control.points.go", { name: pointName })}
                  aria-label={t("control.points.go", { name: pointName })}
                  onBlur={() => setAsked((a) => (a === pointName ? null : a))}
                  onClick={() => go(pointName, point, whose)}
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
              {asked === pointName && <span className="ctl-point-note" role="alert">
                {t("control.points.unknownRobot", { name: pointName, robot: robotName(id) })}
              </span>}
            </li>;
          })}
        </ul>
      )}
      <p className="ctl-foot-note">{t("control.points.hint")}</p>
    </div>
  );
}
