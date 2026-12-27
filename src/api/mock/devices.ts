// Mock backend slice: ports, profiles, devices, commands, actions, jog, log, cell.
// OWNER: ui-core.
//
// A small stand-in for the core's device layer so the UI can be developed in a browser:
// two fake serial ports, simulated robots / conveyor / encoder / slider (./devices/sim.ts),
// one command in flight per device, typed actions, hold-to-jog, stop, faults and
// quarantine. `?demo=1` starts with a connected, homed simulated Delta X 3.
//
// Dev helpers on `window.__mock` (browser console):
//   fault(id?)      put the cell into `faulted` with that device quarantined
//   lose(id?)       drop the link of a device ("connection lost")
//   auto(on?)       pretend a program is running (cell `autoRunning`)
//   plug(what?)     a new serial port appears: a profile id, "busy" or "silent"
//   unplug(name?)   a serial port disappears
import type {
  ActionOutcome,
  ApiError,
  Axis,
  CellFault,
  CellState,
  CommandId,
  CommandOrigin,
  CommandRecord,
  DetectedDevice,
  DeviceAction,
  DeviceConfig,
  DeviceId,
  DeviceInfo,
  DeviceReconnect,
  DeviceState,
  DeviceKind,
  JogLease,
  LinkConfig,
  LogLine,
  NewDevice,
  ProbeResult,
  ProfileInfo,
  SignalTable,
} from "../types";
import { interlockNow } from "./interlock";
import { forgetChecks } from "./programs/checks";
import { stopAllPrograms } from "./programs/workers";
import { engineerSession } from "./access";
import { isElbotDiagnostic } from "../elbotDiagnostics";
import { homeBlock, homePose } from "../elbotHome";
import { toApiError } from "../errors";
import { flangeAt, robotTurnStep, tipAt, toolStep, workStep } from "../armPose";
import { lineAtFlange, lineOutOfFrame, stateAtTip, toolTip, withToolInUse } from "./devices/armTool";
import { keepOutProblem, stateWithTip, tipAfter } from "./devices/keepOut";
import { findPort, mockPorts, plugPort, unplugPort } from "./devices/ports";
import { currentBatch } from "./vision/feeder";
import { DEFAULT_DEMO_MODEL, findProfile, mockProfiles } from "./devices/profiles";
import { IoSim, cleanTable, welderTable } from "./devices/ioSim";
import { RobotSim, createSim, parseLine, unknownState, type Sim, type SimError, type SimStep } from "./devices/sim";
import { noteStop } from "./production";
import { db, delay, emit, fail, now, pushLog, type DevicesApi } from "./state";

/** Robots drop lines longer than 80 characters (docs/product-brief.md §6.1). */
const MAX_LINE = 79;
const JOG_HEARTBEAT_MS = 450;
const JOG_MAX_MS = 30_000;
const JOG_TICK_MS = 100;

const MANUAL: CommandOrigin = { type: "manual" };
const SYSTEM: CommandOrigin = { type: "system" };

db.profiles.splice(0, db.profiles.length, ...mockProfiles);

// ───────────────────────────── per-device runtime ─────────────────────────────

interface Job {
  record: CommandRecord;
  resolve: (record: CommandRecord) => void;
  reject: (error: ApiError) => void;
  step: SimStep | null;
  startedAt: number;
  timeoutMs: number | null;
  timer: ReturnType<typeof setTimeout> | null;
}

interface Hold {
  lease: JogLease;
  axis: Axis;
  /** A six-joint arm's joint turned instead (degrees/s in `feed`). */
  joint: number | null;
  /** A six-joint arm: along or about its tool's own axes, from the tip. */
  toolFrame: boolean;
  direction: number;
  feed: number;
  startedAt: number;
  lastPulse: number;
  timer: ReturnType<typeof setInterval>;
}

/** A follow (the robot after the mouse): one step toward the target every tick. */
interface Follow {
  lease: JogLease;
  feed: number;
  target: { x: number; y: number; z: number } | null;
  startedAt: number;
  lastPulse: number;
  timer: ReturnType<typeof setInterval>;
}

interface Runtime {
  sim: Sim | null;
  queue: Job[];
  inFlight: Job | null;
  /** Bumped on every connect/disconnect so stale timers do nothing. */
  session: number;
  hold: Hold | null;
  follow: Follow | null;
  reportTimer: ReturnType<typeof setInterval> | null;
  reportEvery: number;
  /** Where the tool's tip will be once the moves queued so far are done (the core keeps it the same way). */
  plannedTip: { x: number; y: number; z: number } | null;
}

const runtimes = new Map<DeviceId, Runtime>();
/** Hold-to-jog leases that ended on their own, with the reason (null = stopped normally). */
const endedLeases = new Map<number, ApiError | null>();
let nextLease = 1;

function runtime(id: DeviceId): Runtime {
  let rt = runtimes.get(id);
  if (!rt) {
    rt = { sim: null, queue: [], inFlight: null, session: 0, hold: null, follow: null, reportTimer: null, reportEvery: 0, plannedTip: null };
    runtimes.set(id, rt);
  }
  return rt;
}

function need(id: DeviceId): DeviceInfo {
  return db.devices.get(id) ?? fail("notFound", `there is no device "${id}"`);
}

function profileOf(config: DeviceConfig): ProfileInfo {
  return findProfile(config.profile) ?? findProfile("generic")!;
}

function isApiError(e: unknown): e is ApiError {
  return typeof e === "object" && e !== null && "code" in e && "message" in e;
}

/** Store and announce a new snapshot of a device. */
function publish(id: DeviceId, changes: Partial<DeviceInfo> = {}): DeviceInfo {
  const current = need(id);
  const rt = runtime(id);
  const merged = { ...current, ...changes };
  const live = rt.sim && (merged.connection === "connected" || merged.connection === "identifying");
  const next: DeviceInfo = {
    ...merged,
    queue: {
      ...merged.queue,
      pending: rt.queue.length,
      inFlight: rt.inFlight?.record.id ?? null,
    },
    state: live
      ? armAtTip(merged.config, rt.sim!.state())
      : unknownState(profileOf(merged.config), merged.config.options.endEffector),
  };
  db.devices.set(id, next);
  currentBatch()?.observe(next);
  emit({ kind: "device", device: next });
  syncInterlock();
  return next;
}

/** A six-joint arm: the app reads and moves its tool's tip (see `armTool.ts`). */
function isArmConfig(config: DeviceConfig): boolean {
  return (profileOf(config).joints?.length ?? 0) === 6;
}

function armAtTip(config: DeviceConfig, state: DeviceState): DeviceState {
  return isArmConfig(config) ? stateAtTip(state, config.options) : state;
}

function setCell(cell: CellState) {
  db.cell = cell;
  emit({ kind: "cell", cell });
}

/** A line that only asks: in the mock's dialects every command that does something has a code. */
const isQuestion = (line: string) => isElbotDiagnostic(line) || (parseLine(line).code === "" && !/^emergency/i.test(line));

