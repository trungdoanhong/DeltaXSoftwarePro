import { IconCheck } from "@tabler/icons-react";
import type { ReactNode } from "react";

/** Read-only feedback from a task's own state, not a second list of checkboxes. */
export function TaskSteps({ labels, done }: { labels: ReactNode[]; done: readonly boolean[] }) {
  const next = done.indexOf(false);
  return <ol className="ui-task-steps">
    {labels.map((label, i) => <li key={i} data-done={done[i]} aria-current={next === i ? "step" : undefined}>
      <span>{done[i] ? <IconCheck size={14} aria-label="✓"/> : i + 1}</span>
      <div>{label}</div>
    </li>)}
  </ol>;
}
