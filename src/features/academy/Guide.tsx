import { IconSchool, IconFocus2, IconCircleCheck } from "@tabler/icons-react";
import { useEffect, useRef, useState } from "react";
import { useT } from "../../i18n";
import { newProgramWith, setProgramDevice } from "../../panels/program/programActions";
import { useApp, useDevices } from "../../store/app";
import { ui, useUi } from "../../store/ui";
import { getPanel, openPanel } from "../../workspace/panels";
import { setTaskScene, observeTask, projectKey, runKey, taskReporter, useTask } from "../../workspace/tasks";
import { access, useAccess } from "../access/accessStore";
import { cellUi } from "../cellmap/cellStore";
import { robot3dUi } from "../robot3d/robot3dStore";
import { feederProject, feederRobot } from "../templates/feeder";
import { TaskCue } from "../ui/TaskCue";
import { TaskGuide } from "../ui/TaskGuide";
import { LessonFigure } from "./LessonFigure";
import { advice, lessonScene } from "./coaching";
import { TaskSteps } from "../ui/TaskSteps";
import { evaluateLesson, faults, feedSource, fixedSource, lessons, batchState, course, topics, taught } from "./course";
import { restore, resumeGuide, storage } from "./progress";
import { isActive } from "../../api/programState";
import "./guide.css";

interface Props { active?: string; setup(): void }

export function useGuideSession() {
  const local = useAccess(s => s.status?.door !== "remote");
  const project = useApp(s => s.project);
  const feeder = useApp(s => feederProject(s.vars));
  const robot = feederRobot(useDevices());
  const session = project && projectKey(project);
  const step = useTask(s => s.observer?.key === session ? s.observer.step : undefined);
  return local && session && robot && feeder ? { session, device: robot.config.id, step } : null;
}

export function Guide({ session, step, device, ...props }: Props & { session: string; step?: number; device: string }) {
  const t = useT();
  const [pointers, setPointers] = useState(true);
  const [revision, setRevision] = useState(0);
  if (!step) return <button className="btn guide-open" onClick={() => resumeGuide(session)}>
    <IconSchool size={16}/>{t("ac.title")}
  </button>;
  return <Lesson key={session + "/" + step + "/" + revision}
    pointers={pointers} toggle={() => setPointers(v => !v)} restart={() => setRevision(v => v + 1)} session={session} id={step} device={device} {...props}/>;
}

interface LessonProps extends Props {
  session: string;
  id: number;
  device: string;
  pointers: boolean;
  toggle(): void;
  restart(): void;
}

