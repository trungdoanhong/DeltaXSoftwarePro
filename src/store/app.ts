// Reactive snapshot of the core's state, kept current by the event loop.
// High-volume streams (device log, script output) are NOT here — see buffers.ts.
// OWNER: lead (contract).

import { create } from "zustand";
import type {
  ApiError,
  AppInfo,
  CellState,
  CoreEvent,
  DeviceId,
  DeviceInfo,
  McpActivity,
  McpStatus,
  OperatorSetup,
  PortInfo,
  ProfileInfo,
  ProgramId,
  ProgramMeta,
  ProjectInfo,
  Settings,
  VarEntry,
  VisionState,
  WorkerInfo,
} from "../api/types";

export interface AppState {
  /** False until the first snapshot is loaded. */
  ready: boolean;
  appInfo: AppInfo | null;
  settings: Settings | null;
  project: ProjectInfo | null;
  profiles: ProfileInfo[];
  ports: PortInfo[];
  devices: Record<DeviceId, DeviceInfo>;
  /** Device ids in creation order. */
  deviceOrder: DeviceId[];
  cell: CellState;
  programs: Record<ProgramId, ProgramMeta>;
  workers: Record<ProgramId, WorkerInfo>;
  vars: Record<string, VarEntry>;
  /** What the operator screen of the open project shows. */
  operator: OperatorSetup | null;
  /** Vision's jobs, calibrations and cameras; null until first read (`store/vision.ts`). */
  vision: VisionState | null;
  /** Why they could not be read, when the last try failed. */
  visionError: ApiError | null;
  mcp: McpStatus | null;
  /** Most recent AI tool calls, newest last (max 50). */
  mcpActivity: McpActivity[];
}

export const emptyCell: CellState = { mode: "ready", fault: null, quarantined: [], running: [] };

export const useApp = create<AppState>(() => ({
  ready: false,
  appInfo: null,
  settings: null,
  project: null,
  profiles: [],
  ports: [],
  devices: {},
  deviceOrder: [],
  cell: emptyCell,
  programs: {},
  workers: {},
  vars: {},
  operator: null,
  vision: null,
  visionError: null,
  mcp: null,
  mcpActivity: [],
}));

function without<T>(record: Record<string, T>, key: string): Record<string, T> {
  if (!(key in record)) return record;
  const next = { ...record };
  delete next[key];
  return next;
}

function reduce(state: AppState, e: CoreEvent): AppState {
  switch (e.kind) {
    case "ports":
      return { ...state, ports: e.ports };
    case "device": {
      const id = e.device.config.id;
      return {
        ...state,
        devices: { ...state.devices, [id]: e.device },
        deviceOrder: state.deviceOrder.includes(id) ? state.deviceOrder : [...state.deviceOrder, id],
      };
    }
    case "deviceRemoved":
      return {
        ...state,
        devices: without(state.devices, e.id),
        deviceOrder: state.deviceOrder.filter((d) => d !== e.id),
      };
    case "cell":
      return { ...state, cell: e.cell };
    case "worker":
      return { ...state, workers: { ...state.workers, [e.worker.program]: e.worker } };
    case "program":
      return { ...state, programs: { ...state.programs, [e.program.id]: e.program } };
    case "programRemoved":
      return {
        ...state,
        programs: without(state.programs, e.id),
        workers: without(state.workers, e.id),
      };
    case "vars": {
      const vars = { ...state.vars };
      for (const name of e.removed) delete vars[name];
      for (const entry of e.changed) vars[entry.name] = entry;
      return { ...state, vars };
    }
    case "project":
      // Another project's jobs say nothing about this one.
      if (state.project?.path !== e.project.path) state = { ...state, vision: null, visionError: null };
      return { ...state, project: e.project };
    case "settings":
      return { ...state, settings: e.settings };
    case "mcpStatus":
      return { ...state, mcp: e.status };
    case "mcpActivity":
      return { ...state, mcpActivity: [...state.mcpActivity, e.activity].slice(-50) };
    default:
      // log, command, workerOutput: not kept in the reactive store.
      return state;
  }
}

/** Fold a batch of core events into the store with a single update. */
export function applyEvents(batch: CoreEvent[]) {
  useApp.setState((state) => batch.reduce(reduce, state));
}

// ── selectors ──

/** The devices of the project, in the order they were added. */
export function deviceList(s: Pick<AppState, "devices" | "deviceOrder">): DeviceInfo[] {
  return s.deviceOrder.map((id) => s.devices[id]).filter(Boolean);
}

export function useDevices(): DeviceInfo[] {
  const devices = useApp((s) => s.devices);
  const deviceOrder = useApp((s) => s.deviceOrder);
  return deviceList({ devices, deviceOrder });
}

export function useDevice(id: DeviceId | null | undefined): DeviceInfo | undefined {
  return useApp((s) => (id ? s.devices[id] : undefined));
}

export function useProfile(id: string | null | undefined): ProfileInfo | undefined {
  return useApp((s) => (id ? s.profiles.find((p) => p.id === id) : undefined));
}
