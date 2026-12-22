// Robot controls. First view: position, Home, jog, tool. Everything else is one click away
// in collapsed sections. OWNER: ui-core.
import { IconArrowBarToDown, IconHome, IconKeyboard, IconRefresh } from "@tabler/icons-react";
import { useEffect, useRef, useState } from "react";
import type {
  CellState,
  DeviceInfo,
  EndEffectorKind,
  ProfileInfo,
  RobotState,
  Settings,
} from "../../api/types";
import { Collapsible } from "../../components/Collapsible";
import { NumberField } from "../../components/NumberField";
import { Segmented } from "../../components/Segmented";
import { Spinner } from "../../components/Spinner";
import { formatCoord, formatPlain, inRange } from "../../components/format";
import { updateSettings } from "../../components/settings";
import { api } from "../../api";
import { canReviewHome, useReveal } from "./navigation";
import { VisionHome } from "./VisionHome";
import { useT } from "../../i18n";
import { ui, useUi } from "../../store/ui";
import { armToolSet } from "../../features/robot3d/toolLength";
import { axisCounts, fittedAxes } from "./axes";
import { JointPad, JogPad } from "./JogPad";
import { CellSection } from "./CellSection";
import { PointsSection } from "./PointsSection";
import { IoSection } from "./IoSection";
import { GoToSection, MotionSection, MotorsSection } from "./RobotSections";
import { controlBlock, deviceBlock, motionBlock, readBlock, stepLabel, toolRange } from "./guard";
import { isTypingTarget, jogKey, jointsLine } from "./jog";
import type { DeviceActions } from "./useDeviceActions";
import { useJog } from "./useJog";

interface Props {
  device: DeviceInfo;
  profile: ProfileInfo;
  robot: RobotState;
  cell: CellState;
  settings: Settings;
  actions: DeviceActions;
}

