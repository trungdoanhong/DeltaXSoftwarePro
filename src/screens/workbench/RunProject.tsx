// "Run project": one click starts the programs of the project's start list, in their order,
// each on its own device. The arrow next to it chooses those programs. Nothing starts by
// itself when a project opens: the operator presses the button.
// OWNER: ui-workspace.
import { useEffect, useMemo, useRef, useState } from "react";
import {
  IconArrowDown,
  IconArrowUp,
  IconChevronDown,
  IconPlayerPlayFilled,
  IconPlayerStopFilled,
} from "@tabler/icons-react";
import { api } from "../../api";
import { toApiError } from "../../api/errors";
import type { ApiError, DeviceId, ProgramId, ProgramMeta, WorkerState } from "../../api/types";
import { Dialog } from "../../features/ui/Dialog";
import { useT } from "../../i18n";
import { useApp, useDevices } from "../../store/app";
import { ui } from "../../store/ui";

const ACTIVE: WorkerState[] = [
  "validating",
  "running",
  "waitingForDevice",
  "waitingForTimer",
  "waitingForCondition",
  "stopping",
];

function startList(programs: Record<ProgramId, ProgramMeta>): ProgramMeta[] {
  return Object.values(programs)
    .filter((p) => p.startOrder != null)
    .sort((a, b) => (a.startOrder ?? 0) - (b.startOrder ?? 0));
}

export function RunProjectButton() {
  const t = useT();
  const programs = useApp((s) => s.programs);
  const workers = useApp((s) => s.workers);
  const list = useMemo(() => startList(programs), [programs]);
  const running = list.some((p) => ACTIVE.includes(workers[p.id]?.state ?? "idle"));
  const [busy, setBusy] = useState(false);
  /** The start-list dialog: "run" when Run project opened it with nothing to start yet. */
  const [choosing, setChoosing] = useState<false | "edit" | "run">(false);
  /** When this button last started the list: a program of it that fails after that is told. */
  const startedAt = useRef<number | null>(null);

  // A program that stops on an error right after Run project must not look like a good start:
  // say which one stopped and why, once.
  useEffect(() => {
    const since = startedAt.current;
    if (since === null) return;
    for (const p of list) {
      const w = workers[p.id];
      if (w?.state !== "failed" || (w.finishedAt ?? 0) < since) continue;
      startedAt.current = null;
      const line = w.error?.line ?? w.line;
      const text =
        line !== null ? t("wb.run.failedAt", { name: p.name, line }) : t("wb.run.failed", { name: p.name });
      ui.toast("error", w.error?.message ? `${text} ${w.error.message}` : text, w.error?.code);
      return;
    }
    if (!list.some((p) => ACTIVE.includes(workers[p.id]?.state ?? "idle"))) startedAt.current = null;
  }, [workers, list, t]);

  // Stops only the project's own programs: devices keep their state and other programs keep
  // running. The global STOP (Esc) is still the one that halts everything.
  const stop = async () => {
    const active = list.filter((p) => ACTIVE.includes(workers[p.id]?.state ?? "idle"));
    setBusy(true);
    try {
      const results = await Promise.allSettled(active.map((p) => api.stopProgram(p.id)));
      const failed = results.find((r): r is PromiseRejectedResult => r.status === "rejected");
      if (failed) {
        ui.toastError(failed.reason);
      } else {
        ui.toast(
          "success",
          active.length === 1 ? t("wb.run.stopped.one") : t("wb.run.stopped", { count: active.length }),
        );
      }
    } finally {
      setBusy(false);
    }
  };

  const run = async () => {
    if (list.length === 0) {
      setChoosing("run");
      return;
    }
    await start();
  };

  const start = async () => {
    setBusy(true);
    try {
      startedAt.current = Date.now();
      // No "Started" note: the button turns into Stop project, and a program that fails at
      // once is told by the effect above.
      await api.runProject();
    } catch (e) {
      ui.toastError(e);
    } finally {
      setBusy(false);
    }
  };

  const title =
    list.length === 0
      ? t("wb.run.empty")
      : running
        ? t("wb.run.running")
        : t("wb.run.hint", { names: list.map((p) => p.name).join(" → ") });
  return (
    <div className="wb-run" role="group" aria-label={t("wb.run")}>
      {running ? (
        <button
          type="button"
          className="wb-top-btn wb-run-main is-stop"
          onClick={() => void stop()}
          disabled={busy}
          title={title}
        >
          <IconPlayerStopFilled size={14} aria-hidden />
          <span className="wb-top-label">{t("wb.run.stop")}</span>
        </button>
      ) : (
        <button
          type="button"
          className="wb-top-btn wb-run-main"
          onClick={() => void run()}
          disabled={busy}
          title={title}
        >
          <IconPlayerPlayFilled size={14} aria-hidden />
          <span className="wb-top-label">{t("wb.run")}</span>
          {list.length > 0 && (
            <span className="wb-run-count" aria-label={t(list.length === 1 ? "wb.run.count.one" : "wb.run.count", { count: list.length })}>
              {list.length}
            </span>
          )}
        </button>
      )}
      <button
        type="button"
        className="wb-top-btn wb-run-more"
        onClick={() => setChoosing("edit")}
        aria-label={t("wb.run.choose")}
        title={t("wb.run.choose")}
      >
        <IconChevronDown size={14} />
      </button>
      {choosing && (
        <StartListDialog
          onClose={() => setChoosing(false)}
          onRun={choosing === "run" ? () => void start() : undefined}
        />
      )}
    </div>
  );
}

