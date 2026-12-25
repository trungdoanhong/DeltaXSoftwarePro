// The robot's "depth on demand" sections: go to a position, motion settings, motors. Each lives inside a Collapsible in RobotControl. OWNER: ui-core.
import { useState } from "react";
import type { Axis, MotionParams, PositionTarget, ProfileInfo, RobotState } from "../../api/types";
import { NumberField } from "../../components/NumberField";
import { Segmented } from "../../components/Segmented";
import { asksFirst } from "../../components/confirm";
import { formatCoord, formatPlain, inRange } from "../../components/format";
import { useAccess } from "../../features/access/accessStore";
import { useT } from "../../i18n";
import { axisRange, axisUnit, pickMotion, supportedMotion, type MotionKey } from "./guard";
import { ConfirmDialog } from "../../components/ConfirmDialog";
import type { DeviceActions } from "./useDeviceActions";

interface SectionProps {
  robot: RobotState;
  /** Why the controls are disabled (tooltip), or null. */
  reason: string | null;
  actions: DeviceActions;
}

// ── go to a position ──

export function GoToSection({ profile, robot, reason, actions }: SectionProps & { profile: ProfileInfo }) {
  const t = useT();
  const [target, setTarget] = useState<Partial<Record<Axis, number | null>>>({});
  const [feed, setFeed] = useState<number | null>(null);
  const maxFeed = profile.motion?.max.feed ?? undefined;

  const filled = profile.axes.filter((axis) => target[axis] != null);
  const outside = filled.filter((axis) => {
    const range = axisRange(profile, axis);
    return range ? !inRange(target[axis] ?? null, range.min, range.max) : false;
  });
  const feedBad = feed != null && !inRange(feed, 0.1, maxFeed);
  const problem =
    reason ??
    (filled.length === 0 ? t("control.goto.empty") : null) ??
    (outside.length || feedBad ? t("control.goto.outside") : null);

  const go = () => {
    if (problem) return;
    const to: PositionTarget = {};
    for (const axis of filled) to[axis] = target[axis];
    void actions.run("moveTo", { type: "moveTo", target: to, relative: false, motion: feed != null ? { feed } : null });
  };

  return (
    <div className="ctl-section">
      <div className="ctl-grid">
        {profile.axes.map((axis) => {
          const range = axisRange(profile, axis);
          const current = robot.position?.[axis];
          return (
            <div key={axis} className="ctl-field">
              <label className="label" htmlFor={`goto-${axis}`}>
                {axis.toUpperCase()}
              </label>
              <NumberField
                id={`goto-${axis}`}
                label={t("control.goto.axis", { axis: axis.toUpperCase() })}
                value={target[axis] ?? null}
                onChange={(value) => setTarget((prev) => ({ ...prev, [axis]: value }))}
                onEnter={go}
                min={range?.min}
                max={range?.max}
                unit={axisUnit(axis)}
                placeholder={current != null ? formatCoord(current) : undefined}
                title={range ? t("control.range", { min: formatPlain(range.min), max: formatPlain(range.max) }) : undefined}
              />
            </div>
          );
        })}
        <div className="ctl-field">
          <label className="label" htmlFor="goto-feed">
            {t("control.goto.feed")}
          </label>
          <NumberField
            id="goto-feed"
            label={t("control.goto.feed")}
            value={feed}
            onChange={setFeed}
            onEnter={go}
            min={0.1}
            max={maxFeed}
            unit="mm/s"
            placeholder={robot.motion.feed != null ? formatPlain(robot.motion.feed) : undefined}
          />
        </div>
      </div>
      <div className="ctl-section-foot">
        <span className="ctl-foot-note">{t("control.goto.hint")}</span>
        <button
          type="button"
          className="btn ghost sm"
          disabled={robot.position == null}
          onClick={() => {
            const next: Partial<Record<Axis, number | null>> = {};
            for (const axis of profile.axes) next[axis] = robot.position?.[axis] ?? null;
            setTarget(next);
          }}
        >
          {t("control.goto.useCurrent")}
        </button>
        <button
          type="button"
          className="btn primary sm"
          disabled={problem != null || actions.isPending("moveTo")}
          title={problem ?? undefined}
          data-task="move"
          onClick={go}
        >
          {t("control.goto.go")}
        </button>
      </div>
    </div>
  );
}

// ── motion settings ──

const MOTION_UNIT: Record<MotionKey, string> = {
  feed: "mm/s",
  accel: "mm/s²",
  jerk: "mm/s³",
  startSpeed: "mm/s",
  endSpeed: "mm/s",
};

