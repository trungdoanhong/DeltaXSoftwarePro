// Mock backend slice: GScript validation/reference, programs, workers, variables.
// OWNER: ui-program.
//
// In-memory programs (seeded with two examples) with revisions and `conflict`, a light
// checker, a realistic reference list and a toy runner that walks a program with delays,
// reports the running line, writes variables and sends device lines through the devices
// slice. Helpers live in ./programs/.
import { realDevices, textCheck, unchecked } from "../programCheck";
import { isPlace, pointMoved } from "./programs/checks";
import { hasCode } from "../errors";
import type {
  DeviceId,
  DeviceInfo,
  Diagnostic,
  OutputLevel,
  ProgramDoc,
  ProgramId,
  ProgramMeta,
  VarEntry,
  VarValue,
  WorkerInfo,
  WorkerState,
} from "../types";
import { devicesMock, executeLine } from "./devices";
import { roleJob, selectProductBy } from "./operatorProducts";
import { startList } from "./programs/startList";
import { noteRunStarted } from "./production";
import { validateGScript } from "./programs/checker";
import { motionTrace } from "./programs/motionTrace";
import { mockDryRun } from "./programs/dryRun";
import { ScriptError } from "./programs/expr";
import { referenceItems } from "./programs/reference";
import { ToyRunner, type RunOutcome } from "./programs/runner";
import { patchWorker, publishWorker, runs, stop, stopAllPrograms, type Run } from "./programs/workers";
import { SEED_PROGRAMS, SEED_VARS } from "./programs/seed";
import { db, delay, emit, fail, now, type ProgramsApi } from "./state";
import { feed } from "./vision/feeder";
import { checkFeederCamera, mockDetect } from "./vision";

/** Pause before each statement so the running line is visible in the editor. */
const STEP_DELAY_MS = 70;
/** What a device line takes when the devices slice cannot run it yet. */
const FALLBACK_COMMAND_MS = 350;
const EXTENSIONS = /\.(gscript|gcode|nc|dtgc|txt)$/i;
const VAR_NAME = /^[A-Za-z_][A-Za-z0-9_]*(\.[A-Za-z0-9_]+)*$/;

// ───────────────────────────── programs ─────────────────────────────

/** The name as the user typed it, without stray spaces. */
function cleanName(typed: string): string {
  const name = typed.trim().replace(/\s+/g, " ");
  if (!name) fail("invalidArgument", "the program needs a name");
  return name;
}

/** `Gắp thả #2` → `gap-tha-2`: the file-safe slug an id and a file name are made from. */
function slugOf(name: string): string {
  return (
    name
      .normalize("NFD")
      .replace(/[\u0300-\u036f]/g, "")
      .replace(/[đĐ]/g, "d")
      .toLowerCase()
      .replace(/[^a-z0-9]+/g, "-")
      .replace(/^-+|-+$/g, "") || "program"
  );
}

function nameTaken(name: string, except?: ProgramId): boolean {
  const wanted = name.toLowerCase();
  return [...db.programs.values()].some((p) => p.meta.id !== except && p.meta.name.toLowerCase() === wanted);
}

/** A free id for a name. `own` is the id the program has now: it stays free for it. */
function idFor(name: string, own?: ProgramId): ProgramId {
  const slug = slugOf(name);
  let id = slug;
  for (let n = 2; id !== own && db.programs.has(id); n++) id = `${slug}-${n}`;
  return id;
}

function needProgram(id: ProgramId): ProgramDoc {
  return db.programs.get(id) ?? fail("notFound", `there is no program "${id}"`);
}

function store(doc: ProgramDoc): ProgramMeta {
  db.programs.set(doc.meta.id, doc);
  emit({ kind: "program", program: doc.meta });
  return doc.meta;
}

function create(typed: string, source: string, extension = ".gscript"): ProgramMeta {
  const name = cleanName(typed);
  if (nameTaken(name)) fail("invalidArgument", `a program named "${name}" already exists`);
  const id = idFor(name);
  return store({
    meta: { id, name, file: id + extension, defaultDevice: null, revision: 1, updatedAt: now() },
    source,
  });
}

function seed() {
  if (db.programs.size === 0) for (const p of SEED_PROGRAMS) create(p.name, p.source);
  if (db.vars.size === 0) {
    for (const v of SEED_VARS) db.vars.set(v.name, { ...v, updatedAt: now() });
  }
}

// ───────────────────────────── variables ─────────────────────────────