/** Nothing moves while the emergency stop is pressed or not known, like in the core. */
function ensureUnlocked() {
  if (db.cell.interlock) fail("emergencyStop", db.cell.interlock.message);
}

/** Look at the emergency-stop signal again: a press faults the cell, and so does losing the
 *  signal while something moves. */
export function syncInterlock() {
  const next = interlockNow();
  const before = db.cell.interlock ?? null;
  if (JSON.stringify(before) === JSON.stringify(next)) return;
  setCell({ ...db.cell, interlock: next });
  if (!next || db.cell.mode === "faulted" || before?.reason === next.reason) return;
  const moving = db.cell.mode === "autoRunning" || [...db.devices.keys()].some((id) => runtime(id).hold || runtime(id).follow || runtime(id).inFlight);
  if (next.reason === "estopPressed" || (next.reason === "estopUnreadable" && moving)) {
    raiseFault({ code: "emergencyStop", message: next.message, device: next.device ?? null, program: null, at: Date.now() }, []);
  }
}

function note(device: DeviceId | null, text: string, dir: LogLine["dir"] = "info", origin: CommandOrigin | null = null) {
  pushLog({ device, dir, text, origin, command: null });
}

function describeLink(link: LinkConfig): string {
  if (link.type === "serial") return link.port;
  if (link.type === "tcp") return `${link.host}:${link.port}`;
  if (link.type === "modbusTcp") return `Modbus TCP ${link.host}:${link.port} unit ${link.unit}`;
  if (link.type === "modbusRtu") return `Modbus RTU ${link.port} unit ${link.unit}`;
  return `simulated ${link.model}`;
}

function sameLink(a: LinkConfig, b: LinkConfig): boolean {
  if (a.type === "serial" && b.type === "serial") return a.port === b.port;
  if (a.type === "tcp" && b.type === "tcp") return a.host === b.host && a.port === b.port;
  if (a.type === "simulated" && b.type === "simulated") return a.model === b.model;
  if (a.type === "modbusTcp" && b.type === "modbusTcp") return a.host === b.host && a.port === b.port && a.unit === b.unit;
  if (a.type === "modbusRtu" && b.type === "modbusRtu") return a.port === b.port && a.unit === b.unit;
  return false;
}

// ───────────────────────────── command broker ─────────────────────────────

function saveRecord(job: Job, changes: Partial<CommandRecord>) {
  job.record = { ...job.record, ...changes };
  db.commands.set(job.record.id, job.record);
  if (db.commands.size > 1000) {
    const oldest = db.commands.keys().next().value;
    if (oldest !== undefined) db.commands.delete(oldest);
  }
  emit({ kind: "command", command: job.record });
}

interface Submitted {
  id: CommandId;
  done: Promise<CommandRecord>;
}

/** Queue one raw line. Throws an ApiError when the line cannot be accepted at all. */
function submit(device: DeviceId, text: string, origin: CommandOrigin, timeoutMs?: number, raw = false): Submitted {
  let line = text.trim();
  const info = need(device);
  const rt = runtime(device);
  const system = origin.type === "system";
  if (!line) fail("invalidArgument", "the command is empty");
  if (line.length > MAX_LINE) fail("invalidArgument", `the line is longer than ${MAX_LINE} characters`);
  const linkUp = info.connection === "connected" || (system && info.connection === "identifying");
  if (!rt.sim || !linkUp) fail("notConnected", `${device} is not connected`);
  // A program's or the console's line in the work frame in use goes on in the robot's own
  // coordinates; typed actions are in those already.
  if (raw && isArmConfig(info.config)) {
    try {
      line = lineOutOfFrame(line, rt.sim.state(), info.config.options) ?? line;
    } catch (e) {
      fail("invalidArgument", (e as Error).message);
    }
  }
  if (info.queue.quarantined) {
    fail("quarantined", `${device} is held after a failed command: ${info.queue.quarantineReason ?? "reconnect it"}`);
  }
  if (!system) {
    const diagnostic = origin.type === "manual" && info.config.profile === "elbot" && isElbotDiagnostic(line);
    if (!isQuestion(line)) ensureUnlocked();
    if (db.cell.mode === "faulted" && !diagnostic) fail("cellFaulted", "the cell has a fault; reset it first");
    if (db.cell.mode === "recovering") fail("busy", "a device is being reconnected");
    const problem = rt.sim.precheck(line, db.settings.safety.requireHome);
    if (problem) {
      note(device, problem.message, "error", origin);
      fail(problem.code, problem.message);
    }
    // A line waits behind the moves queued before it: it starts where they leave the tip.
    const here = armAtTip(info.config, rt.sim.state());
    const busy = rt.inFlight != null || rt.queue.length > 0;
    const start = busy && rt.plannedTip ? stateWithTip(here, rt.plannedTip) : here;
    const blocked = keepOutProblem(line, start, info.config.options);
    if (blocked) {
      const message = `"${line}" was not sent: ${blocked}`;
      note(device, message, "error", origin);
      fail("outOfWorkspace", message);
    }
    const end = tipAfter(line, start);
    if (end) rt.plannedTip = end;
    else if (/^G28\b/i.test(line)) rt.plannedTip = null;
  }
  if (rt.hold) endHold(device, null);
  if (rt.follow) endFollow(device, null);

  if (!system && pendingHome?.device === device) pendingHome = null;
  let resolve!: Job["resolve"];
  let reject!: Job["reject"];
  const done = new Promise<CommandRecord>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  // Callers that only want the id (sendCommand) never look at `done`.
  done.catch(() => {});
  const job: Job = {
    record: {
      id: db.nextCommandId++,
      device,
      text: line,
      origin,
      state: "queued",
      replies: [],
      error: null,
      queuedAt: now(),
      sentAt: null,
      finishedAt: null,
    },
    resolve,
    reject,
    step: null,
    startedAt: 0,
    timeoutMs: timeoutMs ?? null,
    timer: null,
  };
  saveRecord(job, {});
  rt.queue.push(job);
  pump(device);
  if (rt.inFlight !== job) publish(device);
  return { id: job.record.id, done };
}

/** Send the next queued line when nothing is in flight. */
function pump(device: DeviceId) {
  const rt = runtime(device);
  if (rt.inFlight || !rt.queue.length || !rt.sim) return;
  const job = rt.queue.shift()!;
  const session = rt.session;
  rt.inFlight = job;
  // An arm with a tool: the line names the tip, the simulated arm moves its flange.
  const config = db.devices.get(device)?.config;
  if (config && isArmConfig(config)) {
    job.record.text = lineAtFlange(job.record.text, rt.sim.state(), config.options);
  }
  pushLog({ device, dir: "tx", text: job.record.text, origin: job.record.origin, command: job.record.id });
  const step = rt.sim.exec(job.record.text);
  job.step = step;
  job.startedAt = now();
  saveRecord(job, { state: "sent", sentAt: job.startedAt });
  publish(device);
  const wait = step.silent ? (job.timeoutMs ?? db.settings.safety.commandTimeoutMs) : step.delayMs;
  job.timer = setTimeout(() => {
    job.timer = null;
    if (rt.session !== session || rt.inFlight !== job) return;
    if (step.silent) timedOut(device, job, wait);
    else complete(device, job);
  }, wait);
}

