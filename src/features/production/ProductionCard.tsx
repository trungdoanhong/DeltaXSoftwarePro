// The totals of the shift (or of today) on the operator screen: what was made, how long the
// cell ran, how many faults. Uses the operator screen's card styles.
// OWNER: ui-production.
import { useT } from "../../i18n";
import { clock, countText, duration } from "./model";
import { useProduction } from "./useProduction";

export function ProductionCard() {
  const t = useT();
  const { setup, period, report } = useProduction("shift");
  if (!setup || !period || !report) return null;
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
        <div className="op-metric">
          <span className="op-metric-label">{t("production.card.faults")}</span>
          <span className="op-metric-value">{report.total.faults}</span>
        </div>
      </div>
    </section>
  );
}
