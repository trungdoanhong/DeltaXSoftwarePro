import { useEffect, useRef, useState } from "react";
import { api } from "../../../api";
import { diagnosticText } from "../../../i18n/diagnosticsVi";
import { programsHoldCell } from "../../../api/motionReadiness";
import { useT } from "../../../i18n";
import { newProgramWith, setProgramDevice } from "../../../panels/program/programActions";
import { useApp } from "../../../store/app";
import { ui } from "../../../store/ui";
import { getPanel, openPanel } from "../../../workspace/panels";
import { projectKey, taskReporter, useTask } from "../../../workspace/tasks";
import { pathsUi } from "../../paths/pathsUi";
import { Dialog } from "../../../components/Dialog";
import { TaskGuide } from "../../../components/TaskGuide";
import { TaskSteps } from "../../../components/TaskSteps";
import { grade, restore, save, type Mode } from "../progress";
import { answers, ids, interrupted, practiceRobot, program, samples, validTray } from "./course";
import ElbotDemo, { TrayMap } from "./ElbotDemo";
import { evidence } from "./evaluate";
import { resultKey, resumeElbot } from "./session";

interface Props { session: string; id: number; device: string; restart(): void }

export default function ElbotGuide({ session, id, device, restart }: Props) {
  const t = useT();
  const app = useApp();
  const task = useTask(s => s.observer);
  const key = resultKey(session);
  const [progress, setProgress] = useState(() => restore(key, ids));
  const [demo, show] = useState(false);
  const [busy, setBusy] = useState(false);
  const [answer, enter] = useState("");
  const [occupied, setOccupied] = useState("");
  const [wrong, warn] = useState(false);
  const [errors, setErrors] = useState(0);
  const [passed, pass] = useState(false);
  useEffect(() => {
    const state = useApp.getState();
    if (state.project && projectKey(state.project) === session && !programsHoldCell(state.cell)) openPanel("control");
  }, [session]);
  const quiz = useRef<HTMLDivElement>(null);
  const robot = app.devices[device];
  const created = task?.facts.created;
  const worker = created ? app.workers[created] : undefined;
  const ev = task && robot && evidence(id, robot, app.vars, task, worker);
  const complete = ev?.tasks.every(Boolean);
  useEffect(() => {
    if (complete || passed) quiz.current?.scrollIntoView({ block: "nearest" });
  }, [complete, passed]);
  if (!ev || !task || task.step !== id || task.key !== session) return null;

  const text = (field: string) => t("armLab." + id + "." + field);
  const solo = task.facts.solo === "yes";
  const mode = solo ? "solo" : "guided";
  const locked = busy || programsHoldCell(app.cell);
  const go = (step: number, next: Mode = mode) => {
    if (locked) return;
    resumeElbot(session, step, next);
    if (step === id) restart();
  };
  const missing = id >= 7 ? Object.entries(samples(id)).filter(([name]) => !app.vars[name]) : [];
  const current = () => {
    const state = useApp.getState();
    return useTask.getState().observer?.attempt === task.attempt && state.project && projectKey(state.project) === session &&
      !programsHoldCell(state.cell) && practiceRobot(Object.values(state.devices), state.vars)?.config.id === device;
  };
  const act = async (action: "fill" | "create" | "resume") => {
    if (locked || !current()) return;
    const record = taskReporter();
    setBusy(true);
    try {
      if (action === "fill") {
        for (const [name, value] of missing) {
          if (!current()) return;
          if (!useApp.getState().vars[name]) await api.setVar(name, value, true);
        }
      } else if (action === "resume" && ev.recovering && !ev.reset) {
        if (Number(occupied) !== interrupted) {
          setErrors(n => n + 1);
          warn(true);
          return;
        }
        await api.setVar("ElbotCount", { type: "number", value: interrupted }, true);
        record("reconciled", String(interrupted));
        warn(false);
      } else if (action === "create" && ev.setup) {
        const meta = await newProgramWith(text("title"), () => program(id, device));
        if (!meta || !current()) return;
        await setProgramDevice(meta.id, device);
        if (!current()) return;
        record("created", meta.id);
        openPanel("program");
      }
    } catch (error) { ui.toastError(error); }
    finally { setBusy(false); }
  };
  const validate = () => {
    if (!complete || locked || passed || !answer.trim()) return;
    if (Number(answer) !== answers[id-1]) {
      setErrors(n => n + 1);
      warn(true);
      return;
    }
    const result = grade(progress, id, mode, errors);
    save(key, result);
    setProgress(result);
    pass(true);
    warn(false);
  };
  const next = ev.tasks.indexOf(false);
  const result = progress.results[id];
  const count = task.facts.runProof && worker ? ev.count : id === 10 ? interrupted : 0;
  const problem = !ev.connected ? "connect" : id >= 3 && id !== 5 && id !== 10 && !ev.homed ? "home"
    : id >= 6 && !ev.tcpOk ? "tool" : id >= 7 && !missing.length && (id !== 8 || task.facts.traySaved) &&
      (id !== 10 || ev.reset) && !ev.setup ? "geometry" : task.trial && ev.setup && !ev.checked ? "review" : null;
  const tools = <div className="learn-bar guide-tools">
    {!solo && <button className="btn sm" disabled={locked} onClick={() => show(true)}>{t("learn.watch")}</button>}
    <button className="btn sm" disabled={locked} onClick={() => go(id, solo ? "guided" : "solo")}>
      {t(solo ? "learn.guided" : "learn.solo")}
    </button>
  </div>;
  return <TaskGuide tools={tools} title={t("armLab.title")} status={t(solo ? "learn.solo" : "ac.status")}
    lessons={ids.map(n => ({ id: n, name: t("armLab." + n + ".title") }))}
    current={id} completed={progress.done} passed={passed} pointers={!solo} locked={locked}
    close={() => useTask.setState({ observer: null })} go={go} retry={() => go(id)}>
    {demo && <Dialog open title={text("title")} width={820} onClose={() => show(false)}>
      <ElbotDemo id={id}/>
    </Dialog>}
    <strong className="guide-goal">{text(solo ? "challenge" : "goal")}</strong>
    {id >= 8 && <TrayMap count={count} two={id === 9}/>}
    {!passed && <>
      {solo && <span className="muted">{t("armLab.evidence", {
        n: ev.tasks.filter(Boolean).length, total: ev.tasks.length,
      })}</span>}
      {!solo && next >= 0 && <div className="guide-current"><strong>{next+1}/{ev.tasks.length}</strong> {text(String(next+1))}</div>}
      {!solo && <TaskSteps labels={ev.tasks.map((_, i) => text(String(i+1)))} done={ev.tasks}/>}
      {problem && <p role="status" className="guide-alert">{t("armLab." + problem)}</p>}
      {worker?.error && <p role="alert" className="guide-alert">{t("error.scriptFault")} {diagnosticText(worker.error)}</p>}
      {!solo && <p>{text("hint")}</p>}
      {id === 10 && ev.recovering && !ev.reset && <div className="guide-quiz"><label>{t("armLab.occupied")}
        <input className="input" type="number" min={0} max={8} value={occupied}
          onChange={e => { setOccupied(e.target.value); warn(false); }}/></label>
        <button className="btn sm" disabled={locked || !occupied} onClick={() => void act("resume")}>{t("armLab.confirm")}</button>
      </div>}
      <div className="guide-actions">
        <button className="btn sm" onClick={() => openPanel("control")}>{t(getPanel("control")!.titleKey)}</button>
        {!!missing.length && <button className="btn sm" disabled={locked} onClick={() => void act("fill")}>
          {t("armLab.fill", { names: missing.map(([name]) => name).join(", ") })}
        </button>}
        {(id === 8 || id > 8 && !validTray(app.vars.Tray)) && !missing.length &&
          <button className="btn sm" disabled={locked} onClick={() => pathsUi.open("tray")}>{t("paths.tray.title")}</button>}
        {id >= 7 && (created && app.programs[created] ?
          <button className="btn sm" onClick={() => { ui.setActiveProgram(created); openPanel("program"); }}>
            {t(getPanel("program")!.titleKey)}
          </button> :
          <button className="btn primary sm" disabled={locked || !ev.setup} onClick={() => void act("create")}>
            {t("guide.createProgram")}
          </button>)}
      </div>
    </>}
    <div className="guide-quiz" ref={quiz}>
      {passed ? <strong className="guide-ok">{t(progress.done.length === ids.length ? "armLab.finish" : "ac.complete")}</strong>
        : complete && <><label>{text("quiz")}
          <input className="input" type="number" value={answer} onChange={e => { enter(e.target.value); warn(false); }}/>
        </label>
        <button className="btn primary" disabled={locked || !answer} onClick={validate}>{t("learn.validate")}</button></>}
      {wrong && <span role="alert" className="guide-alert">{t("guide.tryAgain")}{!solo && " · " + text("look")}</span>}
      {result && <span>{t("pack.score", { n: result.best, m: result.mistakes })}</span>}
    </div>
  </TaskGuide>;
}