function complete(device: DeviceId, job: Job) {
  const rt = runtime(device);
  const result = job.step!.finish();
  for (const text of result.replies) {
    pushLog({ device, dir: "rx", text, origin: job.record.origin, command: job.record.id });
  }
  rt.inFlight = null;
  if (result.rejected) {
    const error: ApiError = {
      // An arm's "I cannot get there" is the core's outOfWorkspace.
      code: result.replies.at(-1)?.includes("outside the moving area") ? "outOfWorkspace" : "deviceRejected",
      message: `${device} answered "${result.replies.at(-1) ?? ""}" to "${job.record.text}"`,
    };
    saveRecord(job, { state: "failed", replies: result.replies, error, finishedAt: now() });
    job.reject(error);
  } else {
    saveRecord(job, { state: "done", replies: result.replies, finishedAt: now() });
    job.resolve(job.record);
  }
  publish(device);
  syncReports(device);
  pump(device);
}

function timedOut(device: DeviceId, job: Job, waited: number) {
  const rt = runtime(device);
  const error: ApiError = {
    code: "timeout",
    message: `${device} did not answer "${job.record.text}" within ${waited} ms`,
  };
  rt.inFlight = null;
  saveRecord(job, { state: "timedOut", error, finishedAt: now() });
  job.reject(error);
  const origin = job.record.origin;
  raiseFault(
    {
      code: "timeout",
      message: error.message,
      device,
      program: origin.type === "script" ? origin.program : null,
      at: now(),
    },
    [device],
  );
}

/** Cancel everything queued or in flight on a device. */
function cancelJobs(device: DeviceId, message: string) {
  const rt = runtime(device);
  const error: ApiError = { code: "cancelled", message };
  const flight = rt.inFlight;
  if (flight) {
    if (flight.timer) clearTimeout(flight.timer);
    const step = flight.step;
    step?.abort?.(step.delayMs > 0 ? (now() - flight.startedAt) / step.delayMs : 1);
    rt.inFlight = null;
    saveRecord(flight, { state: "cancelled", error, finishedAt: now() });
    flight.reject(error);
  }
  for (const job of rt.queue.splice(0)) {
    saveRecord(job, { state: "cancelled", error, finishedAt: now() });
    job.reject(error);
  }
}

/** Priority stop: cancel the queue, send the firmware stop, distrust the position. */
function halt(device: DeviceId, message: string, sendStop: boolean, origin: CommandOrigin = MANUAL) {
  const info = db.devices.get(device);
  const rt = runtime(device);
  if (!info || !rt.sim) return;
  if (pendingHome?.device === device) pendingHome = null;
  const wasBusy = Boolean(rt.inFlight || rt.hold);
  if (rt.hold) endHold(device, null);
  if (rt.follow) endFollow(device, null);
  cancelJobs(device, message);
  const stop = sendStop ? rt.sim.stop() : null;
  if (stop) {
    pushLog({ device, dir: "tx", text: stop.line, origin, command: null });
    for (const text of stop.replies) pushLog({ device, dir: "rx", text, origin, command: null });
  }
  if (wasBusy || !sendStop) rt.sim.untrust();
  publish(device);
}

function syncReports(device: DeviceId) {
  const rt = runtime(device);
  const every = rt.sim?.reportEveryMs() ?? 0;
  if (every === rt.reportEvery) return;
  if (rt.reportTimer) clearInterval(rt.reportTimer);
  rt.reportTimer = null;
  rt.reportEvery = every;
  if (every <= 0) return;
  rt.reportTimer = setInterval(() => {
    const line = rt.sim?.report();
    if (!line) return;
    pushLog({ device, dir: "rx", text: line, origin: null, command: null });
    publish(device);
  }, every);
}

/** Queue a raw line with an explicit origin and wait for it (the mock's
 *  `DeviceGateway::execute`). The programs slice uses it for script commands. */
export function executeLine(
  device: DeviceId,
  text: string,
  origin: CommandOrigin,
  timeoutMs?: number,
): Promise<CommandRecord> {
  return new Promise<CommandRecord>((resolve, reject) => {
    try {
      submit(device, text, origin, timeoutMs, true).done.then(resolve, reject);
    } catch (e) {
      reject(e);
    }
  });
}

// ───────────────────────────── cell ─────────────────────────────

function quarantine(device: DeviceId, reason: string) {
  const info = db.devices.get(device);
  if (!info) return;
  runtime(device).sim?.untrust();
  publish(device, { queue: { ...info.queue, quarantined: true, quarantineReason: reason } });
}

/** A device that connected again no longer blocks the fault reset. */
function releaseFromCell(device: DeviceId) {
  if (db.cell.quarantined.includes(device)) {
    setCell({ ...db.cell, quarantined: db.cell.quarantined.filter((d) => d !== device) });
  }
}

/** Something the operator must look at: stop everything, hold the faulty devices. */
function raiseFault(fault: CellFault, faulty: DeviceId[]) {
  note(fault.device, `Fault: ${fault.message}`, "error");
  for (const id of faulty) {
    cancelJobs(id, "cancelled by the fault");
    quarantine(id, fault.message);
  }
  setCell({
    ...db.cell,
    mode: "faulted",
    fault,
    quarantined: [...new Set([...db.cell.quarantined, ...faulty])],
    running: [],
  });
  for (const id of db.devices.keys()) {
    if (!faulty.includes(id)) halt(id, "cancelled by the fault", true, SYSTEM);
  }
  void stopAllPrograms();
}

// ───────────────────────────── links & sessions ─────────────────────────────

const xsModel = /^(delta-x-s-d(?:400|600|800))\?axes=([3-6])$/;

