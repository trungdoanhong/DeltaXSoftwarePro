// An isolated practice room. The only way out to a project is the normal project wizard.
import { useEffect, useReducer, useRef, useState } from "react";
import { IconArrowLeft, IconArrowRight, IconCheck, IconRefresh, IconSchool } from "@tabler/icons-react";
import { useT } from "../../i18n";
import { useApp } from "../../store/app";
import { stopEverything, useStop } from "../stop/stop";
import { validFeederTray } from "../templates/feeder";
import { NewProjectWizard } from "../templates/NewProjectWizard";
import { buildPlan, DEFAULT_ANSWERS, FEEDER_PROFILE } from "../templates/plan";
import { axes, objectives, sample, update, type View } from "./lab";
import { TaskSteps } from "../../components/TaskSteps";
import { lessons, readProgress } from "./course";
import { Camera, Practice } from "./Practice";
import { Station } from "./Station";
import "./academy.css";


const key = "dxsp.academy.d600.v1";
const num = (id: number) => String(id).padStart(2, "0");
function readOfflineProgress() {
  try {
    const { step, done } = readProgress(localStorage.getItem(key));
    return { current: step, done };
  } catch { return { current: 1, done: [] as number[] }; }
}

export default function Academy({ onExit, initial }: { onExit: () => void; initial?: number }) {
  const t = useT();
  const a = (name: string) => t("ac." + name);
  const profile = useApp(app => app.profiles.find(p => p.id === FEEDER_PROFILE));
  const [progress, setProgress] = useState(() => {
    const saved = readOfflineProgress();
    return initial && lessons.includes(initial) ? { ...saved, current: initial } : saved;
  });
  const [lab, send] = useReducer(update, progress.current, sample);
  const [answer, setAnswer] = useState("");
  const [wizard, setWizard] = useState(false);
  const page = useRef<HTMLElement>(null);
  const { id, queue, stopped, held, message, view } = lab;
  const l = (name: string) => a(id + "." + name);
  const busy = queue.length > 0;
  const tasks = objectives(lab);
  const passed = progress.done.includes(id);
  const canAnswer = !busy && !stopped && tasks.length === 3 && tasks.every(Boolean);
  const go = (n: number) => {
    setAnswer("");
    setProgress(p => ({ ...p, current: n }));
    send({ type: "load", id: n });
    page.current?.scrollTo(0, 0);
  };
  const options = id % 3 === 1 || id % 5 === 0 ? ["yes", "no"] : ["no", "yes"];
  useEffect(() => {
    try { localStorage.setItem(key, JSON.stringify(progress)); } catch { /* private window */ }
  }, [progress]);
  useEffect(() => useStop.subscribe((next, prev) => {
    if (next.sending > prev.sending) send({ type: "stop" });
  }), []);
  useEffect(() => {
    if (!busy) return;
    let last = performance.now();
    const timer = setInterval(() => {
      const time = performance.now();
      send({ type: "tick", ms: Math.min(time - last, 100) });
      last = time;
    }, 40);
    return () => clearInterval(timer);
  }, [busy]);
  const code = profile && id >= 10 && id < 15 ? buildPlan("feeder", t, { ...profile, id: "robot0" }, { ...DEFAULT_ANSWERS, feeder: validFeederTray(lab) ? lab : undefined },
    { job: "Practice", jobId: null, list: "Parts", kinds: [{ type: 2, name: "Blue bar" }], window: null }).program.source : "";
  return <div className="ac">
    <header>
      <button className="btn ghost" title={a("exit")} aria-label={a("exit")} onClick={onExit}><IconArrowLeft size={16}/></button>
      <IconSchool size={21}/><strong>{a("title")}</strong><span className="ac-badge">{a("status")}</span>
      <span className="grow"/>
      <span className="ac-count">{t("ac.progress", { n: progress.done.length })}</span>
      <button className="btn danger" onClick={() => void stopEverything()}>■ {a("stop")} <kbd>Esc</kbd></button>
    </header>
    <div className="ac-body">
      <nav className="scroll" aria-label={a("course")}>
        <h3>{a("subtitle")}</h3>
        <progress max={15} value={progress.done.length} aria-label={a("course")}/>
        {lessons.map(n => <button key={n} aria-current={id === n ? "step" : undefined} disabled={busy}
          onClick={() => { if (n !== id) go(n); }}>
          <span>{progress.done.includes(n) ? <IconCheck size={16}/> : num(n)}</span>{a(n + ".title")}
        </button>)}
        <p className="muted small">{a("saved")}</p>
        <p className="muted small">{a("noSample")}</p>
      </nav>
      <main className="scroll" ref={page}>
        <div className="ac-mobile">
          <select aria-label={a("course")} disabled={busy} value={id} onChange={e => go(Number(e.target.value))}>
            {lessons.map(n => <option key={n} value={n}>{progress.done.includes(n) ? "✓ " : ""}{num(n)} · {a(n + ".title")}</option>)}
          </select><span>{progress.done.length}/15</span>
        </div>
        <div className="ac-heading">
          <div><span className="ac-kicker">{t("ac.guide", { n: num(id) })}</span><h1>{l("title")}</h1></div>
          <button className="btn" disabled={busy} onClick={() => go(id)}><IconRefresh size={15}/>{a("reset")}</button>
        </div>
        <p className="ac-goal">{l("goal")}</p>
        <div className="ac-grid">
          <div>
            <div className="ac-sim">
              <div className="ac-views">{(["cell", "table", "camera", "tray"] as View[]).map(value =>
                <button key={value} aria-pressed={view === value} onClick={() => send({type:"view", value})}>{a(value)}</button>)}</div>
              <div className="ac-screen">
                <div className={view === "camera" ? "ac-hide" : ""}><Station lab={lab} offset={profile?.geometry?.zOffset ?? 193.5}/></div>
                {view === "camera" && <Camera s={lab} send={send}/>}
                {view !== "camera" && <span className="ac-coords">{axes.map(k =>
                  <span key={k}>{k.toUpperCase()} {Number(lab.tip[k].toFixed(1))}{k === "w" ? "°" : ""}</span>)}</span>}
              </div>
              <div className="ac-stats">
                <span>{a("left")} <b>{lab.parts.length}</b></span>
                <span>{a("held")} <b>{a(held ? "on" : "off")}</b></span>
                <span>{a("missed")} <b>{lab.miss}</b></span>
                <span>{a("placed")} <b>{lab.fault === "full" ? 0 : lab.placed.length}</b></span>
              </div>
            </div>
            <div className="ac-tools">
              <div role="status" className={stopped || lab.fault || (message && !["finished","stable","ready","liftSignal"].includes(message)) ? "ac-alert" : ""}>
                {a(busy ? queue[0].phase : message || (lab.homed ? "ready" : "needHome"))}
              </div>
              <Practice s={lab} send={send}/>
            </div>
            {code && <details key={id}><summary>{a("code")}</summary><pre>{code}</pre></details>}
          </div>
          <div className="ac-notes">
            <h3>{a("tasks")}</h3>
            <TaskSteps labels={[1, 2, 3].map(i => l("s" + i))} done={tasks}/>
            <div className="ac-question">
              <strong>{a("quiz")}</strong>
              {!canAnswer ? <p className="muted">{a("help")}</p> : <>
                <p>{l("quiz")}</p>
                <div className="ac-buttons">{options.map(value =>
                  <button className="btn" key={value} aria-pressed={answer === value} onClick={() => {
                    setAnswer(value);
                    if (value === "yes" && !passed) setProgress(p => ({ ...p, done: [...p.done, id] }));
                  }}>{l(value)}</button>)}</div>
                {answer === "no" && <span role="status" className="ac-alert">{a("wrong")}</span>}
              </>}
              {passed && answer !== "no" && <p className="ac-ok" role="status">✓ {a(progress.done.length === 15 ? "finish" : "complete")}</p>}
            </div>
            <h3>{a("why")}</h3><p>{l("why")}</p>
            <details key={id + "-fix"}><summary>{a("fix")}</summary><p>{l("fix")}</p></details>
            <details key={id + "-extra"}><summary>{a("try")}</summary><p>{l("extra")}</p></details>
          </div>
        </div>
        <div className="ac-nav">
          <button className="btn" disabled={id === 1 || busy} onClick={() => go(id - 1)}><IconArrowLeft size={15}/>{a("previous")}</button>
          <div className="grow"/>
          {id >= 10 && <button className="btn" title={a("projectHint")} disabled={busy || stopped} onClick={() => setWizard(true)}>{a("project")}</button>}
          {id < 15 && <button className={passed ? "btn primary" : "btn"} disabled={busy} onClick={() => go(id + 1)}>{a("next")}<IconArrowRight size={15}/></button>}
        </div>
        {id >= 10 && <p className="muted small">{a("projectHint")}</p>}
      </main>
    </div>
    {wizard && <NewProjectWizard initial="feeder" tray={{ rows: lab.rows, columns: lab.columns, offset: lab.offset, pitch: lab.pitch }} onClose={() => setWizard(false)}/>}
  </div>;
}
