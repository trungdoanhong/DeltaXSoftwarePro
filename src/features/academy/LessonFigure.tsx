import { IconArrowRight, IconCamera, IconCheck, IconFocus2, IconGridDots, IconArrowBarToDown } from "@tabler/icons-react";
import type { DeviceInfo } from "../../api/types";
import { useT } from "../../i18n";
import { type batchState, taught } from "./course";

interface Props {
  id: number;
  robot: DeviceInfo["state"]["robot"];
  batch: ReturnType<typeof batchState>;
  next: number;
  busy: boolean;
}

export function LessonFigure({ id, robot, batch, next, busy }: Props) {
  const t = useT();
  if ([10, 12, 14].includes(id) && batch.tray) {
    const { picked, released, placed, total, tray, current, success } = batch;
    return <div className="guide-figure" data-success={success}>
      <div className="guide-grid" style={{ gridTemplateColumns: "repeat(" + tray.columns + ", 1fr)" }} aria-hidden>
        {Array.from({ length: total }, (_, i) => <span key={i} data-filled={i < placed}>
          {i < placed ? <IconCheck size={14}/> : i + 1}
        </span>)}
      </div>
      <div>
        <strong role="status">{t(success ? "guide.batch" : current ? "guide.result" : "guide.waiting",
          { n: success || current ? placed : total, total })}</strong>
        {current && <div>{t("guide.counts", { picked, released })}</div>}
        {busy && current && <div>{t(placed === total ? "guide.finishing" : "guide.running")}</div>}
      </div>
    </div>;
  }
  if (id >= 2 && id <= 5) {
    const p = robot?.positionTrusted ? robot.position : null;
    const target = id === 5 && next >= 0 ? taught[next] : undefined;
    const fmt = (value?: number | null) => value == null ? "—" : Number(value.toFixed(2));
    return <div className="guide-figure">
      <svg width="48" height="48" viewBox="-24 -24 48 48" aria-hidden>
        <path d="M-20 0H20 M0 20V-20" stroke="currentColor" opacity=".5"/>
        <circle r="16" stroke="currentColor" fill="none" strokeDasharray="2 3"/>
        {p && <path d="M-15 -3 H10 V-7 L20 0 L10 7 V3 H-15 Z" fill="var(--accent)" transform={"rotate(" + -(p.w ?? 0) + ")"}/>}
      </svg>
      <div>
        <code>X {fmt(p?.x)} · Y {fmt(p?.y)} · Z {fmt(p?.z)}<br/>W {fmt(p?.w)}°</code>
        {id === 4 && <> · {t(robot?.endEffector?.on ? "common.on" : "common.off")}</>}
        {id === 3 && <div>{t("guide.target")} · 20, −10, −672, 30°</div>}
        {target && <div>{target[0]} · {target.slice(1).join(", ")}</div>}
      </div>
    </div>;
  }
  if (id === 6) return <div className="guide-figure">
    <svg width="92" height="38" viewBox="0 0 92 38" aria-hidden>
      <path d="M6 32 V6 H86 V32 M81 27 L86 32 L91 27" stroke="var(--accent)" strokeWidth="2" fill="none"/>
      <circle cx="6" cy="32" r="4" fill="currentColor"/>
    </svg>
    <code>Safe · Z −672<br/>Pick → Place</code>
  </div>;
  if (id === 1 || (id >= 7 && id <= 9) || id === 11) return <div className="guide-figure guide-flow">
    {id === 11 ? <><IconGridDots/>500 ms</> : <><IconCamera/>{t("ac.camera")}</>}<IconArrowRight/>
    {id === 1 ? <><IconArrowBarToDown/>{t("guide.cup")}<IconArrowRight/><IconGridDots/>{t("ac.tray")}</> :
      id === 11 ? <><IconCamera/>3 × Blue bar</> : <><IconFocus2/>{id === 8 ? "px → mm" : id === 7 ? t("guide.area") : "X · Y · A → W"}</>}
  </div>;
  return null;
}