/** What a link is connected to, or why it cannot be opened. */
function resolveLink(link: LinkConfig, wanted: string | null): ProfileInfo | SimError {
  if (link.type === "simulated") {
    const profile = findProfile(link.model.replace(xsModel, "$1"));
    return profile?.simulated ? profile : { code: "notFound", message: `there is no simulator for "${link.model}"` };
  }
  if (link.type === "tcp") {
    if (!link.host.trim() || /^(bad|offline|unreachable)/i.test(link.host)) {
      return { code: "timeout", message: `no answer from ${link.host || "(no host)"}:${link.port}` };
    }
    return findProfile(wanted ?? "delta-x-3") ?? findProfile("delta-x-3")!;
  }
  if (link.type === "modbusTcp") {
    if (!link.host.trim() || /^(bad|offline|unreachable)/i.test(link.host)) {
      return { code: "timeout", message: `no answer from ${link.host || "(no host)"}:${link.port}` };
    }
    return findProfile("modbus-io")!;
  }
  if (link.type === "modbusRtu") {
    if (!findPort(link.port)) {
      return { code: "notFound", message: `serial port ${link.port} was not found (No such file or directory)` };
    }
    return findProfile("modbus-io")!;
  }
  const port = findPort(link.port);
  // The core's wording (see `missingPort` in src/components/format.ts).
  if (!port) return { code: "notFound", message: `serial port ${link.port} was not found (No such file or directory)` };
  if (port.busy) return { code: "portBusy", message: `${link.port} is open in another program` };
  if (!port.answers) {
    // Nothing answers a handshake here. A model picked by hand is taken on trust.
    const picked = wanted ? findProfile(wanted) : undefined;
    return picked ?? { code: "notRecognized", message: `nothing answered IsDelta / IsXConveyor on ${link.port}` };
  }
  if (wanted && wanted !== port.answers) {
    const actual = findProfile(port.answers)?.name ?? port.answers;
    return { code: "notRecognized", message: `the device on ${link.port} identified as ${actual}, not ${wanted}` };
  }
  return findProfile(port.answers)!;
}

function isError(value: ProfileInfo | SimError): value is SimError {
  return "code" in value;
}

function probeNow(link: LinkConfig): ProbeResult {
  const found = resolveLink(link, null);
  if (isError(found)) return fail(found.code, found.message);
  return { link, kind: found.kind, profile: found.id, identity: createSim(found).identity() };
}

function teardown(device: DeviceId, message: string) {
  const rt = runtime(device);
  rt.session += 1;
  if (rt.hold) endHold(device, null);
  if (rt.follow) endFollow(device, null);
  cancelJobs(device, message);
  if (rt.reportTimer) clearInterval(rt.reportTimer);
  rt.reportTimer = null;
  rt.reportEvery = 0;
  rt.sim = null;
}

async function connect(id: DeviceId): Promise<DeviceInfo> {
  const info = need(id);
  if (info.connection === "connected") fail("alreadyConnected", `${id} is already connected`);
  if (info.connection === "connecting" || info.connection === "identifying") {
    fail("busy", `${id} is already connecting`);
  }
  const rt = runtime(id);
  teardown(id, "cancelled by a new connection");
  const session = rt.session;
  const profile = profileOf(info.config);
  // A new session starts: the quarantine of the old one ends here.
  publish(id, {
    connection: "connecting",
    lastError: null,
    queue: { ...info.queue, quarantined: false, quarantineReason: null },
  });
  note(id, `Opening ${describeLink(info.config.link)}`);
  await delay(180);
  if (rt.session !== session || !db.devices.has(id)) fail("cancelled", "the connection attempt was cancelled");

  const giveUp = (error: ApiError): never => {
    teardown(id, error.message);
    if (db.devices.has(id)) publish(id, { connection: "disconnected", lastError: error, identity: null });
    note(id, `Could not connect: ${error.message}`, "error");
    throw error;
  };

  const found = resolveLink(info.config.link, info.config.profile);
  if (isError(found)) return giveUp({ code: found.code, message: found.message });

  rt.sim = createSim(profile, undefined, info.config.options);
  publish(id, { connection: "identifying" });
  try {
    for (const line of rt.sim.handshake()) {
      await submit(id, line, SYSTEM).done;
    }
  } catch (e) {
    return giveUp(isApiError(e) ? e : { code: "notRecognized", message: "the handshake failed" });
  }
  if (rt.session !== session) fail("cancelled", "the connection attempt was cancelled");
  const identity = rt.sim.identity();
  const next = publish(id, { connection: "connected", identity, lastError: null });
  releaseFromCell(id);
  syncReports(id);
  note(id, `Connected: ${profile.name}${identity.firmware ? `, firmware ${identity.firmware}` : ""}`);
  return next;
}

function disconnect(id: DeviceId, lastError: ApiError | null = null): DeviceInfo {
  const info = need(id);
  if (info.connection === "disconnected" && !runtime(id).sim) return info;
  teardown(id, "cancelled: the device was disconnected");
  note(id, "Disconnected");
  return publish(id, { connection: "disconnected", lastError });
}

/** End timers and drop every simulator session before reusing project-local ids. */
export function closeMockSessions() {
  for (const id of db.devices.keys()) disconnect(id);
  runtimes.clear();
}

function nextId(kind: DeviceKind): DeviceId {
  const prefix = kind === "generic" ? "device" : kind;
  for (let n = 0; ; n += 1) {
    if (!db.devices.has(`${prefix}${n}`)) return `${prefix}${n}`;
  }
}

function uniqueName(base: string): string {
  const taken = new Set([...db.devices.values()].map((d) => d.config.name));
  if (!taken.has(base)) return base;
  for (let n = 2; ; n += 1) {
    if (!taken.has(`${base} ${n}`)) return `${base} ${n}`;
  }
}

function checkSimulator(profile: string, link: LinkConfig) {
  if ((profile === "welder-sim") !== (link.type === "simulated" && link.model === "welder-sim")) {
    fail("invalidArgument", "Weld Simulator only accepts its own simulated link");
  }
}

function add(device: NewDevice): DeviceInfo {
  const profile = findProfile(device.profile);
  if (!profile) return fail("invalidArgument", `there is no profile "${device.profile}"`);
  checkSimulator(profile.id, device.link);
  const id = nextId(profile.kind);
  const fitted = device.link.type === "simulated" && device.link.model.match(xsModel);
  const config: DeviceConfig = {
    id,
    name: device.name?.trim() || uniqueName(profile.name),
    kind: profile.kind,
    profile: profile.id,
    link: device.link,
    autoConnect: false,
    options: {
      workspace: null,
      safeZ: null,
      endEffector: profile.endEffectors[0] ?? "none",
      ...(fitted ? { extraAxes: Number(fitted[2]) - 3 } : {}),
      ...(profile.id === "welder-sim" ? { signals: welderTable() } : {}),
    },
  };
  const info: DeviceInfo = {
    config,
    connection: "disconnected",
    lastError: null,
    identity: null,
    queue: { pending: 0, inFlight: null, quarantined: false, quarantineReason: null },
    state: unknownState(profile, config.options.endEffector),
  };
  db.devices.set(id, info);
  runtime(id);
  emit({ kind: "device", device: info });
  return info;
}

function remove(id: DeviceId) {
  need(id);
  teardown(id, "cancelled: the device was removed");
  runtimes.delete(id);
  db.devices.delete(id);
  if (db.cell.quarantined.includes(id)) {
    setCell({ ...db.cell, quarantined: db.cell.quarantined.filter((d) => d !== id) });
  }
  emit({ kind: "deviceRemoved", id });
  syncInterlock();
}