function Lesson({ session, id, device, active, setup, pointers, toggle, restart }: LessonProps) {
  const t = useT();
  const app = useApp();
  const facts = useTask(s => s.observer?.facts) ?? {};
  const selected = useUi(s => s.activeProgram);
  const [reveal, setReveal] = useState(0);
  const robot = app.devices[device];
  const state = robot.state.robot;
  const connected = robot.connection === "connected";
  const busy = app.cell.running.length > 0 || app.cell.mode === "autoRunning";
  const lesson = course[id - 1];
  const [completed, setCompleted] = useState(() => restore(session).done);
  const [checks, setChecks] = useState<string[]>([]);
  const [wrong, setWrong] = useState(false);
  const [creating, setCreating] = useState(false);
  const [scale, setScale] = useState("");
  const passed = completed.includes(id) && !facts.retry;
  const quiz = useRef<HTMLDivElement>(null);
  const batch = batchState(app, facts, id === 14);
  const program = id === 6 || id === 11 ? facts.created : batch.main;
  const worker = program && app.workers[program];
  const tasks = evaluateLesson(id, app, robot, facts, checks, active, batch);
  const ready = tasks.every(Boolean);
  const next = tasks.indexOf(false);
  const scene = lessonScene(id, batch.success && [10, 12, 14].includes(id));
  useEffect(() => {
    setTaskScene(scene);
    return () => setTaskScene();
  }, [scene]);
  useEffect(() => {
    if (ready || passed) quiz.current?.scrollIntoView({ block: "nearest" });
  }, [ready, passed]);
  const text = (field: string) => t(`guide.${id}.${field}`);
  const l = (field: string) => t(`ac.${id}.${field}`);
  const mark = (key: string) => setChecks(old => old.includes(key) ? old : [...old, key]);
  const toggleCheck = (key: string) => setChecks(old => old.includes(key) ? old.filter(k => k !== key) : [...old, key]);
  const go = (step: number) => {
    if (busy || creating) return;
    observeTask(session, step);
  };

  useEffect(() => {
    try { localStorage.setItem(storage(session), JSON.stringify({ step: id, done: completed })); }
    catch { /* The guide is usable without persistent browser storage. */ }
  }, [session, id, completed]);

  const previous = useRef(state);
  useEffect(() => {
    const last = previous.current;
    previous.current = state;
    const report = taskReporter();
    if (id === 2 && facts.jog === "w+" && state?.homed === "homed" && state.positionTrusted && (state.position?.w ?? 0) > 0) report("turned");
    if (id === 4 && state?.homed === "homed" && state.positionTrusted && (state.position?.z ?? -Infinity) >= -672 && state.endEffector?.on && !last?.endEffector?.on) report("tool");
    if (!worker || !program) return;
    if (isActive(worker.state)) report("running", runKey(worker));
  }, [id, state, worker, program, facts.jog]);

  useEffect(() => {
    if (id === 1 && active === "workspace") taskReporter()("workspace");
  }, [id, active]);

  const open = (kind: string) => {
    if (kind === "workspace") {
      robot3dUi.setShow(true);
      cellUi.setShow(true);
    }
    if (kind === "program" && program && app.programs[program]) ui.setActiveProgram(program);
    openPanel(kind);
  };
  // The dock queues requests until it has restored the project's layout.
  useEffect(() => {
    if ([2, 3, 4, 5, 10, 12].includes(id)) {
      robot3dUi.setShow(true);
      cellUi.setShow(true);
    }
    open(lesson.panels[0]);
  }, [lesson]);

  const create = async () => {
    if (creating || busy || !connected || !feederRobot(Object.values(useApp.getState().devices))) return;
    const report = taskReporter();
    setCreating(true);
    try {
      const source = id === 6 ? fixedSource : feedSource;
      const meta = await newProgramWith(l("title"), () => source(device, t("templates.feeder.only")));
      if (meta && useApp.getState().project?.path === app.project?.path) {
        await setProgramDevice(meta.id, device);
        report("created", meta.id);
        openPanel("program");
      }
    } finally { setCreating(false); }
  };

  const retry = () => {
    if (busy || creating) return;
    observeTask(session, id);
    const report = taskReporter();
    report("retry");
    if (facts.created && app.programs[facts.created]) report("created", facts.created);
    restart();
  };
  const locked = busy || creating;
  const hint = advice(id, tasks, app, robot, facts, batch);
  const blocked = !connected || !!state?.stopped;
  const practice = !passed && !ready;
  const panel = hint.panel;
  const needsPanel = panel && (active !== panel || (panel === "program" && selected !== program));
  const target = !locked && (practice || blocked) && !needsPanel ? hint.target : undefined;
  const fallback = target === "move" ? "goto" : target === "point" ? "points" : undefined;
  const missing = taught.filter((_, i) => !tasks[i]).map(row => row[0]).join(", ");
  const sample = id === 6 || id === 11;
  const failed = worker && (worker.state === "failed" || worker.state === "faulted") &&
    (id === 14 ? facts.operator : facts.running) === runKey(worker);
  const links: readonly string[] = lesson.panels;
  const check = (name: string, label: string) => <label key={name}>
    <input type="checkbox" checked={checks.includes(name)} onChange={() => toggleCheck(name)}/> {label}
  </label>;
  const steps = <TaskSteps labels={[1, 2, 3].map(n => text(String(n)))} done={tasks}/>;
  const answer = (correct: boolean) => {
    setWrong(!correct);
    if (!correct) return;
    taskReporter()("retry", "");
    setCompleted(old => old.includes(id) ? old : [...old, id]);
  };

  return <TaskGuide title={t("ac.title")} status={t("ac.status")} current={id} completed={completed}
    lessons={lessons.map(n => ({ id: n, name: t(`ac.${n}.title`) }))}
    passed={passed} locked={locked} go={go} retry={retry} pointers={pointers} toggle={toggle}
    close={() => useTask.setState({ observer: null })}>
    {pointers && target && <TaskCue target={target} label={t("guide.cue." + target, { name: hint.point ?? "" })}
      fallback={fallback ? { target: fallback, label: t("guide.cue." + fallback) } : undefined} reveal={reveal}/>}
    <strong className="guide-goal">{text("goal")}</strong>
    {practice && <div className="guide-current"><strong>{next + 1}/3</strong> {text(String(next + 1))}</div>}
    {(!passed || batch.current || ![10, 12, 14].includes(id)) &&
      <LessonFigure id={id} robot={state} batch={batch} next={next} busy={busy}/>}
    {blocked && <p className="guide-alert" role="status">{t(connected ? "guide.stopHelp" : "guide.connect")}</p>}
    {failed && <p className="guide-alert" role="alert">{t("guide.error")} {worker.error?.message}</p>}
    {practice && !blocked && !locked && hint.help &&
      <p role="status" className="guide-alert">{t("guide." + hint.help, { names: missing })}</p>}
    {(practice || blocked) && !busy && <div className="guide-actions">
      {needsPanel && <button className="btn primary sm" disabled={creating} onClick={() => open(panel)}>
        {t("guide.go", { panel: t(getPanel(panel)!.titleKey) })}
      </button>}
      {hint.jump && <button className="btn sm" disabled={locked} onClick={() => go(hint.jump!)}>
        {t(hint.jump === 5 ? "guide.teach" : "guide.refill")}
      </button>}
      {sample && (!facts.created || !app.programs[facts.created]) && !hint.help &&
        <button className="btn primary sm" disabled={locked || blocked} onClick={() => void create()}>{t("guide.createProgram")}</button>}
      {target && <button className="btn sm" onClick={() => {
        if (!pointers) toggle();
        setReveal(value => value + 1);
      }}><IconFocus2 size={15}/>{t("guide.show")}</button>}
      {links.filter(kind => kind !== panel && kind !== active).map(kind =>
        <button key={kind} className="btn ghost sm" onClick={() => open(kind)}>{t(getPanel(kind)!.titleKey)}</button>)}
    </div>}
    {[7, 9, 11].includes(id) && facts.detected && !passed && <span role="status">{t("guide.detected", { n: facts.detected })}</span>}
    {practice ? <>
      <div className="guide-line"><strong>{t("guide.practice", { n: tasks.filter(Boolean).length })}</strong>
        {busy && <span className="chip accent">{t("guide.live")}</span>}
      </div>
      {steps}
      {id === 1 && <>
        {check("view", t("guide.view"))}
        {check("tray", t("guide.pockets", { n: batch.total }))}
      </>}
      {id === 8 && <>
        <label>{t("guide.scale")}
          <input className="input" inputMode="decimal" value={scale} onChange={e => {
            setScale(e.target.value);
            if (Number(e.target.value.replace(",", ".")) === 100) mark("scale");
            else setChecks([]);
          }}/>
        </label>
        {scale && !tasks[2] && <span className="guide-alert">{t("guide.scaleHelp")}</span>}
      </>}
      {id === 13 && <div className="guide-quiz">
        <strong>{t("guide.scenario")} · {t("ac." + faults[next])}</strong>
        {["empty", "full", "miss"].map(f => <button className="btn" key={f} onClick={() => {
          setWrong(f !== faults[next]);
          if (f === faults[next]) mark(f);
        }}>{t("ac.recover." + f)}</button>)}
      </div>}
      {id === 14 && <>
        <div className="guide-actions"><button className={tasks[0] ? "btn" : "btn primary"} disabled={busy} onClick={setup}>{t("op.menu.setup")}</button>
          <button className={tasks[0] && !tasks[1] ? "btn primary" : "btn"} disabled={busy} onClick={() => void access.enterOperator()}>{t("op.menu.open")}</button></div>
        {tasks[1] && check("journal", t("guide.journal"))}
      </>}
      {id === 15 && topics.map(topic => check(topic, t("ac." + topic)))}
    </> : <>
      <details><summary>{passed ? t("guide.passed") : t("guide.review")}</summary>{passed ? t("guide.readyAgain") : steps}</details>
      <div className="guide-quiz" ref={quiz}>
        {passed ? <>
          <strong className="guide-ok"><IconCircleCheck size={18}/>{t(completed.length === lessons.length ? "ac.finish" : "ac.complete")}</strong>
          <span>{text("why")}</span>
        </> : <>
          <span className="guide-ok"><IconCircleCheck size={16}/>{t("guide.pending")}</span>
          <strong>{text("quiz")}</strong>
          {(id % 2 ? ["yes", "no"] : ["no", "yes"]).map(value =>
            <button key={value} className="btn" disabled={locked || blocked} onClick={() => answer(value === "yes")}>{text(value)}</button>)}
        </>}
      </div>
    </>}
    {wrong && <p className="guide-alert" role="status">{t("guide.tryAgain")} · {text(id === 13 && practice ? "hint" : "why")}</p>}
    {!passed && <details><summary>{t("guide.solution")}</summary>{text("hint")}</details>}
    {practice && <details><summary>{t("ac.why")}</summary>{text("why")}</details>}
  </TaskGuide>;
}
