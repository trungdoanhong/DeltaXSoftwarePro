import { trayFields, trayRanges } from "../templates/feeder";
import type { Dispatch } from "react";
import { useT } from "../../i18n";
import { toPixel, SCENE } from "../../api/practiceScene";
import { calibration, checks, faults, has, inFrame, refs, sequence, slots, validTray, type Action, type Lab } from "./lab";
import { visibleParts } from "./Station";

type Props = { s: Lab; send: Dispatch<Action> };
const blocks = {
  approach: "G01 X0 Y0 Z-672 W0 F100",
  take: "G01 Z-702\nM03 D0 W1\ndelay(300)",
  lift: "G01 Z-672",
  transfer: "G01 X-48 Y-116 W0",
  release: "G01 Z-702\nM05 D0\ndelay(300)",
  clear: "G01 Z-672",
};

export function Camera({ s, send, passive = false }: Props & { passive?: boolean }) {
  const t = useT();
  const select = (value: string) => send({ type: "select", value });
  const target = (value: string) => passive ? {} : ({
    role: "button", tabIndex: 0, onClick: () => select(value),
    onKeyDown: (e: React.KeyboardEvent) => {
      if (e.key === "Enter" || e.key === " ") { e.preventDefault(); select(value); }
    },
  });
  const [u, v] = toPixel(0, 0);
  return <svg viewBox="0 0 800 600" className="ac-camera" aria-label={t("ac.camera")}>
    <rect width="800" height="600" fill="#202d40" />
    <g transform={`translate(${u},${v}) rotate(${SCENE.turn})`}>
      <rect x={-4*s.roi} y="-200" width={8*s.roi} height="400" fill="#2b4057" stroke="#65ded0" strokeWidth="3" strokeDasharray="10 8" />
      <path d="M-360 0H360 M0 -230V230" stroke="#6c869c" strokeWidth="2" />
    </g>
    {s.id === 8 ? refs.map(([x, y], i) => {
      const [px, py] = toPixel(x, y);
      const name = "ABC"[i];
      return <g key={name} transform={`translate(${px} ${py})`} {...(i < 2 ? target(name) : {})}>
        <circle r="38" fill={has(s, name) || (i === 2 && has(s, "verify")) ? "#057560" : "#244b92"} stroke="white" strokeWidth="3" />
        <path d="M-25 0H25M0 -25V25" stroke="white" strokeWidth="3" />
        <text textAnchor="middle" y="78">{name}</text>
      </g>;
    }) : visibleParts(s).map((p, i) => {
      const [x, y] = toPixel(p.x, p.y);
      return <g key={i} transform={`translate(${x},${y}) rotate(${SCENE.turn - p.w})`}
        {...(s.id === 9 ? target("sample") : {})} aria-label={t("ac.bar", { n: i + 1 })}>
        <rect x="-64" y="-24" width="128" height="48" rx="4" fill="#2c79ec" stroke={has(s, "sample") || s.capture ? "#9af7dc" : "#86acff"} strokeWidth="3" />
        <circle r="6" fill={Math.abs(p.x) <= s.roi ? "white" : "#ef6666"} />
      </g>;
    })}
    {s.capture && s.fresh && s.id !== 8 && inFrame(s).map((p, i) => {
      const [x, y] = toPixel(p.x, p.y);
      return <g key={i} transform={`translate(${x} ${y})`} pointerEvents="none">
        <path d="M-23 0H23 M0 -23V23" stroke="#fff" strokeWidth="3"/>
        <text y={i === 1 ? 100 : -90} textAnchor="middle">{p.w}°</text>
      </g>;
    })}
    {s.id === 9 && <g opacity={has(s, "reject") ? .22 : 1}>
      <circle cx="184" cy="421" r="35" fill="#de5d47" />
      <path d="M535 406H650M590 380L634 457" stroke="#287aef" strokeWidth="46" />
    </g>}
    <text x="25" y="44">Practice · 800 × 600 px</text>
    <text x="25" y="570">{s.id === 8 ? "AB = 400 px" : t("ac.found", { n: s.id === 9 && !has(s, "detect") ? "—" : inFrame(s).length })}</text>
  </svg>;
}