// ───────────────────────────── manual control ─────────────────────────────

const READ_ONLY: DeviceAction["type"][] = ["queryPosition", "readInputs", "encoderRead"];

let nextReview = 0;
let pendingHome: { device: DeviceId; nonce: string; expires: number; pose: string; sim: Sim; session: number } | null = null;

function reviewHome(device: DeviceId) {
  const session = engineerSession();
  const sim = guardManual(device);
  const info = need(device);
  const robot = info.state.robot;
  if (!robot || info.config.profile !== "elbot") return fail("unsupported", "Select an Elbot");
  const rt = runtime(device);
  const block = homeBlock(info, robot);
  if (block === "stopped") fail("stopped", "Elbot stop or drive fault");
  if (block || rt.hold || rt.follow) fail("busy", "Elbot must be idle");
  return { session, sim, pose: homePose(info, robot) };
}

/** Checks shared by typed actions and hold-to-jog (operator origin). */
function guardManual(device: DeviceId, action?: DeviceAction): Sim {
  const info = need(device);
  const sim = runtime(device).sim;
  if (info.connection !== "connected" || !sim) return fail("notConnected", `${device} is not connected`);
  if (info.queue.quarantined) return fail("quarantined", `${device} is held after a failed command`);
  if (!(action && READ_ONLY.includes(action.type))) ensureUnlocked();
  if (db.cell.mode === "faulted") return fail("cellFaulted", "the cell has a fault; reset it first");
  if (db.cell.mode === "recovering" || db.cell.mode === "stopping") return fail("busy", "the cell is busy");
  if (db.cell.mode === "autoRunning" && !(action && READ_ONLY.includes(action.type))) {
    return fail("cellAuto", "a program is running; manual control is blocked");
  }
  return sim;
}

function endHold(device: DeviceId, reason: ApiError | null) {
  const rt = runtime(device);
  const hold = rt.hold;
  if (!hold) return;
  clearInterval(hold.timer);
  rt.hold = null;
  endedLeases.set(hold.lease.id, reason);
  if (endedLeases.size > 50) endedLeases.delete(endedLeases.keys().next().value!);
  if (reason) note(device, `Jog stopped: ${reason.message}`);
  if (db.devices.has(device)) publish(device);
}

function holdTick(device: DeviceId) {
  const rt = runtime(device);
  const hold = rt.hold;
  if (!hold) return;
  const t = now();
  const sim = rt.sim;
  if (!(sim instanceof RobotSim)) return endHold(device, { code: "notConnected", message: `${device} is not connected` });
  if (t - hold.lastPulse > JOG_HEARTBEAT_MS) {
    return endHold(device, { code: "cancelled", message: `no heartbeat for ${JOG_HEARTBEAT_MS} ms` });
  }
  if (t - hold.startedAt > JOG_MAX_MS) {
    return endHold(device, { code: "cancelled", message: `a hold lasts at most ${JOG_MAX_MS / 1000} s` });
  }
  const delta = (hold.direction * hold.feed * JOG_TICK_MS) / 1000;
  const line =
    hold.joint != null
      ? sim.jointNudge(hold.joint, delta)
      : hold.toolFrame
        ? toolNudge(device, sim, hold.axis, delta)
        : isTurn(hold.axis) && sim.isArm()
          ? turnNudge(device, sim, hold.axis, delta)
          : sim.nudge(hold.axis, delta);
  if (!line) {
    return endHold(device, { code: "outOfWorkspace", message: "the edge of the reachable area was reached" });
  }
  pushLog({ device, dir: "tx", text: `${line} F${hold.feed}`, origin: MANUAL, command: null });
  pushLog({ device, dir: "rx", text: "Ok", origin: MANUAL, command: null });
  publish(device);
}

const isTurn = (axis: Axis) => axis === "w" || axis === "u" || axis === "v";

/** One step of a held turn of an arm in the robot's frame: about the robot's axes, through
 *  the tip, like the firmware's jog. */
function turnNudge(device: DeviceId, sim: RobotSim, axis: Axis, delta: number): string | null {
  const options = db.devices.get(device)?.config.options;
  const at = sim.state().robot?.position;
  if (!at) return null;
  const next = robotTurnStep(tipAt(at, toolTip(options)), axis, delta);
  return next ? sim.placeAt(flangeAt(next, toolTip(options))) : null;
}

/** One step of a held jog in an arm's tool frame: worked out at the tip, put at the flange. */
function toolNudge(device: DeviceId, sim: RobotSim, axis: Axis, delta: number): string | null {
  const options = db.devices.get(device)?.config.options;
  const at = sim.state().robot?.position;
  if (!at) return null;
  const next = toolStep(tipAt(at, toolTip(options)), axis, delta);
  return next ? sim.placeAt(flangeAt(next, toolTip(options))) : null;
}

const FOLLOW_TICK_MS = 50;

function endFollow(device: DeviceId, reason: ApiError | null) {
  const rt = runtime(device);
  const follow = rt.follow;
  if (!follow) return;
  clearInterval(follow.timer);
  rt.follow = null;
  endedLeases.set(follow.lease.id, reason);
  if (reason) note(device, `Follow stopped: ${reason.message}`);
  if (db.devices.has(device)) publish(device);
}

function followTick(device: DeviceId) {
  const rt = runtime(device);
  const follow = rt.follow;
  if (!follow) return;
  const t = now();
  const sim = rt.sim;
  if (!(sim instanceof RobotSim)) return endFollow(device, { code: "notConnected", message: `${device} is not connected` });
  if (t - follow.lastPulse > JOG_HEARTBEAT_MS) {
    return endFollow(device, { code: "cancelled", message: `no target for ${JOG_HEARTBEAT_MS} ms` });
  }
  if (t - follow.startedAt > JOG_MAX_MS) {
    return endFollow(device, { code: "cancelled", message: `a follow lasts at most ${JOG_MAX_MS / 1000} s` });
  }
  if (!follow.target) return;
  const line = sim.stepToward(follow.target, (follow.feed * FOLLOW_TICK_MS) / 1000);
  if (!line) return;
  pushLog({ device, dir: "tx", text: `${line} F${follow.feed}`, origin: MANUAL, command: null });
  pushLog({ device, dir: "rx", text: "Ok", origin: MANUAL, command: null });
  publish(device);
}

// ───────────────────────────── log ─────────────────────────────

function clearLog(device?: DeviceId) {
  if (!device) {
    db.log.length = 0;
    return;
  }
  for (let i = db.log.length - 1; i >= 0; i -= 1) {
    if (db.log[i].device === device) db.log.splice(i, 1);
  }
}

// ───────────────────────────── the slice ─────────────────────────────

