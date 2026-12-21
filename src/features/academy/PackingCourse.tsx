import { useEffect, useMemo, useRef, useState } from "react";
import { IconCheck, IconPlayerPlay, IconPlayerPause, IconRefresh } from "@tabler/icons-react";
import { useT } from "../../i18n";
import { useApp } from "../../store/app";
import { useStop } from "../stop/stop";
import { FEEDER_PROFILE } from "../templates/feeder";
import { PackingFields } from "../templates/PackingFields";
import { boxPitch, supplyPitch, packingProblem, standardPack, type Packing } from "../templates/packing";
import { lineFrame, readyLine, report, schedule, type Incident, type LineSetup, type Run } from "../templates/packingRun";
import { packingCheck, packingIds, packingKey, packingLessons, setupFor } from "./packingLessons";
import { grade, restore, save, type Mode } from "./progress";
import { sample } from "./lab";
import { Station } from "./Station";
import "./academy.css";

const faults: Incident[] = ["normal", "hidden", "double", "overlap", "sensor", "vacuum", "reverse"];
type ModeChoice = Mode | "watch";

interface Selection { status: "observed" | "rejected" | "outside"; id: number; x: number; y: number; angle: number }

function Monitor({ run, time, pick, target }: {
  run: Run; time: number; pick(s: Selection): void; target: boolean;
}) {
  const t = useT();
  const [wide, setWide] = useState(false);
  const offset = useApp(s => s.profiles.find(p => p.id === FEEDER_PROFILE)?.geometry?.zOffset ?? 193.5);
  const frame = lineFrame(run, time);
  const { p } = run;
  const { tip, held } = frame;
  const lab = { ...sample(10), tip, held, view: wide ? "cell" as const : "table" as const, packing: { run, frame, time } };
  const bad = ["hidden", "double", "overlap"].includes(p.incident);
  const l = p.bag;
  const centre = frame.bags.find(b => b.id >= 0 && b.x > -78 && b.x < 15);
  return <>
    <div className="pack-screen">
      <Station lab={lab} offset={offset}/>
      <button className="btn sm pack-focus" onClick={() => setWide(!wide)}>{t(wide ? "pack.close" : "pack.view")}</button>
      <svg viewBox="-127 -76 254 290" role="group" aria-label={t("pack.angle")}>
        <rect x="-125" y="-64" width="250" height="128" rx="4" fill="#263948"/>
        <rect x="-78" y="-60" width="93" height="120" fill="#1ca7af25" stroke="#58c2d2" strokeDasharray="4 3"/>
        {frame.bags.map(b => {
          if (b.id < 0) return null;
          const blocked = bad && b.id === 0;
          const visible = !blocked || p.incident !== "hidden";
          if (b.x < -102 || b.x > 102) return null;
          const click = () => {
            const r = b.w * Math.PI / 180;
            const halfX = l * (Math.abs(Math.cos(r))/2 + Math.abs(Math.sin(r))/4);
            const status = (blocked && p.marked) || Math.abs(b.x) + halfX > 100 ? "rejected" :
              target && (b.x < -78 || b.x > 15) ? "outside" : "observed";
            pick({ status, id: b.id, x: b.x, y: b.y, angle: b.w });
          };
          return <g key={b.id} role="button" tabIndex={0} className="pack-sample"
            aria-label={t("pack.select", { x: b.x.toFixed() })} onClick={click}
            onKeyDown={e => { if (e.key === "Enter" || e.key === " ") { e.preventDefault(); click(); } }}
            transform={`translate(${b.x} ${-b.y}) rotate(${-b.w})`}>
            <rect x={-l/2} y={-l/4} width={l} height={l/2} rx="2" fill="#2d6de0"/>
            {visible && <rect x={l*.22} y={-l*.13} width={l*.16} height={l*.26} fill="white"/>}
            {blocked && p.incident === "double" && <rect x={-l*.38} y={-l*.13} width={l*.16} height={l*.26} fill="white"/>}
            {blocked && p.incident === "overlap" && <rect x={-l*.2} y={-l/4} width={l} height={l/2} fill="#699ef0" transform="rotate(53)"/>}
            <rect x={-l/2-2} y={-l/4-2} width={l+4} height={l/2+4} fill="none" stroke={blocked ? "#ff8365" : "#72e4c3"}/>
            {p.marked && !blocked && <path d="M-7 0H6L2 -4M6 0L2 4" stroke="white" strokeWidth="1.7" fill="none"/>}
          </g>;
        })}
        <text x="-121" y="-66" fill="#a9ddfa" fontSize="10">
          {centre ? `X ${centre.x.toFixed()}   Y ${centre.y}   A ${p.marked && !(bad && centre.id === 0) ? centre.w + "°" : "—"}` : t("pack.scan")}
        </text>
        <text x="-121" y="82" fill="#9cdbf7" fontSize="11">{t("pack.angle")} · {p.infeed} mm/s</text>
        {frame.cartons.map((c, i) => <g key={i} transform={`translate(${i * 122 - 120} 97) scale(${115/p.length})`}>
          <rect width={p.length} height={p.width} rx="3" fill="#cba475"/>
          {run.slots.map((_, n) => {
            const w = p.length / p.columns, h = p.width / p.rows;
            const present = c.filled.includes(n);
            const ok = run.cycles.find(a => a.box === i && a.slot === n)?.ok;
            return <g key={n} transform={`translate(${n % p.columns * w} ${Math.floor(n / p.columns) * h})`}>
              <rect x="2" y="2" width={w-4} height={h-4} rx="3" fill={present ? ok ? "#126658" : "#9c3424" : "#705238"}/>
              <text x={w/2} y={h/2+4} fill="white" textAnchor="middle" fontSize="12">{n+1}{present ? ok ? " ✓" : " ×" : ""}</text>
            </g>;
          })}
        </g>)}
      </svg>
    </div>
    <div className="learn-bar"><span className="chip accent">{t("pack." + frame.phase)}</span>
      <code>X {tip.x.toFixed()} · Y {tip.y.toFixed()} · Z {tip.z.toFixed()} · W {tip.w.toFixed()}°</code>
      <span>{t("guide.cup")} · {t(held ? "common.on" : "common.off")}</span></div>
  </>;
}