interface Row {
  id: ProgramId;
  name: string;
  on: boolean;
  device: DeviceId | null;
}

/**
 * Which programs Run project starts, in which order, each on which device. With `onRun` (Run
 * project was pressed with nothing chosen yet) it offers to save and start them at once.
 */
export function StartListDialog({ onClose, onRun }: { onClose(): void; onRun?: () => void }) {
  const t = useT();
  // The operator screen runs its products' programs: this list is only for Run project here.
  const hasProducts = useApp((s) => (s.operator?.products.length ?? 0) > 0);
  const programs = useApp((s) => s.programs);
  const devices = useDevices();
  const [rows, setRows] = useState<Row[]>(() => {
    const listed = startList(programs);
    const rest = Object.values(programs)
      .filter((p) => p.startOrder == null)
      .sort((a, b) => a.name.localeCompare(b.name));
    return [...listed, ...rest].map((p) => ({ id: p.id, name: p.name, on: p.startOrder != null, device: p.defaultDevice }));
  });
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<ApiError | null>(null);

  // Rows stay where they are when ticked (a row that jumps makes the next click land on
  // another one); the arrows set the order.
  const set = (id: ProgramId, change: Partial<Row>) =>
    setRows((all) => all.map((r) => (r.id === id ? { ...r, ...change } : r)));
  const move = (index: number, by: -1 | 1) =>
    setRows((all) => {
      const next = [...all];
      const [row] = next.splice(index, 1);
      next.splice(index + by, 0, row);
      return next;
    });

  const save = async (andRun = false) => {
    setBusy(true);
    setError(null);
    try {
      for (const row of rows) {
        if (row.device !== (programs[row.id]?.defaultDevice ?? null)) {
          await api.setProgramDevice(row.id, row.device);
        }
      }
      await api.setProjectStartList(rows.filter((r) => r.on).map((r) => r.id));
      onClose();
      if (andRun) onRun?.();
    } catch (e) {
      setError(toApiError(e));
    } finally {
      setBusy(false);
    }
  };

  const onCount = rows.filter((r) => r.on).length;
  const order = (index: number) => rows.slice(0, index + 1).filter((r) => r.on).length;
  return (
    <Dialog
      open
      title={t("wb.run.choose.title")}
      onClose={onClose}
      busy={busy}
      width={560}
      footer={
        <>
          <span className="ws-foot-note">{t("wb.run.choose.count", { count: onCount })}</span>
          <button type="button" className="btn" onClick={onClose} disabled={busy}>
            {t("common.cancel")}
          </button>
          <button type="button" className={onRun ? "btn" : "btn primary"} onClick={() => void save()} disabled={busy}>
            {t("common.save")}
          </button>
          {onRun && (
            <button type="button" className="btn primary" onClick={() => void save(true)} disabled={busy || onCount === 0}>
              {t("wb.run.choose.saveRun")}
            </button>
          )}
        </>
      }
    >
      <p>{t("wb.run.choose.intro")}</p>
      {hasProducts && <p className="ws-hint">{t("wb.run.choose.products")}</p>}
      {rows.length === 0 ? (
        <p className="ws-hint">{t("wb.run.choose.none")}</p>
      ) : (
        <ol className="wb-startlist">
          {rows.map((row, index) => (
            <li key={row.id} className={row.on ? "is-on" : undefined}>
              <label className="ws-check wb-startlist-name">
                <input type="checkbox" checked={row.on} onChange={(e) => set(row.id, { on: e.target.checked })} />
                <span>
                  {row.on && <span className="wb-startlist-order">{order(index)}.</span>} {row.name}
                </span>
              </label>
              <select
                className="select"
                value={row.device ?? ""}
                aria-label={t("wb.run.choose.device", { name: row.name })}
                onChange={(e) => set(row.id, { device: e.target.value || null })}
              >
                <option value="">{t("program.device.activeNone")}</option>
                {devices.map((d) => (
                  <option key={d.config.id} value={d.config.id}>
                    {d.connection === "connected" ? d.config.name : t("program.device.offline", { name: d.config.name })}
                  </option>
                ))}
                {row.device && !devices.some((d) => d.config.id === row.device) && (
                  <option value={row.device}>{t("program.device.removed", { name: row.device })}</option>
                )}
              </select>
              <span className="wb-startlist-move">
                <button
                  type="button"
                  className="ws-icon-btn"
                  disabled={index === 0}
                  onClick={() => move(index, -1)}
                  aria-label={t("wb.run.choose.up", { name: row.name })}
                >
                  <IconArrowUp size={14} />
                </button>
                <button
                  type="button"
                  className="ws-icon-btn"
                  disabled={index === rows.length - 1}
                  onClick={() => move(index, 1)}
                  aria-label={t("wb.run.choose.down", { name: row.name })}
                >
                  <IconArrowDown size={14} />
                </button>
              </span>
            </li>
          ))}
        </ol>
      )}
      <p className="ws-hint">{t("wb.run.choose.deviceHint")}</p>
      {error && <p className="ws-field-error">{error.message}</p>}
    </Dialog>
  );
}