/** Replace the signal table of a PLC or I/O module (the mock's module takes it at once). */
export function replaceSignals(id: DeviceId, table: SignalTable): DeviceInfo {
  const info = need(id);
  if (info.config.kind !== "io") {
    return fail("unsupported", `${info.config.name} has no signal table: only a PLC or I/O module has one`);
  }
  if (info.config.profile === "welder-sim") fail("invalidArgument", "Weld Simulator has a fixed signal table");
  if (db.cell.mode === "autoRunning") fail("busy", "Stop the cell before changing the signals of a device.");
  let clean: SignalTable;
  try {
    clean = cleanTable(table);
  } catch (e) {
    return fail("invalidArgument", isApiError(e) ? e.message : String(e));
  }
  const sim = runtime(id).sim;
  if (sim instanceof IoSim) sim.setTable(clean);
  return publish(id, { config: { ...info.config, options: { ...info.config.options, signals: clean } } });
}

export const devicesMock: DevicesApi = {
  listPorts: async () => mockPorts.map((p) => p.info),
  listProfiles: async () => db.profiles,

  async probe(link) {
    await delay(250);
    return probeNow(link);
  },

  async scanDevices() {
    await delay(350);
    return mockPorts.map((port): DetectedDevice => {
      const link: LinkConfig = { type: "serial", port: port.info.name, baud: 115200 };
      const bound = [...db.devices.values()].find((d) => sameLink(d.config.link, link));
      const base = { port: port.info, device: bound?.config.id ?? null };
      // A port held by one of our own sessions is not probed again.
      if (bound && bound.connection !== "disconnected") return { ...base, probe: null, error: null };
      if (!db.settings.safety.autoProbePorts) return { ...base, probe: null, error: null };
      const found = resolveLink(link, null);
      if (isError(found)) return { ...base, probe: null, error: { code: found.code, message: found.message } };
      return {
        ...base,
        probe: { link, kind: found.kind, profile: found.id, identity: createSim(found).identity() },
        error: null,
      };
    });
  },

  listDevices: async () => [...db.devices.values()],

  async addDevice(device) {
    return add(device);
  },

  async updateDevice(config) {
    const info = need(config.id);
    const profile = findProfile(config.profile);
    if (!profile) return fail("invalidArgument", `there is no profile "${config.profile}"`);
    checkSimulator(config.profile, config.link);
    if ((config.profile === "welder-sim" || info.config.profile === "welder-sim") &&
        (config.profile !== info.config.profile || JSON.stringify(config.options.signals) !== JSON.stringify(welderTable()))) {
      return fail("invalidArgument", "Weld Simulator has a fixed model and signal table");
    }
    const rewired = config.profile !== info.config.profile || !sameLink(config.link, info.config.link);
    if (rewired && info.connection !== "disconnected") {
      return fail("busy", "disconnect the device before changing its model or port");
    }
    const retyped = config.profile !== info.config.profile;
    if (retyped && profile.kind !== info.config.kind && profile.kind !== "generic" && info.config.kind !== "generic") {
      return fail("invalidArgument", `${config.id} is a ${info.config.kind}: remove it and add the other device`);
    }
    if (retyped && config.link.type === "simulated" && config.link.model !== config.profile) {
      return fail("invalidArgument", `${config.id} is a simulated ${config.link.model}: remove it and start a simulator of the other model`);
    }
    const name = config.name.trim() || info.config.name;
    // As the core: what was set for the old model does not carry over to another one.
    let options = retyped
      ? { workspace: null, safeZ: null, endEffector: "none" as const, ...(config.options.signals ? { signals: config.options.signals } : {}) }
      : config.options;
    // As the core: a named tool in use is the tip everything reads.
    try {
      options = withToolInUse(options);
    } catch (e) {
      return fail("invalidArgument", (e as Error).message);
    }
    const same = (key: "tools" | "frames") => JSON.stringify(options[key] ?? []) === JSON.stringify(info.config.options[key] ?? []);
    if (retyped || !same("tools") || !same("frames")) forgetChecks((_, on) => on.includes(config.id));
    const { sim } = runtime(config.id);
    if (sim instanceof RobotSim) sim.workspace = options.workspace ?? null;
    return publish(config.id, { config: { ...config, name, kind: profile.kind, options } });
  },

  async removeDevice(id) {
    remove(id);
    forgetChecks((_, on) => on.includes(id));
  },

  connectDevice: (id) => connect(id),

  // The mock has no USB adapters: each device marked auto-connect is tried on its saved link.
  async connectProjectDevices() {
    const report: DeviceReconnect[] = [];
    for (const info of [...db.devices.values()]) {
      if (!info.config.autoConnect) continue;
      const port = info.config.link.type === "serial" ? info.config.link.port : null;
      const line: DeviceReconnect = { device: info.config.id, port, movedFrom: null, error: null };
      if (info.connection !== "connected") {
        try {
          await connect(info.config.id);
        } catch (e) {
          line.error = toApiError(e);
        }
      }
      report.push(line);
    }
    return report;
  },

  async disconnectDevice(id) {
    return disconnect(id);
  },

  async quickConnect(link, profile) {
    const existing = [...db.devices.values()].find((d) => sameLink(d.config.link, link));
    if (existing) {
      return existing.connection === "connected" ? existing : connect(existing.config.id);
    }
    let profileId = profile;
    if (!profileId) {
      await delay(250);
      profileId = probeNow(link).profile ?? fail("notRecognized", "the device did not say what it is");
    }
    const added = add({ name: null, kind: findProfile(profileId)?.kind ?? "generic", profile: profileId, link });
    try {
      return await connect(added.config.id);
    } catch (e) {
      // Do not leave a device in the project that never connected.
      if (db.devices.has(added.config.id)) remove(added.config.id);
      throw e;
    }
  },

  async reviewElbotHome(device) {
    pendingHome = null;
    const check = reviewHome(device);
    const nonce = String(++nextReview);
    pendingHome = { ...check, device, nonce, expires: now() + 30_000 };
    return nonce;
  },

  async saveElbotHome(device, nonce) {
    const review = pendingHome;
    pendingHome = null;
    if (!review || nonce !== review.nonce || device !== review.device || now() >= review.expires) {
      return fail("confirmRequired", "Review the Elbot pose again");
    }
    const current = reviewHome(device);
    if (review.sim !== current.sim || review.session !== current.session || review.pose !== current.pose) {
      return fail("confirmRequired", "Review the Elbot pose again");
    }
    return submit(device, "M209", MANUAL, undefined, true).done;
  },

  async startDemo(model) {
    const id = model ?? DEFAULT_DEMO_MODEL;
    return devicesMock.quickConnect({ type: "simulated", model: id }, id);
  },

  async sendCommand(device, text) {
    const line = text.trim();
    if (/^Emergency:(Stop|Pause)$/.test(line) && runtime(device).sim) {
      // The firmware stop must not wait behind the queue.
      need(device);
      halt(device, "cancelled by Stop", true);
      const at = now();
      const record: CommandRecord = {
        id: db.nextCommandId++,
        device,
        text: line,
        origin: MANUAL,
        state: "done",
        replies: [],
        error: null,
        queuedAt: at,
        sentAt: at,
        finishedAt: at,
      };
      db.commands.set(record.id, record);
      emit({ kind: "command", command: record });
      return record.id;
    }
    return submit(device, text, MANUAL, undefined, true).id;
  },

  async sendCommandWait(device, text, timeoutMs) {
    return submit(device, text, MANUAL, timeoutMs, true).done;
  },

  async commandStatus(id) {
    return db.commands.get(id) ?? fail("notFound", `there is no command ${id}`);
  },

  async deviceAction(device, request): Promise<ActionOutcome> {
    const sim = guardManual(device, request);
    let action = request;
    // A step in an arm's tool frame is a move of the tip to the pose it ends at, like the core's.
    if (action.type === "toolJog" || action.type === "frameJog") {
      const options = db.devices.get(device)?.config.options;
      const at = sim instanceof RobotSim ? sim.state().robot?.position : null;
      if (!(sim instanceof RobotSim) || !isArmConfig(need(device).config)) {
        return fail("unsupported", `${device} has no tool frame to jog in`);
      }
      const tip = at && tipAt(at, toolTip(options));
      const frameName = action.type === "frameJog" ? action.frame : null;
      const frame = options?.frames?.find(f => f.name === frameName);
      const to = !tip ? null : action.type === "frameJog"
        ? frame && workStep(tip, frame, action.axis, action.distance)
        : toolStep(tip, action.axis, action.distance);
      if (!to) return fail("invalidArgument", "the app needs to know how the tool is turned to jog it");
      action = {
        type: "moveTo",
        target: { x: to.x, y: to.y, z: to.z, w: to.w, u: to.u, v: to.v },
        relative: false,
        motion: { feed: action.feed ?? db.settings.jog.feed },
      };
    }
    // A click turning an arm goes about the robot's axes through the tip, as in the core.
    if (action.type === "jog" && isTurn(action.axis) && sim instanceof RobotSim && sim.isArm()) {
      const options = db.devices.get(device)?.config.options;
      const at = sim.state().robot?.position;
      const to = at ? robotTurnStep(tipAt(at, toolTip(options)), action.axis, action.distance) : null;
      if (!to) return fail("invalidArgument", "the app needs to know how the tool is turned to jog it");
      action = {
        type: "moveTo",
        target: { x: to.x, y: to.y, z: to.z, w: to.w, u: to.u, v: to.v },
        relative: false,
        motion: { feed: action.feed ?? db.settings.jog.feed },
      };
    }
    let lines: string[];
    try {
      lines = sim.lines(action, { jogFeed: db.settings.jog.feed, cautious: db.settings.safety.cautiousMotion });
    } catch (e) {
      if (isApiError(e)) return fail(e.code, e.message);
      throw e;
    }
    // Check every line before sending the first, so an action is never half done.
    let resumed = false;
    for (const line of lines) {
      if (line === "Emergency:Resume") resumed = true;
      const problem = sim.precheck(line, db.settings.safety.requireHome, resumed);
      if (problem) {
        note(device, problem.message, "error", MANUAL);
        return fail(problem.code, problem.message);
      }
    }
    const commands: CommandRecord[] = [];
    for (const line of lines) {
      commands.push(await submit(device, line, MANUAL).done);
    }
    return { commands, device: need(device) };
  },

  async jogStart(request) {
    const sim = guardManual(request.device);
    const rt = runtime(request.device);
    if (!(sim instanceof RobotSim)) return fail("unsupported", "only robots can be jogged");
    if (request.direction !== 1 && request.direction !== -1) {
      return fail("invalidArgument", "direction must be +1 or -1");
    }
    if (sim.isStopped()) return fail("stopped", `${request.device} is stopped; home it to continue`);
    if (db.settings.safety.requireHome && !sim.isHomed()) {
      return fail("notHomed", `${request.device} is not homed`);
    }
    if (rt.inFlight || rt.queue.length) return fail("busy", `${request.device} is still executing a command`);
    if (request.toolFrame && !isArmConfig(need(request.device).config)) {
      return fail("unsupported", `${request.device} does not jog in its tool's frame`);
    }
    if (request.joint != null && !sim.jointNudge(request.joint, 0)) {
      return fail("unsupported", `${request.device} does not jog joint ${request.joint}`);
    }
    if (rt.hold) endHold(request.device, null);
    const lease: JogLease = {
      id: nextLease++,
      device: request.device,
      heartbeatMs: JOG_HEARTBEAT_MS,
      maxMs: JOG_MAX_MS,
    };
    const t = now();
    rt.hold = {
      lease,
      axis: request.axis,
      joint: request.joint ?? null,
      toolFrame: request.toolFrame === true && request.joint == null,
      direction: request.direction,
      // A joint turns at 10°/s unless asked otherwise, as in the core.
      feed: Math.max(1, request.feed ?? (request.joint != null ? 10 : db.settings.jog.feed)),
      startedAt: t,
      lastPulse: t,
      timer: setInterval(() => holdTick(request.device), JOG_TICK_MS),
    };
    holdTick(request.device);
    return lease;
  },

  async jogPulse(lease) {
    for (const rt of runtimes.values()) {
      if (rt.hold?.lease.id === lease) {
        rt.hold.lastPulse = now();
        return;
      }
    }
    const reason = endedLeases.get(lease);
    if (reason) return fail(reason.code, reason.message);
    return fail("notFound", `there is no jog lease ${lease}`);
  },

  async jogStop(lease) {
    for (const [device, rt] of runtimes) {
      if (rt.hold?.lease.id === lease) endHold(device, null);
    }
  },

  async followStart(request) {
    const sim = guardManual(request.device);
    const rt = runtime(request.device);
    if (!(sim instanceof RobotSim)) return fail("unsupported", "only robots can follow the mouse");
    if (request.feed != null && !(request.feed > 0)) return fail("invalidArgument", "the follow speed must be positive");
    if (sim.isStopped()) return fail("stopped", `${request.device} is stopped; home it to continue`);
    if (!sim.isHomed()) return fail("notHomed", `${request.device} must be homed to follow the mouse`);
    if (rt.inFlight || rt.queue.length) return fail("busy", `${request.device} is still executing a command`);
    if (rt.hold) endHold(request.device, null);
    if (rt.follow) endFollow(request.device, null);
    const lease: JogLease = { id: nextLease++, device: request.device, heartbeatMs: JOG_HEARTBEAT_MS, maxMs: JOG_MAX_MS };
    const t = now();
    rt.follow = {
      lease,
      feed: Math.max(1, request.feed ?? db.settings.jog.feed),
      target: null,
      startedAt: t,
      lastPulse: t,
      timer: setInterval(() => followTick(request.device), FOLLOW_TICK_MS),
    };
    return lease;
  },

  async followTarget(lease, target) {
    if (![target.x, target.y, target.z].every(Number.isFinite)) {
      return fail("invalidArgument", "the follow target must be numbers");
    }
    for (const rt of runtimes.values()) {
      if (rt.follow?.lease.id === lease) {
        rt.follow.lastPulse = now();
        rt.follow.target = { ...target };
        return;
      }
    }
    const reason = endedLeases.get(lease);
    if (reason) return fail(reason.code, reason.message);
    return fail("notFound", `there is no follow lease ${lease}`);
  },

  async followStop(lease) {
    for (const [device, rt] of runtimes) {
      if (rt.follow?.lease.id === lease) endFollow(device, null);
    }
  },

  async stopDevice(device) {
    need(device);
    halt(device, "cancelled by Stop", true);
  },

  async stopAll() {
    noteStop(null, "app", true);
    // Signal the runners before halt rejects their in-flight commands. Otherwise
    // an intentional STOP races the rejection and appears as a program failure.
    const stopping = stopAllPrograms();
    for (const id of db.devices.keys()) halt(id, "cancelled by Stop", true);
    await stopping;
  },

  async logQuery(query) {
    const needle = query.contains?.toLowerCase();
    const matching = db.log.filter(
      (line) =>
        (query.device == null || line.device === query.device) &&
        (query.afterSeq == null || line.seq > query.afterSeq) &&
        (query.beforeSeq == null || line.seq < query.beforeSeq) &&
        (!needle || line.text.toLowerCase().includes(needle)),
    );
    const limit = query.limit && query.limit > 0 ? query.limit : 500;
    const hasMore = matching.length > limit;
    // Forward paging returns the oldest lines after `afterSeq`, otherwise the newest.
    const lines = query.afterSeq != null ? matching.slice(0, limit) : matching.slice(-limit);
    return { lines, hasMore };
  },

  async logClear(device) {
    clearLog(device);
  },

  cellState: async () => db.cell,

  async cellResetFault(confirmSafe) {
    if (!confirmSafe) return fail("confirmRequired", "the operator has to confirm that the cell is safe");
    if (db.cell.mode !== "faulted") return db.cell;
    if (db.cell.quarantined.length) {
      return fail("quarantined", `reconnect ${db.cell.quarantined.join(", ")} before resetting the fault`);
    }
    ensureUnlocked();
    setCell({ ...db.cell, mode: "ready", fault: null, quarantined: [], running: [] });
    note(null, "Fault reset by the operator");
    return db.cell;
  },

  async cellRecoverDevice(id) {
    const info = need(id);
    const faulted = db.cell.mode === "faulted";
    if (faulted) setCell({ ...db.cell, mode: "recovering" });
    try {
      if (info.connection !== "disconnected") disconnect(id);
      return await connect(id);
    } finally {
      if (faulted && db.cell.mode === "recovering") setCell({ ...db.cell, mode: "faulted" });
    }
  },
};

