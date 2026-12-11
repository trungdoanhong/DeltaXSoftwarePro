// Production panel: what the cell made in a period — totals, a line per product, every Run
// and every fault — read from the journal the core keeps in the project.
// OWNER: ui-production.
import { useState } from "react";
import { IconDownload, IconSettings } from "@tabler/icons-react";
import { api } from "../../api";
import type { ErrorCode, PluginCommand, ProductionFault, ProductionReport, ProductionRun, ProductionTable, ProductionTotal } from "../../api/types";
import { errorText } from "../../components/format";
import {
  countText,
  doorKey,
  duration,
  endKey,
  endTone,
  offsetText,
  periodKinds,
  PRACTICE_OFFSET_WARN_MM,
  periodText,
  runCount,
  runTime,
  utcOffsetMin,
  when,
  type Period,
  type PeriodKind,
} from "../../features/production/model";
import { ProductionSetupDialog } from "../../features/production/ProductionSetupDialog";
import { FindCode, Quality } from "../../features/production/Quality";
import { useProduction } from "../../features/production/useProduction";
import { useT } from "../../i18n";
import { useApp } from "../../store/app";
import { ui } from "../../store/ui";
import type { PanelProps } from "../../workspace/panels";
import "../../features/production/production.css";

const PERIOD_KEYS: Record<PeriodKind, string> = {
  shift: "production.period.shift",
  today: "production.period.today",
  yesterday: "production.period.yesterday",
  week: "production.period.week",
  month: "production.period.month",
};

export function ProductionPanel(_props: PanelProps) {
  const t = useT();
  const [kind, setKind] = useState<PeriodKind>("shift");
  const [settingUp, setSettingUp] = useState(false);
  const { setup, period, report, failed } = useProduction(kind);
  const project = useApp((s) => s.project);

  if (!setup || !period || !report) {
    return <div className="prod prod-empty muted">{failed ? t("production.failed") : t("common.loading")}</div>;
  }
  const kinds = periodKinds(setup.shifts);
  const now = Date.now();

  const exportTable = async (table: ProductionTable) => {
    try {
      const day = new Date(period.from);
      const stamp = `${day.getFullYear()}-${String(day.getMonth() + 1).padStart(2, "0")}-${String(day.getDate()).padStart(2, "0")}`;
      const dest = await api.pickSaveFile({
        title: t(`production.export.${table}`),
        defaultName: `${project?.name ?? "production"} ${table} ${stamp}`,
        extension: "csv",
      });
      if (!dest) return;
      await api.exportProduction(dest, table, period.from, period.to, utcOffsetMin(period.from));
      ui.toast("success", t("production.export.done"), dest);
    } catch (e) {
      ui.toastError(e);
    }
  };

  const nothing = report.runs.length === 0 && report.faults.length === 0 && !report.pluginCommands?.length;
  return (
    <div className="prod">
      <div className="prod-bar">
        <select className="select" value={period.kind} aria-label={t("production.period")} onChange={(e) => setKind(e.target.value as PeriodKind)}>
          {kinds.map((k) => (
            <option key={k} value={k}>
              {t(PERIOD_KEYS[k])}
            </option>
          ))}
        </select>
        <span className="prod-range">
          {period.kind === "shift" && period.shift ? `${t("production.shiftN", { n: period.shift })} · ` : ""}
          {periodText(period)}
        </span>
        <span className="prod-spacer" />
        <button type="button" className="btn ghost icon" aria-label={t("production.setup.open")} title={t("production.setup.open")} onClick={() => setSettingUp(true)}>
          <IconSettings size={16} />
        </button>
      </div>

      <Totals total={report.total} counting={setup.countVar !== null} onSetUp={() => setSettingUp(true)} />

      {nothing ? (
        <p className="prod-empty muted">{t("production.empty")}</p>
      ) : (
        <>
          {report.products.some((p) => p.product !== null) && <Products products={report.products} />}
          <Section
            title={t("production.runs", { n: report.total.runs })}
            action={report.runs.length > 0 ? () => void exportTable("runs") : undefined}
          >
            {report.runs.length === 0 ? <p className="muted">{t("production.runs.none")}</p> : <Runs runs={report.runs} period={period} now={now} />}
          </Section>
          {report.quality.parts > 0 && (
            <Section title={t("production.quality", { n: report.quality.parts })} action={() => void exportTable("parts")}>
              <Quality quality={report.quality} parts={report.parts} period={period} />
            </Section>
          )}
          <Section
            title={t("production.faults", { n: report.total.faults })}
            action={report.faults.length > 0 ? () => void exportTable("faults") : undefined}
          >
            {report.faults.length === 0 ? (
              <p className="muted">{t("production.faults.none")}</p>
            ) : (
              <Faults faults={report.faults} report={report} period={period} now={now} />
            )}
          </Section>
          {report.pluginCommands && report.pluginCommands.length > 0 && (
            <Section title={t("production.plugins", { n: report.pluginCommands.length })}>
              <PluginCommands commands={report.pluginCommands} period={period} />
            </Section>
          )}
          {report.truncated && <p className="prod-hint">{t("production.truncated")}</p>}
          <Section title={t("production.find.title")}>
            <FindCode period={period} />
          </Section>
        </>
      )}
      <ProductionSetupDialog open={settingUp} setup={setup} onClose={() => setSettingUp(false)} />
    </div>
  );
}

