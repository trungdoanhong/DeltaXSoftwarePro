// What the Program panel does to programs: run, stop, create, rename, delete, import. Used
// by the panel's buttons and by the command palette, so both behave the same.
// OWNER: ui-program.
import { runKey, taskReporter, useTask } from "../../workspace/tasks";
import { api } from "../../api";
import type { DeviceId, ProgramId, ProgramMeta, WorkerInfo } from "../../api/types";
import { t } from "../../i18n";
import { applyEvents, useApp } from "../../store/app";
import { ui, useUi } from "../../store/ui";
import { registerAction } from "../../workspace/actions";
import { hasErrors } from "./docSession";
import { exampleSource, EXAMPLES, type ExampleId, type ExampleRobot } from "./examples";
import { isActive, runBlock, type GateDevice, type GateInput, type RunBlock } from "./runGate";
import { holdSession, peekSession, releaseSession, sessionFor } from "./sessions";

/** A program's name as the user typed it (its id only when the core has no name for it). */
export function programName(meta: Pick<ProgramMeta, "id" | "name">): string {
  return meta.name.trim() || meta.id;
}

/** Take a meta the core returned without waiting for its event (never going back in time). */
function adopt(meta: ProgramMeta) {
  const known = useApp.getState().programs[meta.id];
  if (known && known.revision > meta.revision) return;
  applyEvents([{ kind: "program", program: meta }]);
}

function adoptWorker(worker: WorkerInfo) {
  applyEvents([{ kind: "worker", worker }]);
}

export function gateDevices(): GateDevice[] {
  const { devices, deviceOrder } = useApp.getState();
  return deviceOrder
    .map((id) => devices[id])
    .filter(Boolean)
    .map((device) => ({ id: device.config.id, name: device.config.name, connected: device.connection === "connected", config: device.config }));
}

/** Everything the run gate looks at, read from the stores right now. */
export function gateInput(id: ProgramId): GateInput | null {
  const app = useApp.getState();
  const meta = app.programs[id];
  const session = peekSession(id);
  if (!meta || !session) return null;
  const snapshot = session.getSnapshot();
  return {
    status: snapshot.status,
    source: snapshot.source,
    diagnostics: snapshot.diagnostics,
    workerState: app.workers[id]?.state,
    cellMode: app.cell.mode,
    defaultDevice: meta.defaultDevice,
    activeDevice: useUi.getState().activeDevice,
    devices: gateDevices(),
    checkedOn: meta.checkedOn,
  };
}

/** The sentence shown for a reason Run is not possible. */
export function blockText(block: RunBlock): string {
  switch (block.reason) {
    case "errors":
      return t(block.count === 1 ? "program.blocked.error" : "program.blocked.errors", { n: block.count, line: block.line });
    case "deviceMissing":
    case "deviceOffline":
    case "notChecked":
      return t(`program.blocked.${block.reason}`, { device: block.device });
    default:
      return t(`program.blocked.${block.reason}`);
  }
}

export interface RunRequest {
  /** Start at this line (1-based) instead of the first. */
  fromLine?: number;
}

/** Save, check and start a program. Resolves true when it started. */
export async function runProgram(id: ProgramId, request: RunRequest = {}): Promise<boolean> {
  const session = sessionFor(id);
  const stored = await session.flush();
  if (!stored) {
    const snapshot = session.getSnapshot();
    if (snapshot.status === "conflict") ui.toast("warning", t("program.blocked.conflict"));
    else if (snapshot.error) ui.toastError(snapshot.error);
    else ui.toast("warning", t("program.blocked.loading"));
    return false;
  }
  try {
    const diagnostics = await session.validateNow();
    if (hasErrors(diagnostics)) {
      const input = gateInput(id);
      const block = input ? runBlock({ ...input, diagnostics }) : null;
      ui.toast("warning", block ? blockText(block) : t("program.blocked.errors", { n: 1, line: 1 }));
      return false;
    }
  } catch (e) {
    ui.toastError(e);
    return false;
  }
  const input = gateInput(id);
  if (!input) return false;
  const block = runBlock(input);
  if (block) {
    if (block.reason !== "running") ui.toast("warning", blockText(block));
    return false;
  }
  try {
    const defaultDevice: DeviceId | undefined = input.defaultDevice ? undefined : (input.activeDevice ?? undefined);
    const record = taskReporter();
    const trial = useTask.getState().observer?.trial;
    const reviewed = !request.fromLine && trial?.program === id && trial.source === session.getSnapshot().source;
    const worker = await api.runProgram(id, { defaultDevice, fromLine: request.fromLine });
    adoptWorker(worker);
    record("runProof", reviewed ? runKey(worker) : "");
    return true;
  } catch (e) {
    ui.toastError(e);
    return false;
  }
}

