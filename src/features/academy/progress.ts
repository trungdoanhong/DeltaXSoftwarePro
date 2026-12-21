import { observeTask, taskReporter } from "../../workspace/tasks";
import { readProgress } from "./course";
import { lessons } from "./curriculum";

export const storage = (key: string) => "dxsp.guide.v1." + key;
export type Mode = "guided" | "solo";
interface Result { mistakes: number; attempts: number; best: number; independent: boolean }
export interface Progress {
  step: number;
  done: number[];
  mode: Mode;
  examPassed: boolean;
  results: Record<number, Result>;
}
const natural = (n: unknown) => typeof n === "number" && Number.isSafeInteger(n) && n >= 0 ? n : 0;

export function decode(raw: string | null, ids: readonly number[] = lessons): Progress {
  const data = readProgress(raw, ids);
  const results: Progress["results"] = {};
  try {
    const saved = JSON.parse(raw || "{}");
    for (const id of ids) {
      const record = saved?.results?.[id];
      if (record) results[id] = {
        mistakes: natural(record.mistakes), attempts: natural(record.attempts),
        best: Math.min(100, natural(record.best)), independent: data.done.includes(id) && record.independent === true,
      };
    }
    return { ...data, results, examPassed: saved?.examPassed === true, mode: saved?.mode === "solo" ? "solo" : "guided" };
  } catch { return { ...data, results, examPassed: false, mode: "guided" }; }
}

export function grade(state: Progress, id: number, mode: Mode, errors: number): Progress {
  const previous = state.results[id];
  const best = Math.max(previous?.best ?? 0, Math.max(50, 100 - errors * 10));
  const result = { best, attempts: (previous?.attempts ?? 0) + 1,
    mistakes: (previous?.mistakes ?? 0) + errors, independent: mode === "solo" || !!previous?.independent };
  return { ...state, mode, step: id, done: [...new Set([...state.done, id])], results: { ...state.results, [id]: result } };
}

const memory = new Map<string, Progress>();
export function restore(key: string, ids: readonly number[] = lessons) {
  if (memory.has(key)) return memory.get(key)!;
  try { return decode(localStorage.getItem(storage(key)), ids); }
  catch { return decode(null); }
}
export function save(key: string, progress: Progress) {
  memory.set(key, progress);
  try { localStorage.setItem(storage(key), JSON.stringify(progress)); }
  catch { /* Keep this window's results when storage is restricted. */ }
}

export function resumeGuide(key: string, step?: number, mode?: Mode) {
  const prior = restore(key);
  const next = { ...prior, step: step ?? prior.step, mode: mode ?? prior.mode };
  save(key, next);
  observeTask(key, next.step, next.mode === "solo" ? { solo: "yes" } : {});
  if (next.mode === "solo" && prior.done.includes(next.step)) taskReporter()("retry");
}
