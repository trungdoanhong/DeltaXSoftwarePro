import type { ProgramMeta, WorkerState } from "./types";

const ACTIVE: ReadonlySet<WorkerState> = new Set<WorkerState>([
  "validating",
  "running",
  "waitingForDevice",
  "waitingForTimer",
  "waitingForCondition",
  "stopping",
]);

/** Is the worker of a program doing something (so Stop applies, and the text is locked)? */
export function isActive(state: WorkerState | undefined | null): boolean {
  return state != null && ACTIVE.has(state);
}

/** The name the user gave a program; its id when it has none. */
export function programName(meta: Pick<ProgramMeta, "id" | "name">): string {
  return meta.name.trim() || meta.id;
}

/** Run project and the default operator product follow the same ordered list. */
export function startList(programs: ProgramMeta[]): ProgramMeta[] {
  return programs.filter((p) => p.startOrder != null)
    .sort((a, b) => (a.startOrder ?? 0) - (b.startOrder ?? 0));
}