export function RobotControl({ device, profile, robot, cell, settings, actions }: Props) {
  const t = useT();
  const id = device.config.id;
  const showPoints = useReveal(id, "points");
  const block = deviceBlock(device, cell);
  // After a stop the robot takes nothing but Home, which resumes it, and questions it answers
  // without moving (its position).
  const ctlBlock = controlBlock(block, robot.stopped);
  const moveBlock = motionBlock(ctlBlock, robot.homed, settings.safety.requireHome);
  const reason = (b: string | null) => (b ? t(`control.block.${b}`) : null);
  const homeReason = reason(block);
  const blockReason = reason(ctlBlock);
  const moveReason = reason(moveBlock);
  const positionReason = reason(readBlock(block));
  const readReason = reason(readBlock(ctlBlock));

  // The axes the robot has fitted (the user's choice, W, U, V in that order): only those are
  // shown. Changing it sends nothing to the robot.
  const axes = fittedAxes(profile, device.config.options);
  const shown = axes === profile.axes ? profile : { ...profile, axes };
  const counts = axisCounts(profile);
  const setAxisCount = (count: number) => {
    const options = { ...device.config.options, extraAxes: count - counts[0] };
    api.updateDevice({ ...device.config, options }).catch((e: unknown) => ui.toastError(e));
  };

  // Jog step and feed: used at once, saved to the settings when they settle.
  const maxFeed = profile.motion?.max.feed ?? undefined;
  const [feed, setFeed] = useState<number | null>(settings.jog.feed);
  useEffect(() => setFeed(settings.jog.feed), [settings.jog.feed]);
  const feedOk = feed != null && inRange(feed, 0.1, maxFeed);
  const jogFeed = feedOk ? feed : settings.jog.feed;
  const saveFeed = () => {
    if (feedOk && feed !== settings.jog.feed) updateSettings((s) => ({ ...s, jog: { ...s.jog, feed } }));
  };
  const step = settings.jog.step;
  const steps = settings.jog.steps.includes(step) ? settings.jog.steps : [...settings.jog.steps, step].sort((a, b) => a - b);

  const jointLimits = profile.joints ?? [];
  // An arm jogs along and about the robot's axes or, once a tool is set, its tool's own; it
  // turns about the tool's tip either way. Without a tool the two would be the same.
  const toolSet = jointLimits.length === 6 && armToolSet(device.config.options.toolLength, device.config.options.toolOffset);
  const frameChosen = useUi((s) => s.toolFrameJog[id] === true);
  const toolFrame = toolSet && frameChosen;
  const frame: "base" | "tool" = toolFrame ? "tool" : "base";
  const setFrame = (f: "base" | "tool") => ui.setToolFrameJog(id, f === "tool");
  const jog = useJog(id, step, jogFeed, settings.jog.holdFeed, moveBlock == null, robot.joints ?? null, toolFrame);
  // An arm's pose to work from: the tool straight down, away from the straight wrist of Home.
  const ready = profile.readyPose?.length === 6 ? jointsLine(profile.readyPose) : null;
  const goReady = () => {
    if (!ready) return;
    void actions.call("ready", async () => {
      const record = await api.sendCommandWait(id, ready);
      if (record.error) throw record.error;
    });
  };

  // Keyboard jogging: only while focus is inside this panel, never while typing. The keys are
  // heard on the whole panel (header included), which is an ancestor of this component.
  const rootRef = useRef<HTMLDivElement>(null);
  const keys = useRef({ axes, blocked: moveBlock != null, jog });
  keys.current = { axes, blocked: moveBlock != null, jog };
  useEffect(() => {
    const panel = rootRef.current?.closest<HTMLElement>(".ctl");
    if (!panel) return;
    let held: string | null = null;
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.defaultPrevented || e.altKey || e.ctrlKey || e.metaKey || isTypingTarget(e.target)) return;
      const target = jogKey(e.key, keys.current.axes);
      if (!target) return;
      e.preventDefault();
      if (e.repeat || keys.current.blocked) return;
      held = e.key;
      keys.current.jog.down(target, "key");
    };
    const onKeyUp = (e: KeyboardEvent) => {
      if (held !== e.key) return;
      held = null;
      keys.current.jog.up();
    };
    const onFocusOut = (e: FocusEvent) => {
      if (e.relatedTarget instanceof Node && panel.contains(e.relatedTarget)) return;
      held = null;
      keys.current.jog.focusGone();
    };
    panel.addEventListener("keydown", onKeyDown);
    panel.addEventListener("keyup", onKeyUp);
    panel.addEventListener("focusout", onFocusOut);
    return () => {
      panel.removeEventListener("keydown", onKeyDown);
      panel.removeEventListener("keyup", onKeyUp);
      panel.removeEventListener("focusout", onFocusOut);
    };
  }, []);

  const homing = robot.homed === "homing" || actions.isPending("home");
  const stopped = moveBlock === "stopped";
  const needsHome = stopped || moveBlock === "notHomed";
  const tool = robot.endEffector;

  return (
    <div className="ctl-robot" ref={rootRef}>
      <section className="ctl-position" aria-label={t("control.position")}>
        <div className="ctl-coords">
          {axes.map((axis) => {
            const value = robot.position?.[axis];
            return (
              <div key={axis} className="ctl-coord" data-known={value != null}>
                <span className="ctl-coord-axis">{axis.toUpperCase()}</span>
                <span className="ctl-coord-value selectable">{value != null ? formatCoord(value) : "—"}</span>
              </div>
            );
          })}
        </div>
        <div className="ctl-position-side">
          {robot.moving ? (
            <span className="chip accent">
              <Spinner size={11} />
              {t("control.moving")}
            </span>
          ) : robot.position == null ? (
            <span className="chip" title={t("control.positionUnknownHint")}>
              {t("control.positionUnknown")}
            </span>
          ) : !robot.positionTrusted ? (
            <span className="chip warn" title={t("control.positionUnverifiedHint")}>
              {t("control.positionUnverified")}
            </span>
          ) : null}
          <button
            type="button"
            className="btn ghost icon sm"
            disabled={positionReason != null || actions.isPending("queryPosition")}
            title={positionReason ?? t("control.readPosition")}
            aria-label={t("control.readPosition")}
            onClick={() => void actions.run("queryPosition", { type: "queryPosition" })}
          >
            <IconRefresh size={15} aria-hidden />
          </button>
        </div>
      </section>

      <div className="ctl-main">
        <section className="ctl-block ctl-move" aria-label={t("control.jog.title")}>
          <div className="ctl-move-top">
            <button
              type="button"
              data-task="home" className={`btn ${needsHome ? "primary" : ""} ctl-home`}
              disabled={homeReason != null || homing}
              title={homeReason ?? t("control.homeHint")}
              onClick={() => void actions.run("home", { type: "home" })}
            >
              {homing ? <Spinner /> : <IconHome size={16} aria-hidden />}
              {t("common.home")}
            </button>
            {ready ? (
              <button
                type="button"
                className="btn ctl-home"
                disabled={moveReason != null || actions.isPending("ready")}
                title={moveReason ?? t("control.ready.hint", { line: ready })}
                onClick={goReady}
              >
                {actions.isPending("ready") ? <Spinner /> : <IconArrowBarToDown size={16} aria-hidden />}
                {t("control.ready")}
              </button>
            ) : null}
            {canReviewHome(device) ? (
              <VisionHome device={device} profile={profile} />
            ) : null}
            {needsHome ? (
              <span className="ctl-note">{t(stopped ? "control.stoppedNote" : "control.homeFirst")}</span>
            ) : null}
          </div>

          {toolSet ? (
            <div className="ctl-field-row ctl-frame">
              <span className="label">{t("control.jog.frame")}</span>
              <Segmented
                label={t("control.jog.frame")}
                title={t("control.jog.frame.hint")}
                options={[
                  { value: "base", label: t("control.jog.frame.base") },
                  { value: "tool", label: t("control.jog.frame.tool") },
                ]}
                value={frame}
                onChange={setFrame}
              />
            </div>
          ) : null}
          <JogPad axes={axes} jog={jog} reason={moveReason} />
          {jointLimits.length ? (
            <div className="ctl-joints">
              <span className="label">{t("control.joints.title")}</span>
              <JointPad limits={jointLimits} angles={robot.joints ?? null} jog={jog} reason={moveReason} />
              <p className="ctl-hint">{t("control.joints.hint")}</p>
            </div>
          ) : null}
          {jog.outOfReach ? (
            <p className="ctl-note ctl-reach" role="alert">
              {ready ? t("control.ready.outOfReach") : t("error.outOfWorkspace")}
            </p>
          ) : null}

          <div className="ctl-jog-settings" data-task="jog">
            <div className="ctl-field">
              <span className="label">
                {t("control.jog.step")}
              </span>
              <div className="ctl-field-row">
                <Segmented
                  label={t("control.jog.step")}
                  options={steps.map((value) => ({ value, label: stepLabel(value), task: "step-" + value }))}
                  value={step}
                  onChange={(value) => updateSettings((s) => ({ ...s, jog: { ...s.jog, step: value } }))}
                />
                <span className="ctl-unit">{jointLimits.length ? "mm · °" : "mm"}</span>
              </div>
            </div>
            <div className="ctl-field">
              <label className="label" htmlFor={`${id}-feed`}>
                {t("control.jog.feed")}
              </label>
              <NumberField
                id={`${id}-feed`}
                label={t("control.jog.feed")}
                value={feed}
                onChange={setFeed}
                onBlur={saveFeed}
                onEnter={saveFeed}
                min={0.1}
                max={maxFeed}
                unit="mm/s"
                width="112px"
                title={maxFeed != null ? t("control.rangeUpTo", { max: formatPlain(maxFeed) }) : undefined}
              />
            </div>
            {counts.length > 1 && !jointLimits.length ? (
              <div className="ctl-field" title={t("control.axes.hint")}>
                <span className="label">{t("control.axes")}</span>
                <Segmented
                  label={t("control.axes")}
                  options={counts.map((count) => ({
                    value: count,
                    label: String(count),
                    title: t("control.axes.option", {
                      count,
                      axes: fittedAxes(profile, { extraAxes: count - counts[0] }).join(" ").toUpperCase(),
                    }),
                  }))}
                  value={axes.length}
                  onChange={setAxisCount}
                />
              </div>
            ) : null}
          </div>
          <p className="ctl-hint">
            <IconKeyboard size={14} aria-hidden />
            <span>{t("control.jog.hint")}</span>
          </p>
        </section>

        {profile.endEffectors.length ? (
          <ToolBlock profile={profile} robot={robot} reason={blockReason} actions={actions} key={tool.kind} />
        ) : null}
      </div>

      <Collapsible task="points" id={`${id}.points`} title={t("control.points.title")} reveal={showPoints} defaultOpen>
        <PointsSection robot={robot} arm={jointLimits.length > 0} moveReason={moveReason} actions={actions} />
      </Collapsible>
      <Collapsible task="goto" id={`${id}.goto`} title={t("control.goto.title")}>
        <GoToSection profile={shown} robot={robot} reason={moveReason} actions={actions} />
      </Collapsible>
      {profile.motion ? (
        <Collapsible
          id={`${id}.motion`}
          title={t("control.motion.title")}
          hint={robot.motion.feed != null ? `${formatPlain(robot.motion.feed)} mm/s` : undefined}
        >
          <MotionSection profile={profile} robot={robot} reason={blockReason} actions={actions} />
        </Collapsible>
      ) : null}
      {robot.inputs.length + robot.outputs.length > 0 ? (
        <Collapsible id={`${id}.io`} title={t("control.io.title")} hint={profile.family === "elbot" ? "D · P · I · A · T1" : undefined}>
          <IoSection key={id} elbot={profile.family === "elbot"} robot={robot} reason={blockReason} readReason={readReason} actions={actions} />
        </Collapsible>
      ) : null}
      <Collapsible
        id={`${id}.motors`}
        title={t("control.motors.title")}
        hint={robot.motorsEnabled == null ? undefined : t(robot.motorsEnabled ? "common.on" : "common.off")}
      >
        <MotorsSection profile={profile} robot={robot} reason={blockReason} actions={actions} />
      </Collapsible>
      <Collapsible
        id={`${id}.cell`}
        title={t("control.cell.title")}
        hint={(() => {
          const o = device.config.options;
          const n = (o.keepOut?.length ?? 0) + (o.tableZ != null ? 1 : 0) + (o.toolLength != null || o.toolOffset != null ? 1 : 0);
          return n > 0 ? t("control.cell.count", { n }) : undefined;
        })()}
      >
        <CellSection device={device} robot={robot} arm={jointLimits.length > 0} />
      </Collapsible>
    </div>
  );
}