function Totals({ total, counting, onSetUp }: { total: ProductionTotal; counting: boolean; onSetUp(): void }) {
  const t = useT();
  return (
    <div className="prod-tiles">
      <div className="prod-tile">
        <div className="prod-tile-label">{t("production.total.count")}</div>
        <div className="prod-tile-value">{countText(total.count)}</div>
        {!counting && (
          <button type="button" className="ui-link prod-tile-note" onClick={onSetUp}>
            {t("production.total.noCount")}
          </button>
        )}
      </div>
      <div className="prod-tile">
        <div className="prod-tile-label">{t("production.total.runTime")}</div>
        <div className="prod-tile-value">{duration(total.runMs)}</div>
        <div className="prod-tile-note">{t(total.runs === 1 ? "production.total.runs.one" : "production.total.runs", { n: total.runs })}</div>
      </div>
      <div className={`prod-tile${total.faults > 0 ? " bad" : ""}`}>
        <div className="prod-tile-label">{t("production.total.faults")}</div>
        <div className="prod-tile-value">{total.faults}</div>
        {total.faults > 0 && <div className="prod-tile-note">{t("production.total.down", { time: duration(total.faultMs) })}</div>}
      </div>
    </div>
  );
}

function Section({ title, action, children }: { title: string; action?: () => void; children: React.ReactNode }) {
  const t = useT();
  return (
    <section className="prod-section">
      <div className="prod-section-head">
        <h3 className="prod-heading">{title}</h3>
        {action && (
          <button type="button" className="btn ghost sm" onClick={action}>
            <IconDownload size={14} /> {t("production.export")}
          </button>
        )}
      </div>
      {children}
    </section>
  );
}

function productName(name: string, t: (key: string) => string): string {
  return name || t("production.product.none");
}

