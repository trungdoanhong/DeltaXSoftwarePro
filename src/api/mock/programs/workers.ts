// Shared by the device and program slices. STOP signals every active runner
// synchronously, without loading the program editor or seeding example programs.
import type { DeviceId, ProgramId, WorkerInfo } from "../../types";
import { db, emit } from "../state";
import type { ToyRunner } from "./runner";

export interface Run {
  runner: ToyRunner;
  done: Promise<void>;
  /** Why Stop was asked: the operator, or a cell fault raised elsewhere. */
  stopReason: "operator" | "fault" | null;
  /** The devices it commanded: what still runs of them stops when it ends early, as in the core. */
  commanded: Set<DeviceId>;
}

export const runs = new Map<ProgramId, Run>();

export function publishWorker(worker: WorkerInfo): WorkerInfo {
  db.workers.set(worker.program, worker);
  emit({ kind: "worker", worker });
  return worker;
}

export function patchWorker(id: ProgramId, patch: Partial<WorkerInfo>): WorkerInfo {
  const current = db.workers.get(id) ?? idleWorker(id);
  return publishWorker({ ...current, ...patch });
}

function idleWorker(id: ProgramId): WorkerInfo {
  return { program: id, state: "idle", line: null, revision: null, startedAt: null, finishedAt: null, error: null };
}

export async function stop(id: ProgramId, reason: "operator" | "fault"): Promise<WorkerInfo> {
  const run = runs.get(id);
  if (!run) return db.workers.get(id) ?? idleWorker(id);
  run.stopReason ??= reason;
  patchWorker(id, { state: "stopping" });
  run.runner.stop();
  await run.done;
  return db.workers.get(id) ?? idleWorker(id);
}

export async function stopAllPrograms() {
  const reason = db.cell.mode === "faulted" ? "fault" : "operator";
  await Promise.all([...runs.keys()].map((id) => stop(id, reason)));
}
