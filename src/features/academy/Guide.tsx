import { IconSchool, IconX, IconArrowLeft, IconArrowRight } from "@tabler/icons-react";
import { useEffect, useState } from "react";
import { useT } from "../../i18n";
import { newProgramWith, setProgramDevice } from "../../panels/program/programActions";
import { useApp, useDevices } from "../../store/app";
import { ui } from "../../store/ui";
import { getPanel, openPanel } from "../../workspace/panels";
import { observeTask, projectKey, runKey, taskReporter, useTask } from "../../workspace/tasks";
import { access, useAccess } from "../access/accessStore";
import { cellUi } from "../cellmap/cellStore";
import { robot3dUi } from "../robot3d/robot3dStore";
import { feederProject, feederRobot, readFeederTray } from "../templates/feeder";
import { TaskSteps } from "../ui/TaskSteps";
import { evaluateLesson, faults, feedSource, fixedSource, lessons, numeric, course, topics } from "./course";
import { restore, resumeGuide, storage } from "./progress";
import { isActive, startList } from "../../api/programState";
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
  if (!step) return <button className="btn guide-open" onClick={() => resumeGuide(session)}>
    <IconSchool size={16}/>{t("ac.title")}
  </button>;
  return <Lesson key={session + "/" + step} session={session} id={step} device={device} {...props}/>;
}