let changedVars = new Set<string>();
let varTimer: ReturnType<typeof setTimeout> | null = null;

/** Announce variable changes at most every 40 ms: a running loop writes many per tick. */
function announceVar(name: string) {
  changedVars.add(name);
  if (varTimer) return;
  varTimer = setTimeout(() => {
    varTimer = null;
    const names = changedVars;
    changedVars = new Set();
    const changed = [...names].map((n) => db.vars.get(n)).filter((v): v is VarEntry => v !== undefined);
    if (changed.length) emit({ kind: "vars", changed, removed: [] });
  }, 40);
}

/** A point has one value: a coordinate written alone is written into it. */
function writeVar(typed: string, given: VarValue, given2?: boolean, writer: ProgramId | null = null, robot: DeviceId | null = null) {
  let [name, value, persistent] = [typed, given, given2];
  const dot = typed.lastIndexOf(".");
  const parent = dot > 0 ? db.vars.get(typed.slice(0, dot)) : undefined;
  const axis = typed.slice(dot + 1).toLowerCase();
  if (parent && given.type === "number" && (parent.value.type === "point3" || parent.value.type === "point2") && axis in (parent.value.value as object)) {
    name = parent.name;
    value = { ...parent.value, value: { ...parent.value.value, [axis]: given.value } } as VarValue;
    persistent = parent.persistent;
  }
  const existing = db.vars.get(name);
  if ((isPlace(value) || isPlace(existing?.value)) && JSON.stringify(existing?.value) !== JSON.stringify(value)) pointMoved(name, writer);
  const taughtBy = value.type !== "point3" ? null : (robot ?? (JSON.stringify(existing?.value) === JSON.stringify(value) ? existing?.taughtBy : null) ?? null);
  db.vars.set(name, { name, value, persistent: persistent ?? existing?.persistent ?? false, updatedAt: now(), ...(taughtBy ? { taughtBy } : {}) });
  announceVar(name);
}

// ───────────────────────────── workers ─────────────────────────────

function output(program: ProgramId, level: OutputLevel, line: number | null, text: string) {
  emit({ kind: "workerOutput", output: { program, ts: now(), level, line, text } });
}

function setCellRunning() {
  const running = [...runs.keys()];
  let mode = db.cell.mode;
  if (running.length && mode === "ready") mode = "autoRunning";
  else if (!running.length && mode === "autoRunning") mode = "ready";
  db.cell = { ...db.cell, mode, running };
  emit({ kind: "cell", cell: db.cell });
}

/** `robot0` → the device with that id or name, else the n-th device of that kind. */
function findDevice(word: string): DeviceInfo | undefined {
  const wanted = word.toLowerCase();
  const all = [...db.devices.values()];
  const exact = all.find((d) => d.config.id.toLowerCase() === wanted || d.config.name.toLowerCase() === wanted);
  if (exact) return exact;
  const match = /^(robot|conveyor|encoder|slider|device)(\d+)$/.exec(wanted);
  if (!match) return undefined;
  const kind = match[1] === "device" ? "generic" : match[1];
  return all.filter((d) => d.config.kind === kind)[Number(match[2])];
}

/**
 * `useTool` / `useFrame` on the program's robot, as the core: the device setting changed through
 * the same update as the Control panel's.
 */
async function useArm(device: DeviceId | null, what: "tool" | "frame", name: string | null): Promise<string | null> {
  const info = device ? db.devices.get(device) : undefined;
  if (!info) throw new ScriptError("GSR1501", "No robot is chosen for this program.");
  const arm = (db.profiles.find((p) => p.id === info.config.profile)?.joints?.length ?? 0) === 6;
  if (!arm) throw new ScriptError("GSR1002", `${info.config.name} is not a six-joint arm: use${what === "tool" ? "Tool" : "Frame"} is for an arm's tools and work frames`);
  const options = { ...info.config.options };
  const list: { name: string }[] = (what === "tool" ? options.tools : options.frames) ?? [];
  const found = name ? list.find((x) => x.name.trim().toLowerCase() === name.trim().toLowerCase()) : null;
  if (what === "tool") {
    if (!found) throw new ScriptError("GSR1002", `${info.config.name} has no tool "${name ?? ""}" (Control → Obstacles and tool)`);
    options.toolName = found.name;
  } else {
    if (name && !found) throw new ScriptError("GSR1002", `${info.config.name} has no work frame "${name}" (Control → Work frames)`);
    options.frameName = found?.name ?? null;
  }
  await devicesMock.updateDevice({ ...info.config, options });
  return found?.name ?? null;
}

