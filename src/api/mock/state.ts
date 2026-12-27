// Shared state of the in-browser mock backend. The slices (devices.ts, programs.ts,
// project.ts, vision.ts) read and write `db` and call `emit` — exactly like the real core's modules
// share the bus. OWNER: lead (contract). Slices are owned by the UI agents.

import type { Api } from "../commands";
import type {
  ApiError,
  CellState,
  CommandRecord,
  CoreEvent,
  DeviceInfo,
  ErrorCode,
  LogLine,
  McpStatus,
  ProfileInfo,
  ProgramDoc,
  ProjectInfo,
  Settings,
  VarEntry,
  WorkerInfo,
} from "../types";

// ── which slice implements which part of the Api (the union must cover everything) ──

export type DeviceKeys =
  | "listPorts" | "listProfiles" | "probe" | "scanDevices"
  | "listDevices" | "addDevice" | "updateDevice" | "removeDevice"
  | "connectDevice" | "disconnectDevice" | "quickConnect" | "startDemo" | "connectProjectDevices"
  | "reviewElbotHome" | "saveElbotHome"
  | "sendCommand" | "sendCommandWait" | "commandStatus" | "deviceAction"
  | "jogStart" | "jogPulse" | "jogStop" | "followStart" | "followTarget" | "followStop"
  | "stopDevice" | "stopAll"
  | "logQuery" | "logClear" | "cellState" | "cellResetFault" | "cellRecoverDevice";

export type ProgramKeys =
  | "gscriptValidate" | "dryRun" | "gscriptReference"
  | "listPrograms" | "getProgram" | "createProgram" | "importProgram" | "saveProgram"
  | "setProgramCheck" | "setProgramDevice" | "renameProgram" | "deleteProgram"
  | "listWorkers" | "runProgram" | "finishProgram" | "stopProgram" | "stopAllPrograms"
  | "projectStartList" | "setProjectStartList" | "runProject"
  | "listVars" | "setVar" | "renamePoint" | "deleteVar";

export type ProjectKeys =
  | "appInfo" | "checkUpdate" | "installUpdate" | "getSettings" | "setSettings"
  | "mcpStatus" | "mcpSetEnabled" | "mcpSetAllowControl" | "mcpSetPort" | "mcpRegenerateToken" | "mcpTools"
  | "projectInfo" | "recentProjects" | "newProject" | "openProject" | "renameProject" | "exportProject"
  | "getLayout" | "setLayout"
  | "pickFiles" | "pickFolder" | "pickSaveFile" | "revealPath" | "openExternal";

export type VisionKeys =
  | "visionHome" | "exportHomeBoard" | "visionState" | "visionDetectors" | "visionAllowDetector" | "visionCreateDetector" | "visionSaveDetectorSample" | "visionRunDetector" | "visionSaveJob" | "visionDeleteJob" | "visionSetCalibration"
  | "visionFrame" | "visionTeach" | "visionLearnCheck" | "visionAddKindExample" | "visionTrainKinds" | "visionPracticeLayout" | "visionDetect" | "visionPractice" | "visionDepthPoint"
  | "visionFindBoard" | "visionPracticeBoard" | "visionMeasureBelt" | "visionBeltPosition" | "trackedObjects" | "cellLayout" | "practiceWorld" | "practiceWorldReset"
  | "visionFindCameras" | "visionSetCameraSettings" | "visionCameraTakeAddress" | "visionStepFolder"
  | "visionAddPracticePart" | "visionRemovePracticePart" | "visionPracticePartFile" | "visionPracticePartTop";

export type OperatorKeys =
  | "operatorSetup" | "setOperatorSetup" | "setOperatorPin" | "checkOperatorPin"
  | "operatorSelectProduct" | "operatorRun" | "operatorStop" | "operatorSetValue";

export type ProductionKeys =
  | "productionSetup" | "setProductionSetup" | "productionReport" | "productionFindParts" | "productionPicture"
  | "exportProduction" | "clearProduction";

export type PhoneKeys =
  | "phoneLinkOpen" | "phoneLinkClose" | "phoneOfferTake" | "phoneAnswerPut" | "phonePose"
  | "phoneCameraTeach" | "phoneCameras" | "phoneCameraForget" | "phoneSheetSvg";

