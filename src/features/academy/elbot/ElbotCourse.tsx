import { useRef, useState } from "react";
import { IconCheck, IconChevronRight } from "@tabler/icons-react";
import { useT } from "../../../i18n";
import { restore, type Mode } from "../progress";
import { chapters, ids } from "./course";
import ElbotDemo from "./ElbotDemo";
import { resultKey } from "./session";

export default function ElbotCourse({ session, start }: { session?: string; start(id: number, mode: Mode): void }) {
  const t = useT();
  const main = useRef<HTMLElement>(null);
  const progress = session ? restore(resultKey(session), ids) : null;
  const [id, choose] = useState(progress?.step ?? 1);
  const result = progress?.results[id];
  const done = progress?.done ?? [];
  const select = (i: number) => { choose(i); main.current?.scrollTo(0, 0); };
  const title = (n: number) => t(`armLab.${n}.title`);
  return <div className="learn-shell arm-lab">
    <nav className="scroll" aria-label={t("armLab.title")}>
      <strong>{t("learn.route")}</strong>
      <progress max={ids.length} value={done.length} aria-label={t("armLab.title")}/>
      <span className="muted">{t("guide.progress",{ n: done.length, total: ids.length })}</span>
      {chapters.map((chapter,i) =>
        <section key={i}><h3>{t("armLab.chapter." + i)}</h3>{chapter.map(n =>
          <button key={n} aria-current={id === n ? "step" : undefined} onClick={() => select(n)}>
            <span>{done.includes(n) ? <IconCheck size={15}/> : String(n).padStart(2,"0")}</span>{title(n)}
          </button>)}</section>)}
    </nav>
    <main className="scroll" ref={main}>
      <div className="learn-bar"><span className="chip accent">Elbot · 6R</span><strong>{t("armLab.title")}</strong>
        <span>{t("ac.status")}</span></div>
      <select className="input learn-mobile" value={id} aria-label={t("learn.route")} onChange={e => select(+e.target.value)}>
        {ids.map(n => <option key={n} value={n}>{done.includes(n) ? "✓ " : ""}{n} · {title(n)}</option>)}
      </select>
      <h2>{id} · {title(id)}</h2>
      <p>{t(`armLab.${id}.goal`)}</p>
      <ElbotDemo key={id} id={id}/>
      <div className="learn-bar">
        <button className="btn primary" onClick={() => start(id, "guided")}>{t("learn.guided")}<IconChevronRight size={15}/></button>
        <button className="btn" onClick={() => start(id, "solo")}>{t("learn.solo")}</button>
        {result && <span>{t("pack.score", { n: result.best, m: result.mistakes })}</span>}
      </div>
      <p>{t("armLab." + id + ".hint")}</p>
      <p className="muted">{t("armLab.scope")}</p>
    </main>
  </div>;
}
