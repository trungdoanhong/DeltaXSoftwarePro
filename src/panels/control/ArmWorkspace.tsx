// The six-joint layout owns presentation and transient choices only. Device state,
// motion guards, jog leases, project points and the 3D renderer are shared with Control.
import { lazy, Suspense, useEffect, useId, useMemo, useState, type ReactNode } from "react";
import { IconActivity, IconAdjustments, IconChevronDown, IconChevronUp, IconCircuitSwitchOpen, IconMapPin, IconTool } from "@tabler/icons-react";
import { frameAxes, toolTipOf } from "../../api/armPose";
import type { DeviceInfo, ProfileInfo, RobotState, Settings } from "../../api/types";
import { Segmented } from "../../components/Segmented";
import { Spinner } from "../../components/Spinner";
import { armToolSet } from "../../features/robot3d/toolLength";
import { trailUi, useTcpTrail } from "../../features/robot3d/trailStore";
import { useT } from "../../i18n";
import { useApp } from "../../store/app";
import { ui, useUi } from "../../store/ui";
import { CellSection } from "./CellSection";
import { IoSection } from "./IoSection";
import { jogLabel } from "./jog";
import { JogPad, JointPad } from "./JogPad";
import { ArmHealth } from "./ArmHealth";
import { ArmTeaching, useTeaching } from "./ArmTeaching";
import { armWarning, nearLimit, wristStraight } from "./armControl";
import { taughtPoints } from "./points";
import { useJog, useJogKeys } from "./useJog";
import type { DeviceActions } from "./useDeviceActions";
import "./ArmWorkspace.css";

const Robot3DView = lazy(() => import("../../features/robot3d/Robot3DView"));
const tabs = { jog: IconAdjustments, teach: IconMapPin, io: IconCircuitSwitchOpen, setup: IconTool, health: IconActivity };
type Tab = keyof typeof tabs;

interface Props {
  device: DeviceInfo;
  profile: ProfileInfo;
  robot: RobotState;
  settings: Settings;
  actions: DeviceActions;
  position: ReactNode;
  home: ReactNode;
  effector: ReactNode;
  motion: ReactNode;
  showPoints: boolean;
  reason: string | null;
  readReason: string | null;
  diagnosticReason: string | null;
  moveReason: string | null;
}

function Choice({ label, values, value, change, unit }: {
  label: string; values: number[]; value: number; change: (n: number) => void; unit: string;
}) {
  return <div className="arm-choice">
    <span className="label">{label} · {unit}</span>
    <Segmented label={label + " " + unit} options={values.map(n => ({ value: n, label: String(n) }))}
      value={value} onChange={change} />
  </div>;
}