export default function PackingCourse({ create }: { create(p: Packing): void }) {
  const t = useT();
  const content = useRef<HTMLElement>(null);
  const [progress, setProgress] = useState(() => restore(packingKey, packingIds));
  const lesson = packingLessons[progress.step - 1];
  const [mode, setMode] = useState<ModeChoice>("watch");
  const [p, set] = useState(() => setupFor(lesson, true));
  const [play, playing] = useState(true);
  const [speed, pace] = useState(1);
  const [time, seek] = useState(0);
  const [skipped, skip] = useState(false);
  const [sawFailure, saw] = useState(false);
  const [answer, type] = useState("");
  const [errors, count] = useState(0);
  const [message, tell] = useState("");
  const [selection, select] = useState<Selection>();
  const sampleTask = [7, 8, 11].includes(lesson.id);
  const instruction = lesson.id === 11 ? "target" : "inspect";
  const problem = packingProblem(p);
  const run = useMemo(() => schedule(problem ? readyLine(standardPack) : p), [p, problem]);
  const stats = report(run, time);
  const result = progress.results[lesson.id];
  const demo = mode === "watch";
  const exam = lesson.id === 20;
  const active = play && !problem && !stats.ended;
  const verified = !skipped && stats.passed;
  const jump = (id: number, choice = mode) => {
    content.current?.scrollTo(0, 0);
    const next = { ...progress, step: id };
    setProgress(next);
    save(packingKey, next);
    setMode(choice);
    count(0);
    saw(false);
    type("");
    change(setupFor(packingLessons[id-1], choice === "watch"), choice === "watch");
  };
  function change(next: LineSetup, start = false) {
    set(next);
    select(undefined);
    tell("");
    seek(0);
    skip(false);
    playing(start);
  }
  useEffect(() => useStop.subscribe((s, last) => {
    if (s.sending > last.sending) playing(false);
  }), []);
  useEffect(() => {
    if (!active) return;
    let at = performance.now();
    const timer = window.setInterval(() => {
      const now = performance.now();
      const dt = Math.min(.1, (now-at)/1000) * speed;
      at = now;
      seek(v => Math.min(run.duration, v + dt));
    }, 40);
    return () => clearInterval(timer);
  }, [active, speed, run]);
  useEffect(() => {
    if (lesson.id === 18 && !demo && !skipped && stats.ended && p.incident === "reverse" && stats.wrong) saw(true);
  }, [lesson.id, demo, skipped, stats.ended, stats.wrong, p.incident]);
  function check() {
    if (mode === "watch" || problem || message === "ok") return;
    if (sampleTask && (selection?.status !== (lesson.id === 8 ? "rejected" : "observed") ||
        (lesson.id === 8 && selection.id !== 0))) {
      tell(instruction);
      return;
    }
    if (lesson.run && !skipped && stats.ended && !stats.passed && (lesson.id !== 18 || sawFailure)) {
      tell("badRun");
      return;
    }
    const state = packingCheck(lesson, p, answer, verified, sawFailure);
    tell(state);
    if (state !== "ok") { count(n => n+1); return; }
    const earned = grade(progress, lesson.id, mode, errors);
    setProgress(earned);
    save(packingKey, earned);
  }
  const independent = Object.values(progress.results).filter(r => r.independent).length;
  return <div className="learn-shell pack-course">
    <nav className="scroll" aria-label={t("pack.title")}>
      <strong>{t("pack.title")}</strong><div>{t("pack.level")}</div>
      <progress max={packingIds.length} value={progress.done.length}/>
      <span className="muted">{t("guide.progress", { n: progress.done.length, total: packingIds.length })} · {t("learn.independent", { n: independent })}</span>
      {[0,1,2,3,4].map(ch => <section key={ch}><h3>{t("pack.chapter." + ch)}</h3>
        {packingLessons.filter(row => row.chapter === ch).map(row =>
          <button key={row.id} aria-current={row.id === lesson.id ? "step" : undefined} onClick={() => jump(row.id)}>
            <span>{progress.done.includes(row.id) ? <IconCheck size={15}/> : row.id}</span>{t("pack." + row.id + ".title")}</button>)}
      </section>)}
    </nav>
    <main className="scroll" ref={content}>
      <select className="input learn-mobile" value={lesson.id} aria-label={t("learn.route")} onChange={e => jump(+e.target.value)}>
        {packingIds.map(id => <option key={id} value={id}>{id} · {t("pack." + id + ".title")}</option>)}
      </select>
      <div className="learn-bar"><strong>{lesson.id} · {t("pack." + lesson.id + ".title")}</strong>
        <span className="chip accent">D600 · XYZW</span>
        {result && <span className="muted">{t("pack.score", { n: result.best, m: result.mistakes })}</span>}
      </div>
      <div className="learn-bar">{(["watch","guided","solo"] as const).map(m =>
        <button key={m} className={mode === m ? "btn primary sm" : "btn sm"} aria-pressed={mode===m}
          onClick={() => jump(lesson.id, m)}>{t("learn." + m)}</button>)}</div>
      <strong>{t("pack." + lesson.id + ".task")}</strong>
      {lesson.run && !demo && <span className="muted">{t("pack.end")}</span>}
      {mode !== "solo" && !exam && <p>{t("pack." + lesson.id + ".why")}</p>}
      {!problem && <div className="learn-demo">
        {sampleTask && !demo && <strong>{t("pack." + instruction)}</strong>}
        <Monitor run={run} time={time} target={lesson.id === 11} pick={s => {
          playing(false);
          select(s);
          if (message !== "ok") tell("");
        }}/>
        {selection && <span role="status">{t("pack." + selection.status)}
          {selection.status === "observed" && ` · X ${selection.x.toFixed()} · Y ${selection.y} · A ${p.marked ? selection.angle + "°" : "—"}`}</span>}
        <div className="learn-bar">
          <button className="btn sm" onClick={() => {
            if (stats.ended) { seek(0); skip(false); }
            playing(!active);
          }}>{active ? <IconPlayerPause size={15}/> : <IconPlayerPlay size={15}/>}{t(active ? "pack.pause" : "pack.run")}</button>
          <button className="btn sm" aria-label={t("pack.again")} onClick={() => change(p, true)}><IconRefresh size={15}/></button>
          <input type="range" aria-label={t("learn.timeline")} step=".01" min={0} max={run.duration} value={time}
            onChange={e => { seek(+e.target.value); playing(false); skip(true); }}/>
          <select className="input" aria-label={t("learn.speed")} value={speed} onChange={e => pace(+e.target.value)}>
            {[.25,.5,1,2,4].map(n => <option key={n} value={n}>{n}×</option>)}</select>
        </div>
        <span>{t("pack.stats", { full: stats.full, short: stats.short, good: stats.good, wrong: stats.wrong })}</span>
        {p.incident === "sensor" && <span>{t("pack.zero")}</span>}
        {stats.ended && <span>{t("pack.rate", { n: run.cycles.length + run.misses ?
          Math.round(100 * run.cycles.length / (run.cycles.length + run.misses)) : "—" })} · {t("pack.miss", { n: run.rejected, m: run.misses, rate: Math.round(stats.good * 60 / run.duration) })}</span>}
      </div>}
      {problem && <p role="alert" className="guide-alert">{t("templates.pack.fit")}</p>}
      {demo ? <p>{t("pack.demo")}</p> : <>
        <PackingFields value={p} change={next => change({ ...p, ...next })}>
          <label>{t("pack.incident")}<select className="input" value={p.incident} onChange={e => change({ ...p, incident: e.target.value as Incident })}>
            {faults.map(f => <option key={f} value={f}>{t("pack." + f)}</option>)}</select></label>
        </PackingFields>
        <div className="learn-bar">{(["marked", "follow", "align"] as const).map(k => <label key={k}>
          <input type="checkbox" checked={p[k]} onChange={() => change({ ...p, [k]: !p[k] })}/>{t("pack." + k)}</label>)}</div>
        {lesson.id >= 13 && <span>{t("pack.estimate", { s: (60*p.infeed/supplyPitch).toFixed(1), d: (60*p.outfeed*p.rows*p.columns/boxPitch).toFixed(1) })}</span>}
        <p className="muted">{t("pack.unit")} · {t("pack.practice")}</p>
        <div className="learn-bar"><label>{t("pack.result")} <input className="input" value={answer} onChange={e => {
          type(e.target.value); tell("");
        }} inputMode="decimal" disabled={message === "ok"}/></label>
          <button className="btn primary" disabled={!!problem || !answer.trim() || message === "ok"} onClick={check}>{t("learn.validate")}</button>
          {message === "ok" && !exam && <button className="btn" onClick={() => jump(lesson.id+1)}>{t("pack.next")}</button>}
        </div>
        {message === "ok" && <span className="chip accent">{t("pack.score", { n: result.best, m: result.mistakes })}</span>}
        {message && <strong role="status" className={message === "ok" ? "guide-ok" : "guide-alert"}>
          {t(message === "ok" ? exam ? "pack.exam" : "ac.complete" : "pack." + message)}</strong>}
        <p>{t("learn.scoring")}</p>
      </>}
      {(!exam || message === "ok") && <div className="learn-exam">
        <p>{t("pack.intro")}</p>
        {(p.incident !== "normal" || !p.follow || !p.marked || !p.align) && <p>{t("pack.setupFirst")}</p>}
        <button className="btn" disabled={!!problem || p.incident !== "normal" || !p.follow || !p.marked || !p.align}
          onClick={() => { playing(false); create(p); }}>{t("pack.launch")}</button>
      </div>}
    </main>
  </div>;
}
