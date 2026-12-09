// The totals of the shift (or of today) on the operator screen: what was made, how long the
// cell ran, how many faults. Uses the operator screen's card styles.
// OWNER: ui-production.
import { useT } from "../../i18n";
import { clock, countText, duration } from "./model";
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