export function ArmWorkspace({ device, profile, robot, settings, actions, position, home, effector, motion,
  showPoints, reason, readReason, diagnosticReason, moveReason }: Props) {
  const t = useT();
  const { id, options } = device.config;
  const connected = device.connection === "connected";
  const limits = profile.joints ?? [];
  const [tab, setTab] = useState<Tab>("jog");
  useEffect(() => { if (showPoints) setTab("teach"); }, [showPoints]);
  const [mode, setMode] = useState<"cartesian" | "joint">("cartesian");
  const joint = mode === "joint";
  const modelId = useId();
  const [expandedTab, setExpandedTab] = useState<Tab | null>(null);
  const foldable = tab === "jog" || tab === "teach";
  const folded = foldable && expandedTab !== tab;
  const [user, setUser] = useState("");
  const frames = options.frames ?? [];
  const work = frames.find(f => f.name === user);
  const basis = useMemo(() => work ? frameAxes(work) : null, [work]);
  const toolSet = armToolSet(options.toolLength, options.toolOffset);
  const toolChosen = useUi(s => s.toolFrameJog[id] === true);
  const tool = toolSet && toolChosen && !user;
  const frame = user ? "user" : tool ? "tool" : "base";
  const [step, setStep] = useState(Math.max(0.2, settings.jog.step));
  const [angle, setAngle] = useState(1);
  const [speed, setSpeed] = useState(Math.min(settings.jog.holdFeed, 300));
  const [turn, setTurn] = useState(5);
  const values = (list: number[], value: number) => [...new Set([...list, value])].sort((a, b) => a - b);
  const warning = connected ? armWarning(robot) : null;
  const edge = limits.some((limit, i) => nearLimit(limit, robot.joints?.[i]));
  const blocked = moveReason ?? (warning ? t("arm." + warning) : null)
    ?? (!joint && user && !basis ? t("arm.frameMissing") : null);
  const jog = useJog(id, step, speed, speed, tab === "jog" && !blocked, robot.joints ?? null, tool, {
    angularFeed: turn, angularStep: angle, workFrame: joint ? undefined : work?.name, jointMode: joint,
  });
  const rootRef = useJogKeys(profile.axes, tab !== "jog" || joint || !!blocked, jog);
  const target = jog.pressed?.target;
  const frameLabel = tab === "jog" && !joint
    ? work?.name ?? t(tool ? "control.jog.frame.tool" : "control.jog.frame.base")
    : t("control.jog.frame.base");
  const vars = useApp(s => s.vars);
  const points = useMemo(() => taughtPoints(vars), [vars]);
  const cell = useMemo(() => ({
    tableZ: options.tableZ ?? null, boxes: options.keepOut ?? [], belts: [], cameras: [],
  }), [options.tableZ, options.keepOut]);
  const pos = connected && robot.positionTrusted ? robot.position : null;
  const trail = useTcpTrail(id, pos, toolTipOf(options.toolLength, options.toolOffset));
  const teaching = useTeaching(device, points, tab === "teach" && !!pos && !robot.moving && !warning && !moveReason);
  const { preview, sample, played } = teaching;
  const select = (next: Tab) => {
    jog.cancel();
    if (next === "jog" || next === "teach") {
      setExpandedTab(null);
      rootRef.current?.closest(".ctl-scroll")?.scrollTo({ top: 0 });
      rootRef.current?.querySelector(".arm-side")?.scrollTo({ top: 0 });
    }
    setTab(next);
  };

  return <div className="arm-control" data-foldable={foldable} data-teach={tab === "teach"} ref={rootRef}>
    <div className="arm-status">
      {position}
      {!preview && home}
    </div>
    <nav className="arm-tabs" aria-label={t("arm.controls")}>
      {(Object.keys(tabs) as Tab[]).map(key => {
        const Icon = tabs[key];
        return <button type="button" key={key} className="btn ghost" aria-pressed={tab === key}
          title={t("arm." + key)} aria-label={t("arm." + key)}
          data-alert={key === "health" && !!(warning || edge)} onClick={() => select(key)}>
          <Icon size={16} aria-hidden /><span>{t("arm." + key)}</span>
        </button>;
      })}
    </nav>
    <div className="arm-layout">
      <section className="arm-scene" data-folded={folded}>
        <div className="arm-bar">
          <span className={preview || !pos ? "chip warn" : "chip accent"}>
            {t(preview ? "arm.preview" : !pos ? "control.positionUnverified" :
              device.config.link.type === "simulated" ? "arm.sim" : "arm.live")}
          </span>
          <span>{options.toolName ?? t("arm.tcp")} · {toolSet ? (options.toolLength ?? 0) + " mm" : t("arm.flange")}</span>
          {!preview && <label><input type="checkbox" checked={!!trail} onChange={e => trailUi.setOn(e.target.checked)} /> {t("arm.trail")}</label>}
          {foldable && (
            <button type="button" className="btn sm arm-model-toggle" aria-expanded={!folded}
              aria-controls={modelId} onClick={() => { jog.cancel(); setExpandedTab(folded ? tab : null); }}>
              {t(folded ? "arm.show3d" : "arm.hide3d")}
              {folded ? <IconChevronDown size={16} aria-hidden /> : <IconChevronUp size={16} aria-hidden />}
            </button>
          )}
        </div>
        <div className="arm-model" id={modelId}>
          <Suspense fallback={<Spinner />}>
            <Robot3DView controlView profile={device.config.profile} profileName={profile.name}
              geometry={profile.geometry ?? null} pos={sample ?? pos}
              joints={sample ? sample.joints : pos ? robot.joints : null} moving={!preview && robot.moving}
              ws={profile.workspace} points={points} axes={profile.axes}
              cell={cell} effector={options.endEffector} toolLength={options.toolLength}
              toolOffset={options.toolOffset} toolOn={sample ? sample.tool : robot.endEffector.on}
              tcpAxes={tool && !joint && tab === "jog" ? "tool" : "robot"}
              jogDirection={joint ? null : target}
              jogBasis={joint || tab !== "jog" ? null : basis} trail={preview ? null : trail} playback={played} />
          </Suspense>
        </div>
        <div className="arm-bar arm-scene-footer">
          <span className="arm-legend"><b>X</b> <b>Y</b> <b>Z</b></span>
          {tab === "jog" && <span className="arm-direction chip accent mono">{target && jogLabel(target)}</span>}
          <span className="arm-frame-label" title={frameLabel}>{frameLabel}</span>
          {sample ? <span className="mono">X{sample.x.toFixed(1)} Y{sample.y.toFixed(1)} Z{sample.z.toFixed(1)}</span> :
            (warning || edge) && <button className="btn sm" onClick={() => select("health")}>{t("arm." + (warning ?? "edge"))}</button>}
        </div>
      </section>
      <div className="arm-side scroll" key={tab}>
        {tab === "jog" && <>
          <div className="arm-jog-prefs">
            <Segmented label={t("control.jog.title")} value={mode} onChange={setMode}
              options={[{ value: "cartesian", label: t("arm.cartesian") }, { value: "joint", label: t("control.joints.title") }]} />
            {!joint && <div className="arm-choice">
              <span className="label">{t("control.jog.frame")}</span>
              <select className="select" aria-label={t("control.jog.frame")} value={user ? "user:" + user : frame}
                onChange={e => {
                  const value = e.target.value;
                  ui.setToolFrameJog(id, value === "tool");
                  setUser(value.startsWith("user:") ? value.slice(5) : "");
                }}>
                <option value="base">{t("control.jog.frame.base")}</option>
                <option disabled={!toolSet} value="tool">{t("control.jog.frame.tool")} · TCP</option>
                {!frames.length && <option disabled>{t("arm.user")}</option>}
                {user && !work && <option value={"user:" + user}>{t("arm.frameMissing")}</option>}
                {frames.map(f => <option key={f.name} value={"user:" + f.name}>{t("arm.user")} · {f.name}</option>)}
              </select>
              <button className="btn ghost sm" onClick={() => select("setup")}>{t("arm.setup")}</button>
            </div>}
          </div>
          {joint ? <JointPad limits={limits} angles={robot.joints ?? null} jog={jog} reason={blocked} /> :
            <JogPad axes={profile.axes} jog={jog} reason={blocked} />}
          {jog.outOfReach && <p className="ctl-note" role="alert">{t(!joint && wristStraight(robot.joints) ? "control.ready.straight" : "control.ready.outOfReach")}</p>}
          <div className="arm-options" data-task="jog">
            {!joint && <Choice label={t("control.jog.step")} values={values([0.2, 1, 5, 10], step)} value={step} change={setStep} unit="mm" />}
            <Choice label={t("control.jog.step")} values={[0.2, 1, 5, 10]} value={angle} change={setAngle} unit="°" />
            {!joint && <Choice label={t("control.jog.feed")} values={values([5, 20, 50, 100], speed)} value={speed} change={setSpeed} unit="mm/s" />}
            {(joint || !user) && <Choice label={t(joint ? "control.jog.feed" : "arm.turn")} values={[1, 5, 10, 30]} value={turn} change={setTurn} unit="°/s" />}
          </div>
          <p className="ctl-hint">
            <span>
              {blocked ?? t(joint ? "control.joints.hint" : user ? "arm.stepOnly" : "control.jog.hint")}
              {!blocked && !joint && !user && <span className="keys-only"> {t("control.jog.keys")}</span>}
            </span>
          </p>
          {motion}
        </>}
        {tab === "teach" && <ArmTeaching id={id} model={teaching} robot={robot} actions={actions} moveReason={moveReason ?? (warning && t("arm." + warning))} />}
        {tab === "io" && <IoSection device={device} robot={robot} elbot={profile.family === "elbot"} reason={reason} readReason={readReason} actions={actions} />}
        {tab === "setup" && <>{effector}<CellSection device={device} robot={robot} arm /></>}
        {tab === "health" && <ArmHealth device={device} profile={profile} robot={robot} actions={actions} reason={reason} readReason={diagnosticReason} />}
      </div>
    </div>
  </div>;
}
