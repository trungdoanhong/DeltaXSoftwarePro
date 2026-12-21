import { useEffect, useMemo, useState } from "react";
import { IconPlayerPause, IconPlayerPlay, IconRefresh } from "@tabler/icons-react";
import { useT } from "../../i18n";
import { useApp } from "../../store/app";
import { useStop } from "../stop/stop";
import { FEEDER_PROFILE } from "../templates/feeder";
import { Station } from "./Station";
import { Camera } from "./Practice";
import { replay, frameMs } from "./replay";
import "./academy.css";

export default function Demo({ id }: { id: number }) {
  const t = useT();
  const offset = useApp(s => s.profiles.find(p => p.id === FEEDER_PROFILE)?.geometry?.zOffset ?? 193.5);
  const frames = useMemo(() => replay(id), [id]);
  const [index, seek] = useState(0);
  const [play, setPlay] = useState(true);
  const [speed, setSpeed] = useState(1);
  const last = frames.length - 1;
  const playing = play && index < last;
  useEffect(() => useStop.subscribe((s, p) => {
    if (s.sending > p.sending) setPlay(false);
  }), []);
  useEffect(() => {
    if (!playing) return;
    const timer = window.setInterval(() => seek(n => Math.min(last, n + 1)), frameMs / speed);
    return () => clearInterval(timer);
  }, [speed, playing, last]);
  const { lab, caption } = frames[index];
  const { tip } = lab;
  const photo = lab.view === "camera";
  return <section className="learn-demo">
    <div className="learn-split" data-camera={photo}>
      <Station lab={lab} offset={offset}/>
      <Camera s={lab} passive send={() => {}}/>
    </div>
    <div className="learn-bar">
      <button className="btn sm" aria-label={t(playing ? "learn.pause" : "learn.play")} onClick={() => {
        if (index === last) seek(0);
        setPlay(!playing);
      }}>{playing ? <IconPlayerPause size={15}/> : <IconPlayerPlay size={15}/>}</button>
      <button className="btn sm" aria-label={t("learn.rewind")} onClick={() => seek(0)}><IconRefresh size={15}/></button>
      <input type="range" aria-label={t("learn.timeline")} min={0} max={last} value={index}
        onChange={e => { setPlay(false); seek(e.target.valueAsNumber); }}/>
      <select className="input" value={speed} aria-label={t("learn.speed")} onChange={e => setSpeed(Number(e.target.value))}>
        {[0.25, 0.5, 1, 2].map(n => <option value={n} key={n}>{n}×</option>)}
      </select>
    </div>
    <div className="learn-bar">
      <code>{(["x", "y", "z", "w"] as const).map(k => k.toUpperCase() + " " + Math.round(tip[k])).join(" · ")}°</code>
      <span className="chip">{t("guide.cup")} · {t(lab.held || lab.marks.includes("vacuum") ? "common.on" : "common.off")}</span>
      <span>{t("guide.result", { n: lab.placed.length, total: lab.columns * lab.rows })}</span>
    </div>
    <strong>{t(caption)}</strong>
  </section>;
}