// ── tool (end effector) ──

interface ToolProps {
  profile: ProfileInfo;
  robot: RobotState;
  reason: string | null;
  actions: DeviceActions;
}

function ToolBlock({ profile, robot, reason, actions }: ToolProps) {
  const t = useT();
  const tool = robot.endEffector;
  const range = toolRange(profile, tool.kind);
  const [level, setLevel] = useState<number | null>(tool.value);
  useEffect(() => setLevel(tool.value), [tool.value]);
  const levelOk = range == null || (level != null && inRange(level, range.min, range.max));
  const kinds = profile.endEffectors.includes(tool.kind) ? profile.endEffectors : [tool.kind, ...profile.endEffectors];
  const toolName = (kind: EndEffectorKind) => t(`control.tool.${kind}`);

  const set = (on: boolean) =>
    void actions.run(on ? "toolOn" : "toolOff", {
      type: "setEndEffector",
      on,
      value: on && range ? level : null,
    });

  return (
    <section className="ctl-block ctl-tool" aria-label={t("control.tool.title")}>
      <div className="ctl-block-title">
        <h3>{t("control.tool.title")}</h3>
        <span className={tool.on ? "chip ok" : "chip"}>{t(tool.on ? "common.on" : "common.off")}</span>
      </div>
      {kinds.length > 1 ? (
        <div className="ctl-field">
          <label className="label" htmlFor="ctl-tool-kind">
            {t("control.tool.kind")}
          </label>
          <select
            id="ctl-tool-kind"
            className="select"
            value={tool.kind}
            disabled={reason != null || actions.isPending("toolKind")}
            title={reason ?? undefined}
            onChange={(e) =>
              void actions.run("toolKind", { type: "selectEndEffector", kind: e.target.value as EndEffectorKind })
            }
          >
            {kinds.map((kind) => (
              <option key={kind} value={kind}>
                {toolName(kind)}
              </option>
            ))}
          </select>
        </div>
      ) : (
        <div className="muted small">{toolName(tool.kind)}</div>
      )}
      {range ? (
        <div className="ctl-field">
          <label className="label" htmlFor="ctl-tool-level">
            {t(`control.tool.level.${tool.kind}`)}
          </label>
          <NumberField
            id="ctl-tool-level"
            label={t(`control.tool.level.${tool.kind}`)}
            value={level}
            onChange={setLevel}
            onEnter={() => set(true)}
            min={range.min}
            max={range.max}
            disabled={reason != null}
            placeholder={`${range.min}–${range.max}`}
            title={`${range.min}–${range.max}`}
            width="112px"
          />
        </div>
      ) : null}
      <div className="ctl-tool-buttons" data-task="tool">
        <button
          type="button"
          className="btn"
          data-task="toolOn"
          data-on={tool.on}
          disabled={reason != null || !levelOk || actions.isPending("toolOn")}
          title={reason ?? undefined}
          onClick={() => set(true)}
        >
          {t("control.tool.on")}
        </button>
        <button
          type="button"
          className="btn"
          data-task="toolOff"
          disabled={reason != null || actions.isPending("toolOff")}
          title={reason ?? undefined}
          onClick={() => set(false)}
        >
          {t("control.tool.off")}
        </button>
      </div>
    </section>
  );
}