export async function stopProgram(id: ProgramId): Promise<void> {
  try {
    await api.finishProgram(id);
  } catch (e) {
    ui.toastError(e);
  }
}

/** A name nobody uses yet: "Program 1", "Program 2", … (or "base", "base 2", …). */
export function freeName(base: string | null, taken: readonly string[]): string {
  const used = new Set(taken.map((name) => name.toLowerCase()));
  if (base !== null) {
    if (!used.has(base.toLowerCase())) return base;
    for (let n = 2; ; n++) if (!used.has(`${base} ${n}`.toLowerCase())) return `${base} ${n}`;
  }
  const word = t("program.defaultName");
  for (let n = 1; ; n++) if (!used.has(`${word} ${n}`.toLowerCase())) return `${word} ${n}`;
}

function takenNames(): string[] {
  return Object.values(useApp.getState().programs).map(programName);
}

/** The robot examples are written for (the active device, when it is a robot). */
function exampleRobot(): ExampleRobot | null {
  const app = useApp.getState();
  const active = useUi.getState().activeDevice;
  const device = active ? app.devices[active] : undefined;
  if (!device || device.config.kind !== "robot") return null;
  const profile = app.profiles.find((p) => p.id === device.config.profile);
  return {
    workspace: device.config.options.workspace ?? profile?.workspace ?? null,
    tools: profile?.tools ?? [],
    id: device.config.id,
  };
}

export function exampleText(id: ExampleId): string {
  return exampleSource(id, t, exampleRobot());
}

/** Create a program (empty, or from an example) and open it. */
export async function newProgram(example?: ExampleId): Promise<ProgramMeta | null> {
  try {
    const spec = example ? EXAMPLES.find((e) => e.id === example) : undefined;
    const name = freeName(spec ? t(spec.nameKey) : null, takenNames());
    const meta = await api.createProgram(name, example ? exampleText(example) : "");
    adopt(meta);
    ui.setActiveProgram(meta.id);
    return meta;
  } catch (e) {
    ui.toastError(e);
    return null;
  }
}

/**
 * Create a program from text another panel wrote for the active robot (Vision's pick
 * program), and open it. `write` gets the robot examples are written for.
 */
export async function newProgramWith(
  baseName: string,
  write: (robot: ExampleRobot | null) => string,
): Promise<ProgramMeta | null> {
  try {
    const meta = await api.createProgram(freeName(baseName, takenNames()), write(exampleRobot()));
    adopt(meta);
    ui.setActiveProgram(meta.id);
    return meta;
  } catch (e) {
    ui.toastError(e);
    return null;
  }
}

/**
 * Rename a program. The core makes the id from the name, so the program can come back
 * under another id: the open tab, the editor and its unsaved text follow it there.
 * Resolves with the id the program has afterwards, or null when it was not renamed.
 */