export function MotionSection({ profile, robot, reason, actions }: SectionProps & { profile: ProfileInfo }) {
  const t = useT();
  const caps = profile.motion;
  const keys = supportedMotion(profile);
  const [draft, setDraft] = useState<MotionParams>({});
  if (!caps) return null;

  const valueOf = (key: MotionKey) => (key in draft ? (draft[key] ?? null) : (robot.motion[key] ?? null));
  const changed = keys.filter((key) => key in draft && draft[key] != null && draft[key] !== robot.motion[key]);
  const bad = keys.some((key) => {
    const value = valueOf(key);
    return value != null && !inRange(value, 0, caps.max[key] ?? undefined);
  });
  const problem = reason ?? (bad ? t("control.motion.outside") : changed.length === 0 ? t("control.motion.unchanged") : null);

  const apply = async () => {
    if (problem) return;
    const ok = await actions.run("setMotion", { type: "setMotion", motion: pickMotion(draft, changed) });
    if (ok) setDraft({});
  };

  return (
    <div className="ctl-section">
      <div className="ctl-grid">
        {keys.map((key) => {
          const max = caps.max[key] ?? undefined;
          return (
            <div key={key} className="ctl-field">
              <label className="label" htmlFor={`motion-${key}`}>
                {t(`control.motion.${key}`)}
              </label>
              <NumberField
                id={`motion-${key}`}
                label={t(`control.motion.${key}`)}
                value={valueOf(key)}
                onChange={(value) => setDraft((prev) => ({ ...prev, [key]: value }))}
                onEnter={() => void apply()}
                min={0}
                max={max}
                unit={MOTION_UNIT[key]}
                placeholder="—"
                title={
                  max != null
                    ? `${t(`control.motion.${key}.hint`)} ${t("control.rangeUpTo", { max: formatPlain(max) })}`
                    : t(`control.motion.${key}.hint`)
                }
              />
              <span className="ctl-field-note">{t(`control.motion.${key}.short`)}</span>
            </div>
          );
        })}
      </div>
      <div className="ctl-section-foot">
        <span className="ctl-foot-note">{t("control.motion.hint")}</span>
        <button type="button" className="btn ghost sm" onClick={() => setDraft(pickMotion(caps.cautious, keys))}>
          {t("control.motion.cautious")}
        </button>
        <button type="button" className="btn ghost sm" onClick={() => setDraft(pickMotion(caps.default, keys))}>
          {t("control.motion.default")}
        </button>
        <button
          type="button"
          className="btn primary sm"
          disabled={problem != null || actions.isPending("setMotion")}
          title={problem ?? undefined}
          onClick={() => void apply()}
        >
          {t("control.apply")}
        </button>
      </div>
    </div>
  );
}

// ── motors ──

export function MotorsSection({ profile, robot, reason, actions }: SectionProps & { profile: ProfileInfo }) {
  const t = useT();
  // An arm that can fall without its holding torque asks first.
  const [asking, setAsking] = useState(false);
  // The core takes this from the computer at the robot only.
  const offHere = useAccess((s) => s.status?.door === "remote") && asksFirst(profile, "motorsOff");
  const setMotors = (enabled: boolean) => void actions.run("motors", { type: "setMotors", enabled });
  return (
    <div className="ctl-section">
      <div className="ctl-section-foot">
        <span className="ctl-foot-note">{t("control.motors.hint")}</span>
        <Segmented
          label={t("control.motors.title")}
          options={[
            { value: "on", label: t("control.motors.on") },
            { value: "off", label: t("control.motors.off"), disabled: offHere, title: offHere ? t("control.motors.offHere") : undefined },
          ]}
          value={robot.motorsEnabled == null ? null : robot.motorsEnabled ? "on" : "off"}
          disabled={reason != null || actions.isPending("motors")}
          title={reason ?? undefined}
          onChange={(next) => {
            if (next === "off" && asksFirst(profile, "motorsOff")) setAsking(true);
            else setMotors(next === "on");
          }}
        />
      </div>
      {asking ? (
        <ConfirmDialog
          title={t("control.motors.offTitle")}
          body={<p>{t("confirm.motorsOff")}</p>}
          confirmLabel={t("control.motors.offConfirm")}
          cancelLabel={t("common.cancel")}
          danger
          onCancel={() => setAsking(false)}
          onConfirm={() => {
            setAsking(false);
            setMotors(false);
          }}
        />
      ) : null}
    </div>
  );
}