function Lesson({ session, id, device, active, setup }: Props & { session: string; id: number; device: string }) {
  const t = useT();
  const app = useApp();
  const facts = useTask(s => s.observer?.facts);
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
  const [fault, setFault] = useState("");
  const passed = completed.includes(id);
  const main = startList(Object.values(app.programs))[0]?.id;
  const program = id === 6 || id === 11 ? facts?.created : main;
  const worker = program && app.workers[program];
  const rows = readFeederTray(app.vars.Tray?.value)!;
  const tasks = evaluateLesson(id, app, robot, facts ?? {}, checks, active);
  const ready = tasks.every(Boolean);
  const l = (field: string) => t(`ac.${id}.${field}`);
  const mark = (key: string) => setChecks(old => old.includes(key) ? old : [...old, key]);
  const toggle = (key: string) => setChecks(old => old.includes(key) ? old.filter(k => k !== key) : [...old, key]);
  const go = (step: number) => {
    if (busy || creating) return;
    observeTask(session, step);
  };

  useEffect(() => {
    try { localStorage.setItem(storage(session), JSON.stringify({ step: id, done: completed })); }
    catch { /* The guide is usable without persistent browser storage. */ }
  }, [session, id, completed]);

  useEffect(() => {
    const report = taskReporter();
    if (id === 2 && state?.homed === "homed" && state.positionTrusted && state.position?.w) report("turned");
    if (id === 4 && state?.homed === "homed" && state.endEffector?.on) report("tool");
    if (!worker || !program) return;
    if (isActive(worker.state)) report("running", runKey(worker));
  }, [id, state, worker, program]);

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

  const nextTarget = () => {
    if (busy || !connected) return "";
    if (state?.stopped) return "home";
    if (ready || passed) return "";
    if (id === 2 && tasks[0]) return "jog";
    if (id === 6 && !tasks[1]) return "";
    if (id === 11 && !tasks[0]) return "";
    if (id === 12 && tasks[0]) return "run";
    if (id === 7 && tasks[0] && !tasks[1]) return "region";
    if ([7, 9, 11].includes(id) && tasks[1]) return facts?.output ? "detect" : "output";
    return lesson.target;
  };
  const target = nextTarget();
  const shortcuts: readonly string[] = lesson.panels;
  const links = state?.stopped && !shortcuts.includes("control") ? [...shortcuts, "control"] : shortcuts;
  const locate = () => {
    const control = Array.from(document.querySelectorAll<HTMLElement>(`.wb [data-task="${target}"]`))
      .find(node => node.getClientRects().length);
    control?.scrollIntoView({ block: "center", inline: "nearest" });
  };
  const check = (name: string, text: string) => <label key={name}>
    <input type="checkbox" checked={checks.includes(name)} onChange={() => toggle(name)}/> {text}
  </label>;
  return <aside className="guide scroll" data-target={target} aria-label={t("ac.title")}>
    <div className="guide-head">
      <IconSchool size={17}/><strong>{t("ac.title")}</strong>
      <button className="ws-icon-btn" title={t("guide.close")} aria-label={t("guide.close")}
        onClick={() => useTask.setState({ observer: null })}><IconX size={16}/></button>
    </div>
    <div className="guide-line"><span className="chip accent">{t("ac.status")}</span>
      <span>{t("ac.progress", { n: completed.length })}</span></div>
    <select className="input" aria-label={t("ac.course")} value={id} disabled={busy || creating} onChange={e => go(Number(e.target.value))}>
      {lessons.map(n => <option key={n} value={n}>{completed.includes(n) ? "✓ " : ""}{String(n).padStart(2, "0")} · {t(`ac.${n}.title`)}</option>)}
    </select>
    <div className="guide-actions">
      {links.map(kind =>
        <button key={kind} className="btn sm" aria-pressed={active === kind} onClick={() => open(kind)}>{t(getPanel(kind)!.titleKey)}</button>)}
      {["region", "tool", "point"].includes(target) && active === lesson.panels[0] &&
        <button className="btn sm" onClick={locate}>{t("guide.locate")}</button>}
    </div>
    {!connected || state?.stopped ? <p role="status" className="guide-alert">{t(!connected ? "guide.connect" : "guide.stopped")}</p> : null}
    <TaskSteps labels={[1, 2, 3].map(n => t(`guide.${id}.${n}`))} done={tasks}/>
    {id === 1 && <>
      {check("view", t("guide.view"))}
      {check("tray", t("guide.pockets", { n: rows.columns * rows.rows }))}
    </>}
    {id <= 5 && state?.position && <code>{["x", "y", "z", "w"].map(axis =>
      axis.toUpperCase() + " " + (state.position?.[axis as "x" | "y" | "z" | "w"] ?? "—")).join(" · ")}</code>}
    {(id === 6 || id === 11) && <button className="btn" disabled={busy || creating || !connected || (id === 6 && !tasks[0])}
      onClick={() => facts?.created && app.programs[facts.created] ? open("program") : void create()}>
      {t(facts?.created && app.programs[facts.created] ? "panel.program.title" : "guide.createProgram")}</button>}
    {id === 8 && <label>{t("guide.scale")}
      <input className="input" inputMode="decimal" value={scale} onChange={e => {
        setScale(e.target.value);
        if (Number(e.target.value.replace(",", ".")) === 100) mark("scale");
        else setChecks([]);
      }}/></label>}
    {facts?.detected && <span role="status">{t("guide.detected", { n: facts.detected })}</span>}
    {[10, 12, 14].includes(id) && <code aria-live="polite">Made {numeric(app.vars.Made) || 0}/{rows.rows * rows.columns}</code>}
    {worker && worker.state === "failed" && <p className="guide-alert" role="alert">{worker.error?.message}</p>}
    {id === 13 && <div className="guide-actions">
      {faults.map(f => <button className="btn sm" key={f} aria-pressed={fault === f}
        onClick={() => { setWrong(false); setFault(f); }}>{t("ac." + f)}</button>)}
      {fault && faults.map(f => <button className="btn sm" key={f + "-recover"} onClick={() => {
        setWrong(f !== fault);
        if (f === fault) { mark(f); setFault(""); }
      }}>{t("ac.recover." + f)}</button>)}
    </div>}
    {id === 14 && <>
      <div className="guide-actions"><button className="btn" disabled={busy} onClick={setup}>{t("op.menu.setup")}</button>
        <button className="btn" onClick={() => void access.enterOperator()}>{t("op.menu.open")}</button></div>
      {check("journal", t("guide.journal"))}
    </>}
    {id === 15 && topics.map(topic => check(topic, t("ac." + topic)))}
    {ready && !passed && <div className="guide-quiz">
      <strong>{l("quiz")}</strong>
      {(id % 2 ? ["yes", "no"] : ["no", "yes"]).map(answer => <button key={answer} className="btn" onClick={() => {
        setWrong(answer !== "yes");
        if (answer === "yes") setCompleted(old => [...old, id]);
      }}>{l(answer)}</button>)}
    </div>}
    {wrong && <span className="guide-alert" role="status">{t("ac.wrong")}</span>}
    {passed && <strong className="guide-ok">✓ {t(completed.length === 15 ? "ac.finish" : "ac.complete")}</strong>}
    <details><summary>{t("ac.why")}</summary>{t(`guide.${id}.why`)}</details>
    <div className="guide-line">
      <button className="btn sm" disabled={busy || creating || id === 1} onClick={() => go(id - 1)} aria-label={t("ac.previous")}><IconArrowLeft size={15}/></button>
      {id < 15 && <button className={passed ? "btn primary" : "btn"} disabled={busy || creating} onClick={() => go(id + 1)}>{t("ac.next")}<IconArrowRight size={15}/></button>}
    </div>
  </aside>;
}
