import { IconSchool, IconFocus2, IconCircleCheck } from "@tabler/icons-react";
import { lazy, Suspense, useEffect, useRef, useState } from "react";
import { diagnosticText } from "../../i18n/diagnosticsVi";
import { programsHoldCell } from "../../api/motionReadiness";
import { isTauri } from "../../api";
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
import { TaskCue } from "../../components/TaskCue";
import { TaskGuide } from "../../components/TaskGuide";
import { LessonFigure } from "./LessonFigure";
import { advice, lessonScene } from "./coaching";
import { TaskSteps } from "../../components/TaskSteps";
import { numeric, evaluateLesson, feedSource, fixedSource, lessons, batchState, topics, taught } from "./course";
import { byId, isBatch, shuffle } from "./curriculum";
import { Assembly, ModelLab, Recovery, ScaleLab } from "./Exercises";
import { useInspection } from "./useInspection";
import { Exam } from "./Exam";
import { NewProjectWizard } from "../templates/NewProjectWizard";
import { Spinner } from "../../components/Spinner";
import "./learn.css";
import { grade, restore, resumeGuide, save, type Mode } from "./progress";
import { isActive } from "../../api/programState";
import "./guide.css";

import { practiceRobot } from "./elbot/course";
import { resumeElbot } from "./elbot/session";
const ElbotGuide = lazy(() => import("./elbot/ElbotGuide"));
const AcademyHome = lazy(() => import("./AcademyHome"));

interface Props { active?: string; setup(): void }

export function useGuideSession() {
  const local = useAccess(s => s.status?.door !== "remote");
  const project = useApp(s => s.project);
  const feeder = useApp(s => feederProject(s.vars));
  const devices = useDevices();
  const arm = useApp(s => practiceRobot(devices, s.vars));
  const packing = useApp(s => numeric(s.vars.PackingCapacity) > 0) && devices.length === 2 &&
    devices.every(d => d.config.link.type === "simulated") && devices.some(d => d.config.profile === "modbus-io");
  const robot = feederRobot(packing ? devices.filter(d => d.config.profile !== "modbus-io") : devices);
  const session = project && projectKey(project);
  const step = useTask(s => s.observer?.key === session ? s.observer.step : undefined);
  if (local && session && arm) return { session, device: arm.config.id, step, arm: true };
  return local && session && robot && (feeder || packing) ? { session, device: robot.config.id, step, packing } : null;
}

export function Guide({ session, step, device, packing, arm, ...props }: Props & { arm?: boolean; packing?: boolean; session: string; step?: number; device: string }) {
  const t = useT();
  const [pointers, setPointers] = useState(true);
  const exam = useApp(s => !!s.vars.AcademyExam);
  const [home, setHome] = useState<"map" | "watch" | "exam">();
  const [revision, setRevision] = useState(0);
  if (!step) return <button className="btn guide-open" title={t("guide.resume")}
    onClick={() => arm ? resumeElbot(session) : resumeGuide(session)}>
    <IconSchool size={16} aria-hidden/><span>{t("ac.title")}</span>
  </button>;
  if (arm) return <Suspense fallback={<Spinner/>}><ElbotGuide key={session + "/" + step + "/" + revision}
    session={session} id={step} device={device} restart={() => setRevision(n => n + 1)}/></Suspense>;
  if (packing) return <PackingGuide/>;
  if (exam) return <Exam key={session + revision} session={session} device={device} restart={() => setRevision(n => n + 1)}/>;
  return <>
    {home === "exam" ? <NewProjectWizard initial="feeder" guided launch={{ id: 1, mode: "exam" }} onClose={() => setHome(undefined)}/> :
      home && <Suspense fallback={<Spinner/>}><AcademyHome session={session} initial={step} watch={home === "watch"}
        close={() => setHome(undefined)} exam={() => setHome("exam")} start={(id, mode) => {
          if (programsHoldCell(useApp.getState().cell)) return;
          if (id !== step || mode !== restore(session).mode) {
            resumeGuide(session, id, mode);
            setRevision(n => n + 1);
          }
          setHome(undefined);
        }}/></Suspense>}
    <Lesson show={setHome} key={session + "/" + step + "/" + revision}
    pointers={pointers} toggle={() => setPointers(v => !v)} restart={() => setRevision(v => v + 1)} session={session} id={step} device={device} {...props}/>
  </>;
}

