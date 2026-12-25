import { useState } from "react";
import { parseNumber } from "../../components/format";
import { useT } from "../../i18n";
import { cycleOrder } from "../templates/plan";
import { sequence, calibration } from "./lab";
import { incidents, shuffle, type Incident } from "./curriculum";
import { classify, correct, incident, remedies, shapes, verifyCycle } from "./drills";

interface Exercise {
  mark(key: string): void;
  mistake(): void;
  solo: boolean;
}

export function Assembly({ kind, complete, mistake, solo }: Pick<Exercise, "mistake" | "solo"> & {
  kind: "fixed" | "feed" | "exam";
  complete(order: string[]): void;
}) {
  const t = useT();
  const expected: readonly string[] = kind === "exam" ? cycleOrder : kind === "fixed" ? sequence : ["shake", "settle", "detect"];
  const [choices] = useState(() => shuffle(expected));
  const [order, set] = useState<string[]>([]);
  const [bad, setBad] = useState(false);
  const name = (key: string) => t((kind === "exam" ? "learn." : "ac.") + key);
  return <section className="learn-drill">
    <strong>{t("learn.assemble")}</strong>
    <div className="learn-bar">{choices.map(key => <button className="btn sm" key={key}
      disabled={order.includes(key)} onClick={() => { set([...order, key]); setBad(false); }}>{name(key)}</button>)}</div>
    {!!order.length && <div>{order.map(name).join(" → ")}</div>}
    <div className="learn-bar">
      <button className="btn sm" disabled={!order.length} onClick={() => { set(order.slice(0, -1)); setBad(false); }}>{t("ac.undo")}</button>
      <button className="btn sm" disabled={order.length !== expected.length} onClick={() => {
        if (order.some((v, i) => v !== expected[i])) { mistake(); setBad(true); }
        else complete(order);
      }}>{t("learn.validate")}</button>
    </div>
    {bad && <span role="status" className="guide-alert">{t("guide.tryAgain")}{!solo && " · " + t("learn.nextBlock", {
      name: name(expected[order.findIndex((v, i) => v !== expected[i])]),
    })}</span>}
  </section>;
}

export function ScaleLab({ mark, mistake, solo }: Exercise) {
  const t = useT();
  const [spacing, set] = useState("");
  const [error, show] = useState<number>();
  return <section className="learn-drill">
    <strong>{t("learn.baseline")}</strong>
    <svg viewBox="0 0 240 94" aria-hidden>
      <path d="M30 78L120 6L210 78Z" fill="var(--accent-bg)" stroke="var(--accent)"/>
      <g fontSize="12" fill="currentColor"><text x="24" y="92">A</text><text x="206" y="92">B</text>
        <text x="132" y="16">C (0, 40)</text><text x="97" y="70">400 px</text></g>
    </svg>
    <label>{t("guide.scale")}<input className="input" inputMode="decimal" value={spacing}
      onChange={e => { set(e.target.value); show(undefined); }}/></label>
    <button className="btn sm" disabled={!spacing} onClick={() => {
      const fit = calibration(parseNumber(spacing) ?? Number.NaN);
      if (!Number.isFinite(fit.error) || fit.error >= 0.5) mistake();
      else { mark("baseline"); mark("verify"); }
      show(fit.error);
    }}>{t("ac.verify")}</button>
    {error !== undefined && <span role="status">{t("learn.residual", { n: Number.isFinite(error) ? error.toFixed(2) : "—" })}
      {!solo && !(error < .5) && " · " + t("guide.scaleHelp")}</span>}
  </section>;
}

export function ModelLab({ mark, mistake }: Exercise) {
  const t = useT();
  const [model, choose] = useState(-1);
  const [tolerance, change] = useState(0);
  const [checked, test] = useState(false);
  const result = classify(model, tolerance);
  return <section className="learn-drill">
    <strong>{t("learn.model")}</strong><span>{t("learn.validation")}</span>
    <div className="learn-shapes">{shapes.map((item, i) => <button key={i} aria-pressed={model === i}
      className="btn" onClick={() => { choose(i); test(false); }}>
      <span style={{ width: item.length, height: item.width, background: item.blue ? "#287aef" : "#df6351" }}/>
      {item.length}×{item.width}{checked && result.matches[i] ? " ✓" : ""}
    </button>)}</div>
    <label>± {tolerance} mm<input type="range" min={0} max={7} value={tolerance}
      onChange={e => { change(e.target.valueAsNumber); test(false); }}/></label>
    <button className="btn sm" disabled={model < 0} onClick={() => {
      test(true);
      if (result.passed) mark("classified");
      else mistake();
    }}>{t("learn.validate")}</button>
    {checked && <span role="status">{t("learn.matches", { n: result.good, bad: result.falsePositives })}</span>}
  </section>;
}

function IncidentLab({ kind, mark, mistake, solo }: Exercise & { kind: Incident }) {
  const t = useT();
  const [s, set] = useState(() => incident(kind));
  const [failed, fail] = useState(false);
  const [choices] = useState(() => shuffle(remedies));
  const issue = !s.homed ? "stopped" : !s.stock ? "empty" : !s.capacity ? "full" : s.overlap ? "overlap" :
    !s.blue ? "wrong" : s.error ? "drift" : s.offset ? "miss" : s.image ? "ready" : "scan";
  return <section className="learn-drill">
    <strong>{t("learn.incident", { n: incidents.indexOf(kind) + 1 })}</strong>
    {!s.released && <span role="status">{t("learn.issue." + issue)}</span>}
    <svg viewBox="0 0 254 90" aria-hidden>
      <rect x="2" y="2" width="150" height="86" rx="6" fill="#263648"/>
      {Array.from({ length: s.stock }, (_, i) => <rect key={i} width="32" height="12" rx="3" fill={s.blue ? "#388afa" : "#e97657"}
        transform={s.overlap && i === 1 ? "translate(35 13) rotate(50)" : "translate(" + (15 + i * 40) + " " + (22 + (i % 2) * 29) + ") rotate(-12)"}/>)}
      {s.homed && !!s.stock && <circle r="10" cx={32 + s.offset + s.error} cy="25" stroke={s.image ? "#61e7b9" : "#fff"} fill="none"/>}
      {[0, 1, 2].map(i => <rect key={i} x="182" y={4 + i * 28} width="50" height="19" rx="3"
        fill={i < 3 - s.capacity ? "#388afa" : "#263648"}/>)}
    </svg>
    <div className="learn-bar">{choices.map(key => <button key={key} className="btn sm" disabled={!!s.released}
      onClick={() => { set(correct(s, key)); fail(false); }}>{t("learn.fix." + key)}</button>)}</div>
    {s.released ? <button className="btn sm" onClick={() => mark(kind)}>✓ {t("learn.recovered")}</button> :
      <button className="btn primary sm" onClick={() => {
        const after = verifyCycle(s);
        if (!after.released) { mistake(); fail(true); }
        set(after);
      }}>{t("learn.testCycle")}</button>}
    {failed && <span className="guide-alert">{t(solo ? "guide.tryAgain" : "learn.recoveryHint")}</span>}
  </section>;
}

export function Recovery(props: Exercise & { checks: string[] }) {
  const kind = incidents.find(k => !props.checks.includes(k));
  return kind ? <IncidentLab key={kind} kind={kind} {...props}/> : null;
}