/** The fields of a device a program may ask that the mock knows: `robot0.Simulated`, `robot0.Connected`. */
function deviceField(name: string): VarValue | undefined {
  const [word, field, ...rest] = name.split(".");
  if (!word || !field || rest.length > 0) return undefined;
  const device = findDevice(word);
  if (!device) return undefined;
  if (/^simulated$/i.test(field)) return { type: "bool", value: device.config.link.type === "simulated" };
  if (/^connected$/i.test(field)) return { type: "bool", value: device.connection === "connected" };
  return undefined;
}

/** Run one line on a device through the devices slice; a fixed delay when it cannot yet. */
async function sendLine(program: ProgramId, device: DeviceId, text: string, timeoutMs?: number): Promise<string> {
  try {
    const record = await executeLine(device, text, { type: "script", program }, timeoutMs);
    const data = record.replies.filter((r) => r.trim().toLowerCase() !== "ok");
    return data.length ? data.join("\n") : (record.replies[0] ?? "Ok");
  } catch (e) {
    if (!hasCode(e, "unsupported")) throw e;
    await delay(FALLBACK_COMMAND_MS);
    return "Ok";
  }
}

/** Whether something on the device moves by itself now (the core's `DeviceState::moves`). */
function moves(device: DeviceInfo | undefined): boolean {
  const { robot, conveyor, slider } = device?.state ?? {};
  return Boolean(robot?.moving || robot?.tracking || conveyor?.running || slider?.moving);
}

function finish(id: ProgramId, run: Run, result: RunOutcome, startedAt: number) {
  runs.delete(id);
  // A program that did not reach its last line leaves nothing running that it started.
  if (result.outcome !== "completed" && db.cell.mode !== "faulted") {
    for (const device of run.commanded) if (moves(db.devices.get(device))) void devicesMock.stopDevice(device);
  }
  const seconds = ((now() - startedAt) / 1000).toFixed(1);
  let state: WorkerState;
  let line: number | null = null;
  let error: Diagnostic | null = null;
  if (result.outcome === "completed") {
    state = "completed";
    output(id, "info", null, `Finished in ${seconds} s`);
  } else if (result.outcome === "stopped" && run.stopReason !== "fault") {
    state = "idle";
    output(id, "warning", result.line, result.line ? `Stopped at line ${result.line}` : "Stopped");
  } else if (result.outcome === "stopped") {
    state = "faulted";
    line = result.line;
    error = {
      code: "GSR1503",
      severity: "error",
      line: result.line ?? 1,
      column: 1,
      endColumn: null,
      message: db.cell.fault?.message ?? "The cell stopped because of a device fault.",
    };
    output(id, "error", line, `${error.code}: ${error.message}`);
  } else {
    state = result.outcome;
    error = result.error;
    line = error.line;
    output(id, "error", line, `${error.code}: ${error.message}`);
  }
  patchWorker(id, { state, line, error, finishedAt: now() });
  setCellRunning();
}

/** Like the core: a program without a device sends its lines to the first robot, else the first device. */
function fallbackDevice(): DeviceId | null {
  const all = [...db.devices.values()];
  return (all.find((d) => d.config.kind === "robot") ?? all[0])?.config.id ?? null;
}

/** Why a program that asks for a check may not run on `target` yet, like the core. */
function notChecked(doc: ProgramDoc, target: DeviceId | null): string | null {
  const open = unchecked(doc.source, target, doc.meta.checkedOn, [...db.devices.values()]);
  if (!open.length) return null;
  const on = open.map((d) => d.config.name).join(", ");
  return `“${doc.meta.name}” has not been checked on ${on} yet. Check its points, heights and speeds on the machine, then tick Checked next to Run in the Program panel`;
}

/** What stops a list of programs from starting together, all at once (Run project, the operator's Run). */
export function refuseList(list: readonly ProgramMeta[], what: string) {
  const problems: string[] = [];
  let open = 0;
  for (const meta of list) {
    if (runs.has(meta.id)) problems.push(`“${meta.name}” is running`);
    const missing = notChecked(needProgram(meta.id), meta.defaultDevice ?? fallbackDevice());
    if (missing) {
      problems.push(missing);
      open++;
    }
    const device = meta.defaultDevice ? db.devices.get(meta.defaultDevice) : undefined;
    if (meta.defaultDevice && !device) problems.push(`“${meta.name}” is set to a device the project no longer has`);
    if (device && device.connection !== "connected") {
      const line = `${device.config.name} is not connected`;
      if (!problems.includes(line)) problems.push(line);
    }
  }
  if (!problems.length) return;
  const code = problems.some((p) => p.endsWith("is running")) ? "busy" : problems.length === open ? "confirmRequired" : "notConnected";
  fail(code, `${what} did not start: ${problems.join("; ")}.`);
}

