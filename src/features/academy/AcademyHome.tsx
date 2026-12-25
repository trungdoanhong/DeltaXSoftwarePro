import { lazy, Suspense, useState } from "react";
import { IconCheck, IconChevronRight, IconPlayerPlay, IconSchool, IconTarget } from "@tabler/icons-react";
import { useT } from "../../i18n";
import { Spinner } from "../../components/Spinner";
import { Dialog } from "../../components/Dialog";
import { byId, chapters, course } from "./curriculum";
import { restore, type Mode } from "./progress";
import "./learn.css";
import type { Packing } from "../templates/packing";
import { NewProjectWizard } from "../templates/NewProjectWizard";

const ElbotCourse = lazy(() => import("./elbot/ElbotCourse"));
const PackingCourse = lazy(() => import("./PackingCourse"));
const Demo = lazy(() => import("./Demo"));
interface Props {
  session?: string;
  elbotSession?: string;
  resumeArm?(id: number, mode: Mode): void;
  initial?: number;
  watch?: boolean;
  start(id: number, mode: Mode): void;
  exam(): void;
  close(): void;
}

export default function AcademyHome({ session, elbotSession, resumeArm, initial, watch, start, exam, close }: Props) {
  const t = useT();
  const progress = session ? restore(session) : undefined;
  const [id, select] = useState(initial ?? progress?.step ?? 1);
  const [catalog, choose] = useState<"feeder" | "course" | "elbot">(elbotSession ? "elbot" : "feeder");
  const [arm, launch] = useState<{ id: number; mode: Mode }>();
  const [packing, build] = useState<Packing>();
  const [playing, setPlaying] = useState(!!watch);
  const item = byId(id);
  const result = progress?.results[id];
  const independent = Object.values(progress?.results ?? {}).filter(row => row.independent).length;
  const total = course.reduce((sum, row) => sum + row.minutes, 0);
  const finished = progress?.done.length ?? 0;
  const review = course.filter(row => (progress?.results[row.id]?.mistakes ?? 0) > 0);
  if (arm) return <NewProjectWizard elbot guided launch={arm} onClose={close}/>;
  if (packing) return <NewProjectWizard initial="pack" guided packing={packing} onClose={close}/>;
  return <Dialog open title={t("ac.title") + " 2.0"} width={1060} onClose={close} className="learn-home" flush>
    <div className="learn-bar learn-catalog">
      {(["feeder","course","elbot"] as const).map(key => <button key={key} className={catalog === key ? "btn primary sm" : "btn sm"}
        aria-pressed={catalog === key} onClick={() => choose(key)}>{t(key === "elbot" ? "armLab.tab" : "pack." + key)}</button>)}
    </div>
    {catalog === "elbot" ? <Suspense fallback={<Spinner/>}><ElbotCourse session={elbotSession}
      start={(id, mode) => elbotSession && resumeArm ? resumeArm(id, mode) : launch({ id, mode })}/></Suspense> :
    catalog === "course" ? <Suspense fallback={<Spinner/>}><PackingCourse create={build}/></Suspense> :
    <div className="learn-shell">
      <nav className="scroll" aria-label={t("ac.course")}>
        <div className="learn-bar"><IconSchool size={18}/><strong>{t("learn.route")}</strong></div>
        <progress value={finished} max={course.length} aria-label={t("ac.course")}/>
        <span className="muted">{t("guide.progress", { n: finished, total: course.length })} · {t("learn.independent", { n: independent })}</span>
        {chapters.map(chapter => <section key={chapter}>
          <h3>{t("learn." + chapter)}</h3>
          {course.filter(row => row.chapter === chapter).map(row => <button key={row.id}
            aria-current={id === row.id ? "step" : undefined} onClick={() => { select(row.id); setPlaying(false); }}>
            <span>{progress?.done.includes(row.id) ? <IconCheck size={15}/> : String(row.id).padStart(2, "0")}</span>
            {t("ac." + row.id + ".title")}
          </button>)}
        </section>)}
      </nav>
      <main className="scroll">
        <div className="learn-bar"><span className="chip accent">Delta X S D600</span>
          <span>{t("ac.status")}</span><span>{t("learn.duration", { n: total })}</span></div>
        <h2>{t("learn.course")}</h2>
        <select className="input learn-mobile" value={id} aria-label={t("ac.course")} onChange={e => { select(Number(e.target.value)); setPlaying(false); }}>
          {course.map(row => <option key={row.id} value={row.id}>{progress?.done.includes(row.id) ? "✓ " : ""}{row.id} · {t("ac." + row.id + ".title")}</option>)}
        </select>
        <div className="learn-bar"><strong>{id} · {t("ac." + id + ".title")}</strong>
          <span className="muted">{t("learn.minutes", { n: item.minutes })}</span>
          {result && <span className="chip ok">{result.best}/100 · {t(result.independent ? "learn.solo" : "learn.guided")}</span>}
        </div>
        <p>{t("guide." + id + ".goal")}</p>
        {playing ? <Suspense fallback={<Spinner/>}><Demo key={id} id={id}/></Suspense> :
          <div className="learn-summary">
            <div className="learn-bar"><IconTarget size={18}/><strong>{t("learn.concept")}</strong></div>
            <p>{t("learn.concept." + id)}</p>
            <ol>{[1, 2, 3].map(n => <li key={n}>{t("guide." + id + "." + n)}</li>)}</ol>
          </div>}
        <div className="learn-bar">
          <button className="btn" onClick={() => setPlaying(!playing)}><IconPlayerPlay size={15}/>{t(playing ? "learn.summary" : "learn.watch")}</button>
          <button className="btn primary" onClick={() => start(id, "guided")}>{t("learn.guided")}<IconChevronRight size={15}/></button>
          <button className="btn" onClick={() => start(id, "solo")}>{t("learn.solo")}</button>
        </div>
        <p className="muted">{t("learn.scoring")}</p>
        {result && <p>{t("learn.stats", { n: result.attempts, errors: result.mistakes })}</p>}
        {review.length > 0 && <div className="learn-bar">{t("learn.revisit")}{review.map(row => <button key={row.id} className="btn sm"
          onClick={() => { select(row.id); setPlaying(false); }}>{row.id}</button>)}</div>}
        <div className="learn-exam">
          <strong>{t("learn.exam")}</strong>
          <p>{t("learn.examIntro")}</p>
          <button className="btn" onClick={exam}>{t("learn.newExam")}<IconChevronRight size={15}/></button>
        </div>
      </main>
    </div>}
  </Dialog>;
}
