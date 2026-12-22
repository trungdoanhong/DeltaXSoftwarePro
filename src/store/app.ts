// Reactive snapshot of the core's state, kept current by the event loop.
// High-volume streams (device log, script output) are NOT here — see buffers.ts.
// OWNER: lead (contract).

import { create } from "zustand";
import type {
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

export function useDevices(): DeviceInfo[] {
  const devices = useApp((s) => s.devices);
  const order = useApp((s) => s.deviceOrder);
  return order.map((id) => devices[id]).filter(Boolean);
}

/** Control and its dock layout must follow the same selection, including on removal. */
export function selectedDevice(s: AppState, active: DeviceId | null | undefined) {
  return (active ? s.devices[active] : undefined) ?? s.devices[s.deviceOrder[0]];
}

export function useDevice(id: DeviceId | null | undefined): DeviceInfo | undefined {
  return useApp((s) => (id ? s.devices[id] : undefined));
}

export function useProfile(id: string | null | undefined): ProfileInfo | undefined {
  return useApp((s) => (id ? s.profiles.find((p) => p.id === id) : undefined));
}