// ───────────────────────────── dev helpers & demo ─────────────────────────────

function firstConnected(): DeviceId | undefined {
  return [...db.devices.values()].find((d) => d.connection === "connected")?.config.id;
}

function announcePorts() {
  emit({ kind: "ports", ports: mockPorts.map((p) => p.info) });
}

export const mockDevTools = {
  /** Put the cell into `faulted` with a quarantined device (default: the first connected). */
  fault(id?: DeviceId) {
    const device = id ?? firstConnected() ?? [...db.devices.keys()][0];
    if (!device) return "no device to fault: connect one first";
    raiseFault(
      {
        code: "timeout",
        message: `${device} did not answer "G01 X0 Y0 Z-320" within ${db.settings.safety.commandTimeoutMs} ms`,
        device,
        program: null,
        at: now(),
      },
      [device],
    );
    return db.cell;
  },
  /** Drop the link of a device as if the cable was pulled. */
  lose(id?: DeviceId) {
    const device = id ?? firstConnected();
    if (!device) return "no connected device";
    const busy = Boolean(runtime(device).inFlight);
    const error: ApiError = { code: "disconnected", message: `the link to ${device} dropped` };
    teardown(device, error.message);
    const info = need(device);
    publish(device, {
      connection: "lost",
      lastError: error,
      queue: { ...info.queue, quarantined: true, quarantineReason: error.message },
    });
    note(device, "Connection lost", "error");
    if (busy) raiseFault({ code: "disconnected", message: error.message, device, program: null, at: now() }, [device]);
    return need(device);
  },
  /** Pretend a program is running (or not), to see manual control blocked. */
  auto(on = true) {
    if (db.cell.mode === "faulted") return "reset the fault first";
    setCell({ ...db.cell, mode: on ? "autoRunning" : "ready", running: on ? ["demo"] : [] });
    return db.cell;
  },
  plug(what: string = "x-conveyor") {
    const port = plugPort(what);
    announcePorts();
    return port.info;
  },
  unplug(name?: string) {
    const port = unplugPort(name);
    announcePorts();
    return port?.info ?? "no such port";
  },
  db,
};