function start(doc: ProgramDoc, defaultDevice: DeviceId | null, fromLine: number | null): WorkerInfo {
  const id = doc.meta.id;
  const startedAt = now();
  const commanded = new Set<DeviceId>();
  // A program that asks for a check starts only with it, and nothing it writes answers for another.
  const guarded = textCheck(doc.source) !== "none";
  const runner = new ToyRunner(
    doc.source,
    {
      getVar: (name) => (name === "Checked" && guarded ? { type: "number", value: 1 } : (db.vars.get(name)?.value ?? deviceField(name))),
      // A role of the products (operator setup) means the chosen product's job.
      practiceFeed: (keepTray) => {
        checkFeederCamera(roleJob("Practice"));
        feed(defaultDevice, writeVar, keepTray);
      },
      detect: async (job, list) => mockDetect(roleJob(job) ?? job, list),
      selectProduct: (key) => selectProductBy(key),
      useArm: (what, name) => useArm(defaultDevice, what, name),
      setVar: (name, value) => {
        if (!(guarded && name === "Checked")) writeVar(name, value, undefined, id);
      },
      varNames: () => db.vars.keys(),
      output: (level, line, text) => output(id, level, line, text),
      state: (state, line) => {
        if (runs.get(id)?.runner === runner && db.workers.get(id)?.state !== "stopping") patchWorker(id, { state, line });
      },
      send: async (word, text, timeoutMs) => {
        const device = word ? findDevice(word)?.config.id : defaultDevice;
        if (!device) {
          throw new ScriptError(
            "GSR1501",
            word
              ? `There is no device "${word}" in this project.`
              : "No device is chosen for this line. Choose a device for the program, or start the line with a device such as robot0.",
          );
        }
        commanded.add(device);
        return sendLine(id, device, text, timeoutMs);
      },
      aborted: () => db.cell.mode === "faulted",
    },
    { fromLine, stepDelayMs: STEP_DELAY_MS, device: defaultDevice },
  );
  const run: Run = { runner, done: Promise.resolve(), stopReason: null, commanded };
  runs.set(id, run);
  const worker = publishWorker({
    program: id,
    state: "running",
    line: null,
    revision: doc.meta.revision,
    startedAt,
    finishedAt: null,
    error: null,
  });
  setCellRunning();
  output(id, "info", null, fromLine ? `Started at line ${fromLine}` : "Started");
  run.done = runner.run().then((result) => finish(id, run, result, startedAt));
  return worker;
}

// ───────────────────────────── the slice ─────────────────────────────