export function Practice({ s, send }: Props) {
  const t = useT();
  const a = (name: string) => t("ac." + name);
  const button = (type: "grip" | "home" | "lift" | "release" | "run" | "pick" | "feed" | "capture" | "measure" | "verify" | "undo" | "detect" | "preview",
    key: string = type, primary = true) =>
    <button className={primary ? "btn primary" : "btn"} onClick={() => send({ type })}>{a(key)}</button>;
  const range = (key: "roi" | "offset" | "columns" | "rows" | "pitch", min: number, max: number, step: number) =>
    <label className="ac-range">{a(key)}<input type="range" min={min} max={max} step={step} value={s[key]}
      onChange={e => send({ type: "set", key, value: e.currentTarget.valueAsNumber })} /><b>{s[key]}</b></label>;
  const result = calibration(s.spacing);
  const points = slots(s);
  const jog = <div className="ac-jog">{(s.id === 2 ? ["w"] as const : ["x", "y", "z", "w"] as const).map(axis =>
    <div className="ac-buttons" key={axis}>{[-1, 1].map(sign =>
      <button key={sign} className="btn" disabled={!s.homed} onClick={() => send({ type: "jog", axis, value: sign * (axis === "w" ? 15 : 10) })}>
        {axis.toUpperCase()}{sign < 0 ? "−" : "+"}</button>)}</div>)}</div>;
  const detected = s.capture && <div className="ac-results">{inFrame(s).map(p =>
    <code key={p.x}>X {p.x} · Y {p.y} · A {p.w}°</code>)}</div>;
  const exercise = () => {
    if ((s.id === 8 || s.id === 9) && s.view !== "camera") return a("useCamera");
    switch (s.id) {
      case 1: return <p>{a("viewHint")}</p>;
      case 2: return <>{button("home")}{jog}</>;
      case 3: return jog;
      case 4: return <>{button("grip")}{button("lift", "lift", false)}{button("release", "drop", false)}</>;
      case 5: return <div className="ac-stack">{["Pick", "Place", "Safe"].map((name, i) =>
        <div className="ac-buttons" key={name}>
          <button className="btn" onClick={() => send({ type: "goto", value: name })}>{t("ac.move", { name })}</button>
          <button className="btn" disabled={!!s.points[i]} onClick={() => send({type:"point", value:name})}>{t("ac.save", { name })}</button>
          {s.points[i] && <code>✓ {s.points[i].x}, {s.points[i].y}, {s.points[i].z}</code>}
        </div>)}</div>;
      case 6: return <>
        {[2, 0, 5, 1, 4, 3].map(i => <button className="btn" key={i} disabled={s.blocks.includes(sequence[i])}
          onClick={() => send({ type: "block", value: sequence[i] })}>{a(sequence[i])}</button>)}
        {button("undo", "undo", false)}{button("run")}
        {!!s.blocks.length && <div className="ac-stack"><b>{s.blocks.map(a).join(" → ")}</b><small>{a("blocks")}</small>
          <pre>{["G90", ...s.blocks.map(k => blocks[k as keyof typeof blocks])].join("\n")}</pre></div>}
      </>;
      case 7: return <>{range("roi", 25, 85, 5)}{button("capture")}{button("detect", "detect", false)}{detected}</>;
      case 8: return <>
        <label>AB (mm) <input type="number" min="0" max="200" value={s.spacing || ""} placeholder="mm"
          onChange={e => send({ type: "set", key: "spacing", value: Number(e.target.value) })}/></label>
        {button("measure")}{button("verify", "verify", false)}
        {s.measured && <code>{result.scale.toFixed(3)} mm/px · C ({result.x.toFixed(1)}, {result.y.toFixed(1)}) · Δ {result.error.toFixed(2)} mm</code>}
      </>;
      case 9: return <>{button("detect")}<button className="btn" onClick={() => send({ type: "select", value: "reject" })}>{a("reject")}</button>
        {has(s, "reject") && a("ignored")}{detected}</>;
      case 10: return <>{button("capture", "capture", false)}{!has(s, "placed") && button("pick", "pick", false)}{button("run")}{detected}</>;
      case 11: return <>{button("feed", "shake")}{button("detect", "detect", false)}{detected}</>;
      case 12: return <>
        <fieldset className="ac-sliders" disabled={!!s.placed.length}>
          {trayFields.map(key => <div key={key}>{range(key, trayRanges[key][0], trayRanges[key][1],
            key === "offset" ? 5 : key === "pitch" ? 2 : 1)}</div>)}
        </fieldset>
        <code>1 → ({points[0].x}, {points[0].y}) · {s.placed.length}/{points.length}</code>
        {validTray(s) ? button("run") : a("limit")}
      </>;
      case 13: return <>{faults.map(value => <button key={value} className="btn" disabled={!!s.fault}
        onClick={() => send({ type: "fault", value })}>{a(value)}</button>)}
        {s.fault && <div className="ac-stack">
          <b>{a(s.fault === "miss" ? "cupCheck" : s.fault)}</b>
          {faults.map(value => <button key={value} className="btn" onClick={() => send({ type: "recover", value })}>{a("recover." + value)}</button>)}
        </div>}</>;
      case 14: return has(s,"preview") ? <>
        <b>{s.product}</b><code>Made {s.placed.length}/3</code>{button("run")}
      </> : <>
        <input aria-label={a("product")} placeholder={a("product")} maxLength={40} value={s.product}
          onChange={e => send({ type: "product", value: e.target.value })} />
        <label><input type="checkbox" checked={s.counter} onChange={() => send({type:"counter"})}/> {a("counter")}</label>
        {button("preview")}
      </>;
      case 15: return <div className="ac-stack">{checks.map(value => <label key={value}>
        <input type="checkbox" checked={has(s,value)} onChange={() => send({ type: "check", value })}/>
        {a(value === "grip" ? "gripCheck" : value)}</label>)}<small>{a("safety")}</small></div>;
    }
  };
  return <fieldset disabled={s.stopped || !!s.queue.length} className="ac-buttons ac-practice">{exercise()}</fieldset>;
}