interface LessonProps extends Props {
  session: string;
  id: number;
  device: string;
  show(view: "map" | "watch" | "exam"): void;
  pointers: boolean;
  toggle(): void;
  restart(): void;
}

function Lesson({ session, id, device, active, setup, pointers, toggle, restart, show }: LessonProps) {
  const t = useT();
  const app = useApp();
  const facts = useTask(s => s.observer?.facts) ?? {};
  const selected = useUi(s => s.activeProgram);
  const [reveal, setReveal] = useState(0);
  const robot = app.devices[device];
  const state = robot.state.robot;
  const connected = robot.connection === "connected";
  const busy = programsHoldCell(app.cell);
  const lesson = byId(id);
  const { skill } = lesson;
  const [progress, setProgress] = useState(() => restore(session));
  const completed = progress.done;
  const solo = !!facts.solo;
  const mode = solo ? "solo" : "guided";
  const [errors, setErrors] = useState(0);
  const [answers] = useState(() => shuffle(["yes", "no"]));
  const [count, setCount] = useState("");
  const mistake = () => setErrors(n => n + 1);
  const [checks, setChecks] = useState<string[]>([]);
  const [wrong, setWrong] = useState(false);
  const [creating, setCreating] = useState(false);
  const passed = completed.includes(id) && !facts.retry;
  const quiz = useRef<HTMLDivElement>(null);
  const batch = batchState(app, facts, skill === "operator");
  const sample = skill === "fixed" || skill === "feed";
  const program = sample ? facts.created : batch.main;
  const worker = program && app.workers[program];
  const proof = useInspection(batch, isBatch(skill));
  const tasks = evaluateLesson(id, app, robot, facts, checks, active, batch);
  const ready = tasks.every(Boolean);
  const next = tasks.indexOf(false);
  const scene = lessonScene(id, batch.success && isBatch(skill));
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
  const go = (step: number, nextMode: Mode = mode) => {
    if (busy || creating) return;
    resumeGuide(session, step, nextMode);
    if (step === id) restart();
  };

  const previous = useRef(state);
  useEffect(() => {
    const last = previous.current;
    previous.current = state;
    const report = taskReporter();
    if (skill === "wrist" && facts.jog === "w+" && state?.homed === "homed" && state.positionTrusted && (state.position?.w ?? 0) > 0) report("turned");
    if (skill === "vacuum" && state?.homed === "homed" && state.positionTrusted && (state.position?.z ?? -Infinity) >= -672 && state.endEffector?.on && !last?.endEffector?.on) report("tool");
    if (!worker || !program) return;
    if (isActive(worker.state)) report("running", runKey(worker));
  }, [id, state, worker, program, facts.jog]);

  useEffect(() => {
    if (skill === "tour" && active === "workspace") taskReporter()("workspace");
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
    if (["tool", "transfer"].includes(lesson.scene)) {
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
      const source = skill === "fixed" ? fixedSource : feedSource;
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
    observeTask(session, id, solo ? { solo: "yes" } : {});
    const report = taskReporter();
    report("retry");
    if (sample && facts.created && app.programs[facts.created]) report("created", facts.created);
    restart();
  };
  const locked = busy || creating;
  const hint = advice(id, tasks, app, robot, facts, batch);
  const blocked = !connected || !!state?.stopped;
  const practice = !passed && !ready;
  const panel = solo && !blocked ? undefined : hint.panel;
  const needsPanel = panel && (active !== panel || (panel === "program" && selected !== program));
  const target = !locked && (practice || blocked) && !needsPanel ? hint.target : undefined;
  const fallback = target === "move" ? "goto" : target === "point" ? "points" : undefined;
  const missing = taught.filter((_, i) => !tasks[i]).map(row => row[0]).join(", ");
  const failed = worker && (worker.state === "failed" || worker.state === "faulted") &&
    (skill === "operator" ? facts.operator : facts.running) === runKey(worker);
  const links: readonly string[] = lesson.panels;
  const check = (name: string, label: string) => <label key={name}>
    <input type="checkbox" checked={checks.includes(name)} onChange={() => toggleCheck(name)}/> {label}
  </label>;
  const steps = <TaskSteps labels={[1, 2, 3].map(n => text(String(n)))} done={tasks}/>;
  const answer = (correct: boolean) => {
    setWrong(!correct);
    if (!correct) { mistake(); return; }
    taskReporter()("retry", "");
    const result = grade(progress, id, mode, errors);
    save(session, result);
    setProgress(result);
  };

  const exercise = { mark, mistake, solo };
  const tools = <div className="learn-bar guide-tools">
    <button className="btn ghost sm" disabled={locked} onClick={() => show("map")}>{t("learn.route")}</button>
    {!solo && <button className="btn ghost sm" disabled={locked} onClick={() => show("watch")}>{t("learn.watch")}</button>}
    <button className="btn sm" disabled={locked} onClick={() => go(id, solo ? "guided" : "solo")}>{t(solo ? "learn.guided" : "learn.solo")}</button>
  </div>;
  return <TaskGuide tools={tools} title={t("ac.title")} status={t(solo ? "learn.solo" : "ac.status")} current={id} completed={completed}
    lessons={lessons.map(n => ({ id: n, name: t(`ac.${n}.title`) }))}
    passed={passed} locked={locked} go={go} retry={retry} pointers={pointers && !solo} toggle={solo ? undefined : toggle}
    close={() => useTask.setState({ observer: null })}>
    {!solo && pointers && target && <TaskCue target={target} label={t("guide.cue." + target, { name: hint.point ?? "" })}
      fallback={fallback ? { target: fallback, label: t("guide.cue." + fallback) } : undefined} reveal={reveal}/>}
    {proof.failed && <button className="btn sm" onClick={proof.retry}>{t("learn.retryInspection")}</button>}
    {proof.cells && !batch.success && <span className="guide-alert">{t("learn.checkSlots", {
      cells: proof.cells.flatMap((c, i) => c === "ok" ? [] : [i + 1]).join(", "),
    })}</span>}
    <strong className="guide-goal">{solo ? t("learn.objective." + id) : text("goal")}</strong>
    {practice && !solo && <div className="guide-current"><strong>{next + 1}/3</strong> {text(String(next + 1))}</div>}
    {(!passed || batch.current || !isBatch(skill)) &&
      <LessonFigure cells={proof.cells} id={id} robot={state} batch={batch} next={next} busy={busy}/>}
    {blocked && <p className="guide-alert" role="status">{t(connected ? "guide.stopHelp" : "guide.connect")}</p>}
    {failed && <p className="guide-alert" role="alert">{t("guide.error")} {worker.error && diagnosticText(worker.error)}</p>}
    {(!solo || sample) && practice && !blocked && !locked && hint.help &&
      <p role="status" className="guide-alert">{t("guide." + hint.help, { names: missing })}</p>}
    {(practice || blocked) && !busy && <div className="guide-actions">
      {needsPanel && <button className="btn primary sm" disabled={creating} onClick={() => open(panel)}>
        {t("guide.go", { panel: t(getPanel(panel)!.titleKey) })}
      </button>}
      {!solo && hint.jump && <button className="btn sm" disabled={locked} onClick={() => go(hint.jump!)}>
        {t(hint.jump === 5 ? "guide.teach" : "guide.refill")}
      </button>}
      {sample && facts.assembled && (!facts.created || !app.programs[facts.created]) && !hint.help &&
        <button className="btn primary sm" disabled={locked || blocked} onClick={() => void create()}>{t("guide.createProgram")}</button>}
      {!solo && target && <button className="btn sm" onClick={() => {
        if (!pointers) toggle();
        setReveal(value => value + 1);
      }}><IconFocus2 size={15}/>{t("guide.show")}</button>}
      {links.filter(kind => kind !== panel && (kind !== active || (sample && kind === "program" && selected !== program))).map(kind =>
        <button key={kind} className="btn ghost sm" onClick={() => open(kind)}>{t(getPanel(kind)!.titleKey)}</button>)}
    </div>}
    {["region", "model", "feed"].includes(skill) && facts.detected && !passed && <span role="status">{t("guide.detected", { n: facts.detected })}</span>}
    {practice ? <>
      <div className="guide-line"><strong>{t("guide.practice", { n: tasks.filter(Boolean).length })}</strong>
        {busy && <span className="chip accent">{t("guide.live")}</span>}
      </div>
      {!solo && steps}
      {skill === "tour" && <label>{t("learn.pockets")}
        <input className="input" inputMode="numeric" value={count} onChange={e => {
          setCount(e.target.value);
          setChecks(Number(e.target.value) === batch.total ? ["pockets"] : []);
        }}/>
      </label>}
      {sample && !facts.assembled && (skill === "feed" || tasks[0]) &&
        <Assembly kind={skill} {...exercise} complete={() => taskReporter()("assembled")}/>}
      {skill === "scale" && !tasks[2] && <ScaleLab {...exercise}/>}
      {skill === "model" && !checks.includes("classified") && <ModelLab {...exercise}/>}
      {skill === "recovery" && <Recovery {...exercise} checks={checks}/>}
      {skill === "operator" && <>
        <div className="guide-actions"><button className={tasks[0] ? "btn" : "btn primary"} disabled={busy} onClick={setup}>{t("op.menu.setup")}</button>
          <button className={tasks[0] && !tasks[1] ? "btn primary" : "btn"} disabled={busy} onClick={() => void access.enterOperator()}>{t("op.menu.open")}</button></div>
        {tasks[1] && check("journal", t("guide.journal"))}
      </>}
      {skill === "review" && <>
        {topics.map(topic => check(topic, t("ac." + topic)))}
        <strong>{t("learn.limit")}</strong>
        <button className="btn sm" onClick={() => { mistake(); setWrong(true); }}>{t("learn.transfer")}</button>
        <button className="btn sm" onClick={() => { mark("limits"); setWrong(false); }}>{t("learn.check")}</button>
      </>}
    </> : <>
      <details><summary>{passed ? t("guide.passed") : t("guide.review")}</summary>{passed ? t("guide.readyAgain") : steps}</details>
      <div className="guide-quiz" ref={quiz}>
        {passed ? <>
          <strong className="guide-ok"><IconCircleCheck size={18}/>{t(completed.length === lessons.length ? "ac.finish" : "ac.complete")}</strong>
          <span>{text("why")}</span>
          {progress.results[id] && <span>{t("learn.best", { n: progress.results[id].best })}</span>}
          {skill === "review" && <button className="btn primary" disabled={locked} onClick={() => show("exam")}>{t("learn.newExam")}</button>}
        </> : <>
          <span className="guide-ok"><IconCircleCheck size={16}/>{t("guide.pending")}</span>
          <strong>{text("quiz")}</strong>
          {answers.map(value =>
            <button key={value} className="btn" disabled={locked || blocked} onClick={() => answer(value === "yes")}>{text(value)}</button>)}
        </>}
      </div>
    </>}
    {wrong && <p className="guide-alert" role="status">{t("guide.tryAgain")}{!solo && " · " + text("why")}</p>}
    {!solo && !passed && <details><summary>{t("guide.solution")}</summary>{text("hint")}</details>}
    {!solo && practice && <details><summary>{t("learn.concept")}</summary>{t("learn.concept." + id)}</details>}
    {!solo && practice && <details><summary>{t("ac.why")}</summary>{text("why")}</details>}
  </TaskGuide>;
}

function PackingGuide() {
  const t = useT();
  const app = useApp();
  const value = (key: string) => numeric(app.vars[key]) || 0;
  const taken = Math.max(0, value("Practice.Taken") - value("Taken0"));
  const released = Math.max(0, value("Practice.PutDown") - value("Released0"));
  return <aside className="guide" aria-label={t("pack.title")}>
    <header><div className="guide-head"><IconSchool size={16}/><strong>{t("pack.title")}</strong>
      <button className="ws-icon-btn" aria-label={t("guide.close")} onClick={() => useTask.setState({ observer: null })}>×</button>
    </div><span>{t("ac.status")}</span></header>
    <div className="guide-body scroll">
      <p>{t(isTauri ? "pack.help" : "pack.simOnly")}</p>
      <span>{t("pack.capacity")} · {value("PackingCapacity")}</span>
      <div className="guide-actions">{["vision","variables","control","program","workspace","production"].map(k =>
        <button key={k} className="btn sm" onClick={() => openPanel(k)}>{t(getPanel(k)!.titleKey)}</button>)}</div>
      <strong>{t("pack.live", { n: value("Made"), p: taken, r: released })}</strong>
      <strong>{t("pack.boxes", { n: value("Full"), s: value("Short") })}</strong>
      <span>W · {value("PickA").toFixed(1)}° → 0°</span>
    </div>
  </aside>;
}