export const programsMock: ProgramsApi = {
  async gscriptValidate(source) {
    await delay(30);
    return validateGScript(source);
  },

  async dryRun(request) {
    await delay(400);
    let source = request.source ?? null;
    let device = request.device ?? null;
    if (request.program != null) {
      const doc = db.programs.get(request.program);
      if (!doc) fail("notFound", `There is no program "${request.program}".`);
      source = doc.source;
      device ??= doc.meta.defaultDevice;
    }
    if (source == null || (request.program != null) === (request.source != null)) {
      fail("invalidArgument", "Give a program or a source, not both.");
    }
    const robots = [...db.devices.values()].filter((d) => d.config.kind === "robot");
    const robot = robots.find((d) => d.config.id === device) ?? robots[0] ?? null;
    if (robot?.config.profile === "elbot" && robot.config.link.type === "simulated" &&
        db.devices.size === 1 && /^\s*robot\d+\s+G0?[01]\b/im.test(source)) {
      const initial = new Map([...db.vars].map(([name, v]) => [name, v.value]));
      for (const field of ["Connected", "Simulated"]) {
        const name = robot.config.id + "." + field;
        initial.set(name, deviceField(name)!);
      }
      const { lines, result, variables } = await motionTrace(source, robot, initial);
      const report = mockDryRun(request, source, robot, lines);
      if (report.verdict !== "completed") return report;
      if ("error" in result) return { ...report, verdict: "failed", error: result.error };
      return { ...report, variables };
    }
    return mockDryRun(request, source, robot);
  },

  async gscriptReference(profile) {
    const kind = db.profiles.find((p) => p.id === profile)?.kind ?? null;
    return referenceItems(kind, kind ? (profile ?? null) : null);
  },

  listPrograms: async () => [...db.programs.values()].map((p) => p.meta),

  async getProgram(id) {
    const doc = needProgram(id);
    return { meta: doc.meta, source: doc.source };
  },

  async createProgram(name, source) {
    return create(name, source ?? "");
  },

  async importProgram(path) {
    const base = path.split(/[\\/]/).pop() ?? "";
    const extension = EXTENSIONS.exec(base)?.[0].toLowerCase() ?? ".gscript";
    // The program is named after the file; a second "tray" becomes "tray 2".
    const stem = cleanName(base.replace(EXTENSIONS, ""));
    let name = stem;
    for (let n = 2; nameTaken(name); n++) name = `${stem} ${n}`;
    // A browser cannot read the picked file: the mock makes up its content.
    return create(
      name,
      `; Imported from ${path}\n; (the browser mock cannot read files: this is placeholder text)\nG28\nG01 X0 Y0 Z-300 F200\n`,
      extension,
    );
  },

  async saveProgram(id, source, expectedRevision) {
    const doc = needProgram(id);
    if (expectedRevision != null && expectedRevision !== doc.meta.revision) {
      fail("conflict", `program "${id}" is at revision ${doc.meta.revision}, not ${expectedRevision}`);
    }
    if (source === doc.source) return doc.meta;
    return store({ meta: { ...doc.meta, checkedOn: undefined, revision: doc.meta.revision + 1, updatedAt: now() }, source });
  },

  async setProgramCheck(id, checked, device, revision) {
    const doc = needProgram(id);
    if (doc.meta.revision !== revision) fail("conflict", `program ${id} was changed meanwhile: look at it again before you say that it is checked`);
    const on = realDevices(doc.source, device ?? doc.meta.defaultDevice ?? fallbackDevice(), [...db.devices.values()]).map((d) => d.config.id);
    if (checked && !on.length) fail("invalidArgument", "This program moves no real device: there is nothing to check on a simulator.");
    return store({ ...doc, meta: { ...doc.meta, checkedOn: checked ? on : undefined } });
  },

  async setProgramDevice(id, device) {
    const doc = needProgram(id);
    if (device !== null && !db.devices.has(device)) fail("notFound", `there is no device "${device}"`);
    return store({ ...doc, meta: { ...doc.meta, defaultDevice: device, updatedAt: now() } });
  },

  async renameProgram(id, typed) {
    const doc = needProgram(id);
    const name = cleanName(typed);
    if (nameTaken(name, id)) fail("invalidArgument", `a program named "${name}" already exists`);
    if (name === doc.meta.name) return doc.meta;
    const newId = idFor(name, id);
    if (newId === id) return store({ ...doc, meta: { ...doc.meta, name, updatedAt: now() } });
    // The id (and the file) follow the name, like the real core: the program leaves its
    // old id and appears under the new one.
    if (runs.has(id)) fail("busy", `stop "${doc.meta.name}" before renaming it`);
    const extension = EXTENSIONS.exec(doc.meta.file)?.[0] ?? ".gscript";
    db.programs.delete(id);
    db.workers.delete(id);
    emit({ kind: "programRemoved", id });
    return store({ source: doc.source, meta: { ...doc.meta, id: newId, name, file: newId + extension, updatedAt: now() } });
  },

  async deleteProgram(id) {
    needProgram(id);
    await stop(id, "operator");
    db.programs.delete(id);
    db.workers.delete(id);
    emit({ kind: "programRemoved", id });
  },

  listWorkers: async () => [...db.workers.values()],

  async runProgram(id, options) {
    const doc = needProgram(id);
    if (runs.has(id)) fail("busy", `program "${id}" is already running`);
    if (db.cell.interlock) fail("emergencyStop", db.cell.interlock.message);
    if (db.cell.mode === "faulted") fail("cellFaulted", "the cell has a fault; reset it first");
    if (db.cell.mode === "stopping" || db.cell.mode === "recovering") fail("busy", "the cell is busy; try again in a moment");
    const check = validateGScript(doc.source);
    const blocking = check.diagnostics.find((d) => d.severity === "error");
    if (blocking) fail("scriptInvalid", `line ${blocking.line}: ${blocking.message} [${blocking.code}]`);
    const target = options?.defaultDevice ?? doc.meta.defaultDevice ?? fallbackDevice();
    const missing = notChecked(doc, target);
    if (missing) fail("confirmRequired", `${missing}.`);
    return start(doc, target, options?.fromLine ?? null);
  },

  async finishProgram(id) {
    needProgram(id);
    const run = runs.get(id);
    if (!run) return;
    patchWorker(id, { state: "stopping" });
    run.runner.finishAfterCommand();
  },

  async stopProgram(id) {
    needProgram(id);
    return stop(id, "operator");
  },

  async projectStartList() {
    return startList();
  },

  async setProjectStartList(ids) {
    ids.forEach((id, n) => {
      needProgram(id);
      if (ids.indexOf(id) !== n) fail("invalidArgument", `program ${id} is in the list twice`);
    });
    for (const doc of [...db.programs.values()]) {
      const place = ids.indexOf(doc.meta.id);
      const startOrder = place >= 0 ? place + 1 : undefined;
      if (doc.meta.startOrder !== startOrder) store({ ...doc, meta: { ...doc.meta, startOrder, updatedAt: now() } });
    }
    return startList();
  },

  async runProject() {
    const list = startList();
    if (!list.length) fail("invalidArgument", "No program is set to start with Run project yet: choose them first.");
    refuseList(list, "Run project");
    const started: WorkerInfo[] = [];
    for (const meta of list) started.push(await programsMock.runProgram(meta.id));
    noteRunStarted(null, list.map((p) => p.id), "app");
    return started;
  },

  stopAllPrograms,

  listVars: async (prefix) =>
    [...db.vars.values()]
      .filter((v) => !prefix || v.name.startsWith(prefix))
      .sort((a, b) => a.name.localeCompare(b.name)),

  async setVar(name, value, persistent, robot) {
    if (!VAR_NAME.test(name)) fail("invalidArgument", `"${name}" is not a valid variable name`);
    if (robot && !db.devices.has(robot)) fail("notFound", `device ${robot}`);
    writeVar(name, value, persistent, null, robot);
  },

  async renamePoint(old, name, updatedAt, point) {
    if (runs.size) fail("busy", "Stop programs before renaming a point.");
    const entry = db.vars.get(old);
    if (entry?.value.type !== "point3" || entry.updatedAt !== updatedAt) return fail("conflict", "Point changed.");
    if (!VAR_NAME.test(name) || name.length > 200 || old === name) fail("invalidArgument", "Invalid point name.");
    const dest = name.toLowerCase();
    for (const other of db.vars.keys()) {
      const key = other.toLowerCase();
      if (other !== old && (key === dest || key.startsWith(dest + ".") || dest.startsWith(key + "."))) {
        fail("conflict", "Name in use.");
      }
    }
    const uses = (word: string, key: string) => word === key ||
      (word.startsWith(key + ".") && /^[XYZWUV]$/i.test(word.slice(key.length + 1)));
    const edits = [...db.programs.values()].map(doc => {
      const source = doc.source.replace(/"[^"\n]*(?:"|$)|'[^'\n]*(?:'|$)|;[^\n]*|(#|\bMOVE(?:TO)?[ \t]+)([A-Z_][\w.]*)/gim,
        (match, prefix, word) => {
          if (!word) return match;
          if (uses(word, name)) fail("conflict", "Program already uses that name.");
          return uses(word, old) ? prefix + name + word.slice(old.length) : match;
        });
      return { doc, source };
    }).filter(({ doc, source }) => source !== doc.source);
    const next: VarEntry = { ...entry, name, updatedAt: now(), persistent: true, value: { type: "point3", value: point } };
    db.vars.delete(old);
    changedVars.delete(old);
    db.vars.set(name, next);
    emit({ kind: "vars", changed: [next], removed: [old] });
    for (const { doc, source } of edits) {
      store({ meta: { ...doc.meta, checkedOn: undefined, revision: doc.meta.revision + 1, updatedAt: now() }, source });
    }
    return edits.length;
  },

  async deleteVar(name) {
    const old = db.vars.get(name);
    if (!old) return fail("notFound", `there is no variable "${name}"`);
    db.vars.delete(name);
    if (isPlace(old.value)) pointMoved(name, null);
    changedVars.delete(name);
    emit({ kind: "vars", changed: [], removed: [name] });
  },
};

seed();
