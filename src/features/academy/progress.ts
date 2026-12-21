import { observeTask } from "../../workspace/tasks";
import { readProgress } from "./course";

export const storage = (key: string) => "dxsp.guide.v1." + key;
export function restore(key: string) {
  try { return readProgress(localStorage.getItem(storage(key))); }
  catch { return readProgress(null); }
}

export function resumeGuide(key: string) {
  observeTask(key, restore(key).step);
}
