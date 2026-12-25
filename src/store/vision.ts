// The Vision set-up of the open project (jobs, calibrations, cameras), read once for every
// view. The core says when it changed, whoever changed it; this is the only place that asks.

import { api } from "../api";
import { toApiError } from "../api/errors";
import type { VisionJob, VisionState } from "../api/types";
import { useApp } from "./app";

let asking: Promise<void> | null = null;
let again = false;
/** Goes up with every answer taken over from elsewhere: one asked for before it is older. */
let taken = 0;

const project = () => useApp.getState().project?.path ?? null;

/** Read the set-up again: one request at a time, and once more when asked meanwhile. */
export function refreshVision(): Promise<void> {
  if (asking) again = true;
  else
    asking = ask().finally(() => {
      asking = null;
    });
  return asking;
}

async function ask() {
  do {
    again = false;
    const [path, before] = [project(), taken];
    const answer = await api.visionState().then(
      (vision) => ({ vision, visionError: null }),
      (e: unknown) => ({ visionError: toApiError(e) }),
    );
    if (project() === path && taken === before) useApp.setState(answer);
    else again = true;
  } while (again);
}

/** Take over a set-up the core answered with. */
export function takeVision(vision: VisionState) {
  taken++;
  useApp.setState({ vision, visionError: null });
}

/** Take over a job the core answered with, or put a changed set-up in place of the one here. */
export function patchVision(change: (vision: VisionState) => VisionState) {
  const { vision } = useApp.getState();
  if (vision) takeVision(change(vision));
}

/** `jobs` with `job` in its place, or added. */
export function withJob(jobs: VisionJob[], job: VisionJob): VisionJob[] {
  return jobs.some((j) => j.id === job.id) ? jobs.map((j) => (j.id === job.id ? job : j)) : [...jobs, job];
}
