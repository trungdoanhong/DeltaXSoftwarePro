// The totals of the shift (or of today) on the operator screen: what was made, how long the
// cell ran, how many faults. Uses the operator screen's card styles.
// OWNER: ui-production.
import { useT } from "../../i18n";
import { clock, countText, duration, offsetText, PRACTICE_OFFSET_WARN_MM } from "./model";
import type { Production } from "./useProduction";

/** `production` is `useProduction("shift")`, kept by the screen, which also needs the setup. */
export function ProductionCard({ production }: { production: Production }) {
  const t = useT();
  const { setup, period, report } = production;
  if (!setup || !period || !report) return null;
  // Runs that ended on an error in a program: not a fault of the cell, but the operator must
  // see that they happened.
  const errors = report.runs.filter((run) => run.end === "failed").length;
  const title =
    period.kind === "shift" && period.shift
      ? `${t("production.card.shift", { n: period.shift })} · ${clock(period.from)} – ${clock(period.to)}`
      : t("production.card.today");
  return (
    <section className="op-card">
      <h2 className="op-card-title">{title}</h2>
      <div className="op-metrics">
        {setup.countVar !== null && (
          <div className="op-metric">
            <span className="op-metric-label">{t("production.card.count")}</span>
            <span className="op-metric-value">{countText(report.total.count ?? 0)}</span>
          </div>
        )}
        <div className="op-metric">
          <span className="op-metric-label">{t("production.card.runTime")}</span>
          <span className="op-metric-value">{duration(report.total.runMs)}</span>
        </div>
        <div className="op-metric" title={t("production.card.faults.hint")}>
          <span className="op-metric-label">{t("production.card.faults")}</span>
          <span className="op-metric-value">{report.total.faults}</span>
        </div>
        {errors > 0 && (
          <div className="op-metric" data-tone="bad" title={t("production.card.errors.hint")}>
            <span className="op-metric-label">{t("production.card.errors")}</span>
            <span className="op-metric-value">{errors}</span>
          </div>
        )}
      </div>
    </section>
  );
}

/**
 * The practice report of the latest run on the simulators: what the simulated tool truly did.
 * Misses, or a mean offset of a few millimetres, mean a calibration or a place is off.
 */
export function PracticeCard({ production }: { production: Production }) {
  const t = useT();
  const run = production.report?.runs.find((r) => r.practice);
  const practice = run?.practice;
  if (!run || !practice) return null;
  const off = practice.offsetMm ?? null;
  return (
    <section className="op-card">
      <h2 className="op-card-title">{run.end === null ? t("production.practice.now") : t("production.practice.last")}</h2>
      <div className="op-metrics">
        <div className="op-metric">
          <span className="op-metric-label">{t("production.practice.taken")}</span>
          <span className="op-metric-value">{practice.taken}</span>
        </div>
        <div className="op-metric" data-tone={practice.missed > 0 ? "bad" : undefined} title={t("production.practice.missed.hint")}>
          <span className="op-metric-label">{t("production.practice.missed")}</span>
          <span className="op-metric-value">{practice.missed}</span>
        </div>
        <div className="op-metric">
          <span className="op-metric-label">{t("production.practice.putDown")}</span>
          <span className="op-metric-value">{practice.putDown}</span>
        </div>
        <div
          className="op-metric"
          data-tone={off !== null && off >= PRACTICE_OFFSET_WARN_MM ? "warn" : undefined}
          title={t("production.practice.offset.hint")}
        >
          <span className="op-metric-label">{t("production.practice.offset")}</span>
          <span className="op-metric-value">{off === null ? "—" : t("production.practice.mm", { n: offsetText(off) })}</span>
        </div>
      </div>
      <p className="op-muted">{t("production.practice.hint")}</p>
    </section>
  );
}
