// The timeline of a dry run played on a robot in the workspace view: play / pause, a slider over
// the run with a red mark at each collision, the time and the program line, the speed, close.
// Keys: none of its own (Esc is STOP everywhere); the slider takes the arrow keys as any slider.
// OWNER: ui-dryview.
import { IconAlertTriangle, IconPlayerPauseFilled, IconPlayerPlayFilled, IconRefresh, IconX } from "@tabler/icons-react";
import { useMemo } from "react";
import type { DeviceId, DryRunCollision } from "../../api/types";
import { useT } from "../../i18n";
import { phaseAt, weldTrack } from "./weld";
import { hitsUntil, playbackOf, sampleAt } from "./model";
import { dryView, useDryView, type DrySpeed } from "./store";
import "./dryview.css";

const SPEEDS: DrySpeed[] = [0.5, 1, 2];

const seconds = (ms: number) => (Math.round(ms / 100) / 10).toFixed(1);
const mm = (v: number) => String(Math.round(v * 10) / 10);

function hitText(t: ReturnType<typeof useT>, c: DryRunCollision): string {
  const what = t(`program.dry.hit.${c.with}`, { name: c.name ?? "" });
  const vars = { time: seconds(c.at.tMs ?? 0), depth: mm(c.depthMm), what, line: c.line ?? "" };
  return t(c.line == null ? "dryview.hit.noLine" : "dryview.hit", vars);
}

export function DryRunTimeline({ device }: { device: DeviceId }) {
  const t = useT();
  const shown = useDryView((s) => s.shown);
  const at = useDryView((s) => s.at);
  const playing = useDryView((s) => s.playing);
  const speed = useDryView((s) => s.speed);
  const pb = useMemo(() => (shown ? playbackOf(shown.report, device) : null), [shown, device]);
  const pass = shown?.device === device ? shown.scene?.weld : null;
  const weld = useMemo(() => (pass && pb ? weldTrack(pass, pb.points) : null), [pass, pb]);
  if (!shown || !pb) return null;

  const report = shown.report;
  const total = pb.durationMs;
  const now = Math.min(at, total);
  const sample = sampleAt(pb, now);
  const phase = weld && pass?.process ? phaseAt(pass.process,weld.intervals,now) : null;
  const arc = weld?.at(now, sample).arc;
  const hits = hitsUntil(pb, now).length;
  const atEnd = now >= total;
  const collisions = report.collisions?.filter((c) => c.device === device).length ?? 0;
  const tone = report.verdict !== "completed" ? "bad" : collisions > 0 ? "warn" : "ok";
  const where = (ms: number) => (total > 0 ? Math.min(Math.max(ms / total, 0), 1) : 0);

  return (
    <section className="dry-timeline" aria-label={t("dryview.label")} title={t("dryview.nothingSent")}>
      <div className="dry-row">
        <button
          type="button"
          className="btn sm icon dry-play"
          aria-label={playing ? t("dryview.pause") : atEnd ? t("dryview.replay") : t("dryview.play")}
          title={playing ? t("dryview.pause") : atEnd ? t("dryview.replay") : t("dryview.play")}
          onClick={() => dryView.setPlaying(!playing)}
        >
          {playing ? (
            <IconPlayerPauseFilled size={14} aria-hidden />
          ) : atEnd ? (
            <IconRefresh size={14} aria-hidden />
          ) : (
            <IconPlayerPlayFilled size={14} aria-hidden />
          )}
        </button>
        <span className="dry-name" title={shown.programName}>
          {t("dryview.title", { name: shown.programName })}
        </span>
        <span className={`chip ${tone} dry-verdict`}>{t(`program.dry.verdict.${report.verdict}`)}</span>
        <span className="grow" />
        <button type="button" className="btn sm icon ghost" aria-label={t("dryview.close")} title={t("dryview.close")} onClick={() => dryView.close()}>
          <IconX size={14} aria-hidden />
        </button>
      </div>

      {weld ? (
        <div className="dry-row">
          <button type="button" className="btn sm" onClick={() => {
            dryView.setAt(weld.from);
            dryView.setPlaying(true);
          }}>
            <IconPlayerPlayFilled size={14} aria-hidden />{t("dryview.weld.replay")}
          </button>
          {phase ? <span className="chip">{t("dryview.weld.seam",{n:phase.seam})}</span> : null}
          {arc ? <span className="chip accent">{t("dryview.weld.arc")}{phase?.current ? ` · ${phase.current} A` : ""}</span>
            : phase?.label ? <span className="chip">{t(phase.label)}</span> : null}
        </div>
      ) : pass && report.verdict === "completed" ? <div className="dry-row">{t("dryview.weld.incomplete")}</div> : null}
      <div className="dry-track">
        <input
          type="range"
          className="dry-slider"
          min={0}
          max={Math.max(total, 1)}
          step={1}
          value={Math.round(now)}
          aria-label={t("dryview.scrub")}
          aria-valuetext={t("dryview.time", { now: seconds(now), total: seconds(total) })}
          onChange={(e) => {
            dryView.setPlaying(false);
            dryView.setAt(Number(e.currentTarget.value));
          }}
        />
        <div className="dry-marks">
          {pb.collisions.map((c, i) => {
            const text = hitText(t, c);
            return (
              <button
                key={`${c.with}:${c.name ?? ""}:${i}`}
                type="button"
                className={`dry-mark${(c.at.tMs ?? 0) <= now ? " is-past" : ""}`}
                style={{ left: `calc(var(--dv-thumb) / 2 + (100% - var(--dv-thumb)) * ${where(c.at.tMs ?? 0)})` }}
                title={text}
                aria-label={text}
                onClick={() => {
                  dryView.setPlaying(false);
                  dryView.setAt(c.at.tMs ?? 0);
                }}
              />
            );
          })}
        </div>
      </div>

      <div className="dry-row dry-status">
        <span className="dry-time">{t("dryview.time", { now: seconds(now), total: seconds(total) })}</span>
        {sample.line != null ? <span className="dry-line">{t("dryview.line", { n: sample.line })}</span> : null}
        {sample.tool ? <span className="chip accent">{t("dryview.toolOn")}</span> : null}
        {hits > 0 ? (
          <span className="chip bad">
            <IconAlertTriangle size={12} aria-hidden />
            {t("dryview.hits", { n: hits })}
          </span>
        ) : null}
        <span className="grow" />
        <span className="dry-speed" role="group" aria-label={t("dryview.speed")} title={t("dryview.speed")}>
          {SPEEDS.map((s) => (
            <button
              key={s}
              type="button"
              className={`btn sm${s === speed ? " is-on" : ""}`}
              aria-pressed={s === speed}
              onClick={() => dryView.setSpeed(s)}
            >
              {s}×
            </button>
          ))}
        </span>
      </div>
    </section>
  );
}