export type LineKeys = "lineSetup" | "setLineSetup" | "lineStatus" | "fileProblems" | "fileProblemSeen" | "setLineSettings" | "setDeviceSignals";

export type PluginKeys =
  | "pluginList" | "pluginInspect" | "pluginInstall" | "pluginSetEnabled" | "pluginUninstall" | "pluginCall" | "pluginFrame"
  | "pluginStore" | "pluginStoreInspect" | "pluginStoreInstall" | "pluginSetControl" | "pluginSetDeveloperMode";

export type DevicesApi = Pick<Api, DeviceKeys>;
export type LineApi = Pick<Api, LineKeys>;
export type PhoneApi = Pick<Api, PhoneKeys>;
export type PluginsApi = Pick<Api, PluginKeys>;
export type ProductionApi = Pick<Api, ProductionKeys>;
export type OperatorApi = Pick<Api, OperatorKeys>;
export type VisionApi = Pick<Api, VisionKeys>;
export type ProgramsApi = Pick<Api, ProgramKeys>;
export type ProjectApi = Pick<Api, ProjectKeys>;

// ── events: batched like the real shell does (one batch per animation frame) ──

type Listener = (batch: CoreEvent[]) => void;
const listeners = new Set<Listener>();
let pending: CoreEvent[] = [];
let scheduled = false;

export function emit(event: CoreEvent) {
  pending.push(event);
  if (scheduled) return;
  scheduled = true;
  setTimeout(() => {
    scheduled = false;
    const batch = pending;
    pending = [];
    listeners.forEach((l) => l(batch));
  }, 16);
}

export function subscribe(listener: Listener): () => void {
  listeners.add(listener);
  return () => listeners.delete(listener);
}

// ── helpers ──

/** Reject like the core does. */
export function fail(code: ErrorCode, message: string): never {
  const error: ApiError = { code, message };
  throw error;
}

export const delay = (ms: number) => new Promise<void>((resolve) => setTimeout(resolve, ms));
export const now = () => Date.now();

/** Placeholder for a mock method that is not written yet. */
export function notImplemented(name: string) {
  return async (): Promise<never> => fail("unsupported", `mock backend: ${name} is not implemented yet`);
}

export function defaultSettings(): Settings {
  return {
    language: "en",
    theme: "system",
    safety: {
      requireHome: true,
      cautiousMotion: true,
      commandTimeoutMs: 5000,
      motionTimeoutMs: 60000,
      autoProbePorts: true,
      limitSpeed: false,
      speedLimit: 50,
    },
    jog: { steps: [0.1, 1, 5, 10, 50], step: 5, feed: 100, holdFeed: 20 },
    console: { timestamps: true, showSystem: false },
    mcp: { enabled: false, allowControl: false, port: 38440 },
    line: { plcDoor: false, plcPort: 1502, plcOnlyFrom: null },
    remote: { enabled: false, port: 8787 },
    updates: { autoCheck: true },
    safetyIntroDone: false,
    plugins: { developerMode: false },
  };
}

// ── the in-memory "core" ──

export const db = {
  settings: defaultSettings(),
  project: {
    name: "Default",
    path: "/mock/Documents/Delta X Software Pro/Default",
    isDefault: true,
    createdAt: now(),
    updatedAt: now(),
  } as ProjectInfo,
  profiles: [] as ProfileInfo[],
  devices: new Map<string, DeviceInfo>(),
  programs: new Map<string, ProgramDoc>(),
  workers: new Map<string, WorkerInfo>(),
  vars: new Map<string, VarEntry>(),
  cell: { mode: "ready", fault: null, quarantined: [], running: [] } as CellState,
  log: [] as LogLine[],
  commands: new Map<number, CommandRecord>(),
  layout: null as unknown,
  mcp: {
    enabled: false,
    running: false,
    allowControl: false,
    port: 38440,
    url: null,
    token: null,
    clientConfig: null,
    lastError: null,
  } as McpStatus,
  nextSeq: 1,
  nextCommandId: 1,
};

/** Append a line to the mock device log and emit it. */
export function pushLog(line: Omit<LogLine, "seq" | "ts">) {
  const full: LogLine = { ...line, seq: db.nextSeq++, ts: now() };
  db.log.push(full);
  if (db.log.length > 5000) db.log.splice(0, db.log.length - 5000);
  emit({ kind: "log", line: full });
}
