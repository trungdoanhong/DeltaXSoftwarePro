import { useEffect, useState } from "react";
import { IconSchool, IconX } from "@tabler/icons-react";
import { programsHoldCell } from "../../api/motionReadiness";
import { api } from "../../api";
import { isActive } from "../../api/programState";
import { useT } from "../../i18n";
import { newProgramWith, setProgramDevice } from "../../panels/program/programActions";
import { useApp, useProfile } from "../../store/app";
import { ui } from "../../store/ui";
import { refreshVision } from "../../store/vision";
import { getPanel, openPanel } from "../../workspace/panels";
import { observeTask, projectKey, runKey, setTaskScene, taskReporter, useTask } from "../../workspace/tasks";
import { visionOf } from "../templates/apply";
import { feederRobot } from "../templates/feeder";
import { cycleOrder, feederSections } from "../templates/plan";
import { TaskSteps } from "../../components/TaskSteps";
import { assessExam, batchState } from "./course";
import { Assembly } from "./Exercises";
import { restore, save } from "./progress";
import { useInspection } from "./useInspection";

export function Exam({ session, device, restart }: { session: string; device: string; restart(): void }) {
  const app = useApp();
  const robot = app.devices[device];
  const profile = useProfile(robot.config.profile);
  const facts = useTask(s => s.observer?.facts) ?? {};
  const t = useT();
  const busy = programsHoldCell(app.cell);
  const [writing, setWriting] = useState(false);
  const [errors, setErrors] = useState(0);
  const [draft, setDraft] = useState("");
  const batch = batchState(app, facts, false);
  const proof = useInspection(batch, true);
  const { main } = batch;
  const worker = main ? app.workers[main] : undefined;
  const { ready, qualified, pass, done, score } = assessExam(batch, facts);
  const locked = busy || writing;

  useEffect(() => {
    if (pass) save(session, { ...restore(session), examPassed: true });
  }, [pass, session]);
  useEffect(() => { openPanel("vision"); }, []);
  useEffect(() => {
    setTaskScene(pass ? "tray" : "transfer");
    return () => setTaskScene();
  }, [pass]);
  useEffect(() => {
    if (!worker || !isActive(worker.state)) return;
    const report = taskReporter();
    const key = runKey(worker);
    if (facts.running !== key && ready) report("qualified", key);
    report("running", key);
  }, [worker, ready, facts.running]);

  const current = () => {
    const state = useApp.getState();
    return !!state.project && projectKey(state.project) === session &&
      feederRobot(Object.values(state.devices))?.config.id === device && !!state.vars.AcademyExam &&
      !programsHoldCell(state.cell);
  };
  const retry = async () => {
    if (locked || !current() || robot.state.robot?.endEffector?.on) return;
    setWriting(true);
    try {
      await api.practiceWorldReset();
      if (!current()) return;
      observeTask(session, 1);
      restart();
    } catch (error) { ui.toastError(error); }
    finally { setWriting(false); }
  };
  const compose = async (order: string[]) => {
    if (!profile || !current() || locked) return;
    setWriting(true);
    try {
      await refreshVision();
      const job = useApp.getState().vision?.jobs.find(j => j.camera === "sim" && j.name === "Practice");
      if (!job || !current()) throw new Error(t("guide.calHelp"));
      const sections = feederSections(t, { ...profile, id: device }, visionOf(job));
      setDraft(order.flatMap(key => sections[key as typeof cycleOrder[number]]).join("\n"));
    } catch (error) { ui.toastError(error); }
    finally { setWriting(false); }
  };
  const publish = async () => {
    if (!draft || !current() || locked) return;
    const report = taskReporter();
    setWriting(true);
    try {
      // A new attempt still requires assembling the cycle. Reuse a matching
      // start program without overwriting any edits or changing the start list.
      if (main && app.programs[main]?.defaultDevice === device) {
        const previous = await api.getProgram(main);
        if (!current()) return;
        if (previous.source === draft) {
          report("created", main);
          ui.setActiveProgram(main);
          openPanel("program");
          return;
        }
      }
      const meta = await newProgramWith(t("learn.exam"), () => draft);
      if (!meta || !current()) return;
      await setProgramDevice(meta.id, device);
      if (!current()) return;
      report("created", meta.id);
      if (!Object.values(useApp.getState().programs).some(p => p.startOrder != null)) {
        await api.setProjectStartList([meta.id]);
      }
      openPanel("program");
    } catch (error) { ui.toastError(error); }
    finally { setWriting(false); }
  };
  return <aside className="guide learn-assessment" aria-label={t("learn.exam")}>
    <header>
      <div className="guide-head"><IconSchool size={16}/><strong>{t("learn.exam")}</strong>
        <button className="ws-icon-btn" disabled={writing} aria-label={t("guide.close")}
          onClick={() => useTask.setState({ observer: null })}><IconX size={16}/></button>
      </div>
      <div className="guide-line"><span className="chip accent">{t("ac.status")}</span><strong>{score}/100</strong></div>
      <progress max={100} value={score} aria-label={t("learn.exam")}/>
    </header>
    <div className="guide-body scroll">
      <div className="learn-bar">
        {["vision", "variables", "control", "program", "workspace"].map(kind =>
          <button key={kind} className="btn sm" onClick={() => openPanel(kind)}>{t(getPanel(kind)!.titleKey)}</button>)}
      </div>
      <strong>{t("learn.brief")}</strong>
      <div><TaskSteps labels={done.map((_, i) => t("learn.test." + i))} done={done}/></div>
      {!facts.created && !draft && <Assembly solo kind="exam" mistake={() => setErrors(n => n + 1)} complete={compose}/>}
      {!!draft && !facts.created && <>
        <details><summary>GScript</summary><pre className="scroll">{draft}</pre></details>
        <button className="btn primary" disabled={locked} onClick={publish}>{t("learn.publish")}</button>
      </>}
      {facts.created && main !== facts.created && <p className="guide-alert">{t("learn.startList")}</p>}
      {facts.dry === "failed" && <p className="guide-alert">{t("guide.dryFail")}</p>}
      {proof.failed && <button className="btn" onClick={proof.retry}>{t("learn.retryInspection")}</button>}
      {batch.current && <strong role="status">{t("guide.counts", { picked: batch.picked, released: batch.released })}</strong>}
      {batch.finished && !qualified && <p className="guide-alert">{t("learn.unqualified")}</p>}
      {batch.key && facts.rejected === batch.key && <p className="guide-alert">{t("guide.misplaced")}</p>}
      {pass && <strong className="guide-ok" role="status">{t("learn.certified")}</strong>}
      {!pass && restore(session).examPassed && <span className="muted">{t("learn.previousExam")}</span>}
      <span className="muted">{t("learn.errors", { n: errors })}</span>
    </div>
    <footer>{robot.state.robot?.endEffector?.on && !busy && <span>{t("guide.off")}</span>}
      <button className="btn sm" disabled={locked || !!robot.state.robot?.endEffector?.on}
        onClick={retry}>{t("learn.retryExam")}</button>
    </footer>
  </aside>;
}