export async function renameProgram(id: ProgramId, name: string): Promise<ProgramId | null> {
  const clean = name.trim().replace(/\s+/g, " ");
  const app = useApp.getState();
  const meta = app.programs[id];
  if (!meta) return null;
  if (!clean || clean === programName(meta)) return id;
  if (isActive(app.workers[id]?.state)) {
    ui.toast("info", t("program.rename.running"));
    return null;
  }
  const wanted = clean.toLowerCase();
  if (Object.values(app.programs).some((other) => other.id !== id && programName(other).toLowerCase() === wanted)) {
    ui.toast("warning", t("program.rename.taken", { name: clean }));
    return null;
  }
  const wasOpen = useUi.getState().activeProgram === id;
  holdSession(id);
  let renamed: ProgramMeta;
  try {
    await peekSession(id)?.flush();
    renamed = await api.renameProgram(id, clean);
  } catch (e) {
    releaseSession(id);
    ui.toastError(e);
    return null;
  }
  // Move the session first, so the editor of the new id finds it when it renders.
  releaseSession(id, renamed.id);
  if (renamed.id === id) {
    adopt(renamed);
    return id;
  }
  applyEvents([
    { kind: "program", program: renamed },
    { kind: "programRemoved", id },
  ]);
  if (wasOpen || useUi.getState().activeProgram === id) ui.setActiveProgram(renamed.id);
  return renamed.id;
}

export async function deleteProgram(id: ProgramId): Promise<void> {
  try {
    await api.deleteProgram(id);
    applyEvents([{ kind: "programRemoved", id }]);
  } catch (e) {
    ui.toastError(e);
  }
}

export async function setProgramDevice(id: ProgramId, device: DeviceId | null): Promise<void> {
  try {
    adopt(await api.setProgramDevice(id, device));
  } catch (e) {
    ui.toastError(e);
  }
}

/** Someone says that the program was checked on the machine, or takes that back. */
export async function setProgramChecked(id: ProgramId, checked: boolean, device: DeviceId | null): Promise<void> {
  try {
    await peekSession(id)?.flush();
    const { meta } = await api.getProgram(id);
    adopt(await api.setProgramCheck(id, checked, device, meta.revision));
  } catch (e) {
    ui.toastError(e);
  }
}

/** Let the user pick script files and copy them into the project. */
export async function importPrograms(): Promise<void> {
  let paths: string[];
  try {
    paths = await api.pickFiles({ extensions: ["gscript", "gcode", "nc", "dtgc", "txt"], multiple: true });
  } catch (e) {
    ui.toastError(e);
    return;
  }
  let last: ProgramMeta | null = null;
  let failed = 0;
  for (const path of paths) {
    try {
      last = await api.importProgram(path);
      adopt(last);
    } catch (e) {
      failed++;
      ui.toastError(e);
    }
  }
  if (last) ui.setActiveProgram(last.id);
  const imported = paths.length - failed;
  if (imported > 0) ui.toast("success", t(imported === 1 ? "program.imported.one" : "program.imported.many", { n: imported }));
}

// ── command palette ──

function activeProgram(): ProgramId | null {
  const id = useUi.getState().activeProgram;
  return id && useApp.getState().programs[id] ? id : null;
}

function activeIsRunning(): boolean {
  const id = activeProgram();
  return id !== null && isActive(useApp.getState().workers[id]?.state);
}

registerAction({
  id: "program.run",
  titleKey: "program.action.run",
  groupKey: "palette.group.program",
  keywords: ["run", "start", "play", "execute", "chạy", "bắt đầu"],
  shortcut: "F5",
  when: () => activeProgram() !== null && !activeIsRunning(),
  run: async () => {
    const id = activeProgram();
    if (id) await runProgram(id);
  },
});

registerAction({
  id: "program.stop",
  titleKey: "program.action.stop",
  groupKey: "palette.group.program",
  keywords: ["stop", "halt", "cancel", "dừng"],
  shortcut: "Shift+F5",
  when: activeIsRunning,
  run: async () => {
    const id = activeProgram();
    if (id) await stopProgram(id);
  },
});

registerAction({
  id: "program.new",
  titleKey: "program.action.new",
  groupKey: "palette.group.program",
  keywords: ["new", "create", "program", "script", "gscript", "mới", "tạo"],
  run: async () => {
    await newProgram();
  },
});