function Products({ products }: { products: ProductionTotal[] }) {
  const t = useT();
  return (
    <section className="prod-section">
      <h3 className="prod-heading">{t("production.products")}</h3>
      <div className="prod-scroll">
        <table className="prod-table">
          <thead>
            <tr>
              <th>{t("production.col.product")}</th>
              <th className="num">{t("production.col.count")}</th>
              <th className="num">{t("production.col.runTime")}</th>
              <th className="num">{t("production.col.runs")}</th>
              <th className="num">{t("production.col.faults")}</th>
            </tr>
          </thead>
          <tbody>
            {products.map((p) => (
              <tr key={p.product ?? ""}>
                <td>{productName(p.name, t)}</td>
                <td className="num">{countText(p.count)}</td>
                <td className="num">{duration(p.runMs)}</td>
                <td className="num">{p.runs}</td>
                <td className="num">{p.faults}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </section>
  );
}

function Runs({ runs, period, now }: { runs: ProductionRun[]; period: Period; now: number }) {
  const t = useT();
  return (
    <div className="prod-scroll">
      <table className="prod-table">
        <thead>
          <tr>
            <th>{t("production.col.started")}</th>
            <th>{t("production.col.product")}</th>
            <th className="num">{t("production.col.count")}</th>
            {runs.some((r) => r.parts > 0) && <th className="num">{t("production.col.failed")}</th>}
            {runs.some((r) => r.practice) && <th title={t("production.practice.col.hint")}>{t("production.col.practice")}</th>}
            <th className="num">{t("production.col.runTime")}</th>
            <th>{t("production.col.ended")}</th>
            <th>{t("production.col.door")}</th>
          </tr>
        </thead>
        <tbody>
          {runs.map((run) => {
            const count = runCount(run);
            const ended = run.endedBy ? t("production.end.by", { end: t(endKey(run.end)), door: t(doorKey(run.endedBy)) }) : t(endKey(run.end));
            return (
              <tr key={run.id}>
                <td className="mono">{when(run.startedAt, period, false)}</td>
                <td>{productName(run.name, t)}</td>
                <td className="num">
                  {count.text}
                  {count.whole && <span className="muted"> {t("production.count.of", { whole: count.whole })}</span>}
                </td>
                {runs.some((r) => r.parts > 0) && (
                  <td className="num">
                    {run.parts > 0 ? (
                      <>
                        {run.failed}
                        <span className="muted"> / {run.parts}</span>
                      </>
                    ) : (
                      "—"
                    )}
                  </td>
                )}
                {runs.some((r) => r.practice) && (
                  <td>
                    {run.practice ? (
                      <span
                        className={
                          run.practice.missed > 0
                            ? "prod-end bad"
                            : (run.practice.offsetMm ?? 0) >= PRACTICE_OFFSET_WARN_MM
                              ? "prod-end warn"
                              : undefined
                        }
                      >
                        {t("production.practice.cell", {
                          taken: run.practice.taken,
                          missed: run.practice.missed,
                          off: offsetText(run.practice.offsetMm),
                        })}
                      </span>
                    ) : (
                      "—"
                    )}
                  </td>
                )}
                <td className="num">{duration(runTime(run, now))}</td>
                <td>
                  <span className={`prod-end ${endTone(run.end)}`} title={run.message ?? undefined}>
                    {ended}
                  </span>
                  {run.message && <div className="prod-message">{run.message}</div>}
                </td>
                <td>{t(doorKey(run.door))}</td>
              </tr>
            );
          })}
        </tbody>
      </table>
    </div>
  );
}

/** What the plugins allowed to control the cell did, newest first. */
function PluginCommands({ commands, period }: { commands: PluginCommand[]; period: Period }) {
  const t = useT();
  return (
    <div className="prod-scroll">
      <table className="prod-table">
        <thead>
          <tr>
            <th>{t("production.col.time")}</th>
            <th>{t("production.col.plugin")}</th>
            <th>{t("production.col.command")}</th>
          </tr>
        </thead>
        <tbody>
          {commands.map((c, i) => (
            <tr key={`${c.at}-${i}`}>
              <td className="mono">{when(c.at, period)}</td>
              <td>{c.name}</td>
              <td>
                <div className="mono">{c.what}</div>
                {c.error && <div className="prod-message bad">{t("production.plugin.refused", { error: c.error })}</div>}
              </td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

function Faults({ faults, report, period, now }: { faults: ProductionFault[]; report: ProductionReport; period: Period; now: number }) {
  const t = useT();
  const devices = useApp((s) => s.devices);
  const programs = useApp((s) => s.programs);
  return (
    <div className="prod-scroll">
      <table className="prod-table">
        <thead>
          <tr>
            <th>{t("production.col.time")}</th>
            <th>{t("production.col.fault")}</th>
            <th>{t("production.col.where")}</th>
            <th className="num">{t("production.col.down")}</th>
          </tr>
        </thead>
        <tbody>
          {faults.map((fault) => {
            const run = report.runs.find((r) => r.id === fault.run);
            const where = [
              fault.device ? (devices[fault.device]?.config.name ?? fault.device) : null,
              fault.program ? (programs[fault.program]?.name ?? fault.program) : null,
              run?.name || null,
            ].filter(Boolean);
            const what = errorText({ code: fault.code as ErrorCode, message: fault.message }, t);
            return (
              <tr key={fault.at}>
                <td className="mono">{when(fault.at, period)}</td>
                <td>
                  <div>{what}</div>
                  {what !== fault.message && <div className="prod-message">{fault.message}</div>}
                </td>
                <td>{where.join(" · ") || "—"}</td>
                <td className="num">
                  {fault.resetAt === null ? (
                    <span className="prod-end bad">{t("production.fault.open")}</span>
                  ) : (
                    duration(Math.max(0, fault.resetAt - fault.at))
                  )}
                  {fault.resetAt === null && <div className="prod-message">{duration(Math.max(0, now - fault.at))}</div>}
                </td>
              </tr>
            );
          })}
        </tbody>
      </table>
    </div>
  );
}