/** `?demo=1`: a connected, homed simulated Delta X 3 is there from the first snapshot. */
function seedDemo() {
  if (db.devices.size) return;
  const info = add({
    name: null,
    kind: "robot",
    profile: DEFAULT_DEMO_MODEL,
    link: { type: "simulated", model: DEFAULT_DEMO_MODEL },
  });
  const id = info.config.id;
  const sim = createSim(profileOf(info.config));
  runtime(id).sim = sim;
  // These lines are history from before anyone listened: stored for `logQuery`, not emitted
  // (an emitted copy would reach the UI a second time, after its first snapshot).
  const past = (dir: LogLine["dir"], text: string, origin: CommandOrigin | null) => {
    db.log.push({ seq: db.nextSeq++, ts: now(), device: id, dir, text, origin, command: null });
  };
  const run = (text: string, origin: CommandOrigin) => {
    past("tx", text, origin);
    for (const reply of sim.exec(text).finish().replies) past("rx", reply, origin);
  };
  past("info", `Opening ${describeLink(info.config.link)}`, null);
  for (const line of sim.handshake()) run(line, SYSTEM);
  past("info", "Connected: Delta X 3, firmware 1.08", null);
  const home = sim.lines({ type: "home" }, { jogFeed: db.settings.jog.feed, cautious: db.settings.safety.cautiousMotion });
  for (const line of home) run(line, MANUAL);
  publish(id, { connection: "connected", identity: sim.identity() });
}

if (typeof window !== "undefined") {
  const host = window as unknown as { __mock?: Record<string, unknown> };
  host.__mock = Object.assign(host.__mock ?? {}, mockDevTools);
  // After a hot reload the runtimes are gone: nothing can still be connected.
  for (const [id, info] of db.devices) {
    if (info.connection !== "disconnected" && !runtimes.get(id)?.sim) {
      publish(id, { connection: "disconnected" });
    }
  }
  const demo = new URLSearchParams(window.location.search).get("demo");
  if (demo !== null && demo !== "0") seedDemo();
}
