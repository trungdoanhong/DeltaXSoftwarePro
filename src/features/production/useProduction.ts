// The production report of a period, kept fresh: asked again when the journal changes, when
// another project opens and, while the cell runs, every few seconds (the running time and
// the count move without an event).
// OWNER: ui-production.
import { useCallback, useEffect, useRef, useState } from "react";
import { api } from "../../api";
import type { ProductionReport, ProductionSetup } from "../../api/types";
import { onCoreEvent } from "../../store/events";
import { periodKinds, periodRange, type Period, type PeriodKind } from "./model";

const REFRESH_RUNNING_MS = 3_000;
/** Without a run, only the clock moves the period on (a new shift, a new day). */
const REFRESH_IDLE_MS = 30_000;

export interface Production {
  setup: ProductionSetup | null;
  /** The period asked for, as it stands now (`shift` becomes `today` without shifts). */
  period: Period | null;
  report: ProductionReport | null;
  /** The last request failed (the report shown is the one before). */
  failed: boolean;
  reload(): void;
}

export function useProduction(kind: PeriodKind): Production {
  const [state, setState] = useState<Omit<Production, "reload">>({ setup: null, period: null, report: null, failed: false });
  const wanted = useRef(kind);
  wanted.current = kind;
  const serial = useRef(0);

  const reload = useCallback(() => {
    const ticket = ++serial.current;
    void (async () => {
      try {
        const setup = await api.productionSetup();
        const now = Date.now();
        const offered = periodKinds(setup.shifts);
        const period = periodRange(offered.includes(wanted.current) ? wanted.current : "today", setup.shifts, now);
        const report = await api.productionReport(period.from, period.to);
        // A newer request (another period, another project) answers instead.
        if (ticket === serial.current) setState({ setup, period, report, failed: false });
      } catch {
        if (ticket === serial.current) setState((s) => ({ ...s, failed: true }));
      }
    })();
  }, []);

  useEffect(() => {
    reload();
  }, [kind, reload]);

  useEffect(() => {
    const off = [onCoreEvent("production", reload), onCoreEvent("project", reload)];
    return () => off.forEach((stop) => stop());
  }, [reload]);

  const running = state.report?.runs.some((r) => r.endedAt === null) ?? false;
  useEffect(() => {
    const timer = setInterval(reload, running ? REFRESH_RUNNING_MS : REFRESH_IDLE_MS);
    return () => clearInterval(timer);
  }, [running, reload]);

  return { ...state, reload };
}
