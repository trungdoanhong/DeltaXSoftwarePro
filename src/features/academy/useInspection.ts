import { useEffect, useState } from "react";
import { api } from "../../api";
import { taskReporter } from "../../workspace/tasks";
import { inspectTray } from "./inspection";
import type { batchState } from "./course";

// Read the final simulated world once per run and tray, including on return from Operator.
// A delayed answer must never mark a replacement run or another attempt.
export function useInspection(batch: ReturnType<typeof batchState>, enabled: boolean) {
  const [detail, setDetail] = useState<{ key: string; cells?: string[] }>();
  const [revision, refresh] = useState(0);
  const key = enabled && batch.countsOK ? batch.key : undefined;
  useEffect(() => {
    const tray = batch.tray;
    if (!key || !tray) return;
    const report = taskReporter();
    let closed = false;
    api.practiceWorld().then(world => {
      if (closed) return;
      const { cells, passed } = inspectTray(world, tray);
      setDetail({ key, cells });
      report(passed ? "inspected" : "rejected", key);
    }).catch(() => {
      if (!closed) setDetail({ key });
    });
    return () => { closed = true; };
  }, [key, revision]);
  return { cells: key && detail?.key === key ? detail.cells : undefined,
    failed: !!key && detail?.key === key && !detail.cells,
    retry: () => refresh(n => n + 1) };
}
