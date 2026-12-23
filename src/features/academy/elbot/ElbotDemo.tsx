import { useEffect, useMemo, useState } from "react";
import { IconPlayerPause, IconPlayerPlay, IconRefresh } from "@tabler/icons-react";
import { useT } from "../../../i18n";
import { sampleAt } from "../../dryview/model";
import Robot3DView from "../../robot3d/Robot3DView";
import { useStop } from "../../stop/stop";
import { slots, tcp } from "./course";
import { replay } from "./replay";
import "./elbot.css";

export function TrayMap({ count, two = false }: { count: number; two?: boolean }) {
  const t = useT();
  const layer = two && count > slots.length ? 2 : 1;
  return <div>
    <div className="learn-bar"><strong>{t("armLab.layer", { n: layer })}</strong>
      <span>{count} / {two ? 16 : 8}</span></div>
    <div className="arm-lab-grid">{slots.map((point, i) => {
      const n = i + 1 + (layer-1)*slots.length;
      const name = ["A", "", "", "B", "C"][i];
      return <span key={i} data-filled={n <= count} aria-current={n === count+1 ? "step" : undefined}
        title={`X ${point.x} · Y ${point.y}`}>{name} {n}{n <= count && " ✓"}</span>;
    })}</div>
  </div>;
}

export default function ElbotDemo({ id }: { id: number }) {
  const t = useT();
  const clip = useMemo(() => replay(id), [id]);
  const [time, seek] = useState(0);
  const [playing, play] = useState(false);
  const [speed, setSpeed] = useState(id >= 8 ? 4 : 1);
  const end = time >= clip.durationMs;
  const active = playing && !end;
  useEffect(() => useStop.subscribe((s, prev) => { if (s.sending > prev.sending) play(false); }), []);
  useEffect(() => {
    if (!active) return;
    let at = performance.now();
    const timer = setInterval(() => {
      const now = performance.now();
      const dt = Math.min(100, now-at) * speed;
      at = now;
      seek(old => Math.min(clip.durationMs, old + dt));
    }, 40);
    return () => clearInterval(timer);
  }, [active, speed, clip]);
  const sample = sampleAt(clip, time);
  // Before the first Cartesian move only J5 turns. All transfers keep the cup vertical.
  const pose = { ...sample, w: time < clip.readyAt ? -90 + (sample.joints?.[4] ?? 0) : 180, u: 0, v: 0 };
  const dropped = clip.initial + clip.releases.filter(e => e.tMs <= time).length;
  return <div className="arm-lab-demo">
    <div className="arm-lab-view">
      <Robot3DView profile="elbot" profileName="Elbot" geometry={null} ws={null} axes={["x","y","z","w","u","v"]}
        controlView still points={[]} pos={pose} joints={sample.joints} effector="vacuum" toolLength={tcp}
        toolOn={sample.tool} load={clip.load} loadAt={time}/>
      <div className="arm-lab-data">
        <strong>{t("armLab.recorded")}</strong>
        <code>X {sample.x.toFixed(1)} · Y {sample.y.toFixed(1)} · Z {sample.z.toFixed(1)}</code>
        {id <= 4 && <code>{sample.joints?.map((q,i) => <span key={i}>J{i+1} {q.toFixed(1)}° </span>)}</code>}
        <span className={sample.tool ? "chip accent" : "chip"}>D0 · {t(sample.tool ? "common.on" : "common.off")}</span>
        {id >= 8 && <TrayMap count={dropped} two={id === 9}/>}
        <span>{t("armLab." + id + ".look")}</span>
      </div>
    </div>
    <div className="learn-bar">
      <button className="btn sm" onClick={() => { if (end) seek(0); play(!active); }}>
        {active ? <IconPlayerPause size={15}/> : <IconPlayerPlay size={15}/>}{t(active ? "pack.pause" : "learn.watch")}</button>
      <button className="btn sm" aria-label={t("pack.again")} onClick={() => { play(false); seek(0); }}><IconRefresh size={14}/></button>
      <input type="range" min={0} max={clip.durationMs} value={time} step={1} aria-label={t("learn.timeline")}
        onChange={e => { play(false); seek(+e.target.value); }}/>
      <select className="input" aria-label={t("learn.speed")} value={speed} onChange={e => setSpeed(+e.target.value)}>
        {[.5,1,2,4,8].map(n => <option key={n} value={n}>{n}×</option>)}
      </select>
    </div>
  </div>;
}
