// Non-reactive ring buffers for high-volume streams: the device log and script output.
// They fill even when no panel is mounted; components re-render via `useRing`.
// OWNER: lead (contract).

import { useSyncExternalStore } from "react";
import type { LogLine, ProgramId, WorkerOutput } from "../api/types";

export class Ring<T> {
  private items: T[] = [];
  private version = 0;
  private dirty = false;
  private listeners = new Set<() => void>();

  constructor(private capacity: number) {}

  push(item: T) {
    this.items.push(item);
    if (this.items.length > this.capacity * 1.25) {
      this.items.splice(0, this.items.length - this.capacity);
    }
    this.dirty = true;
  }

  reset(items: T[]) {
    this.items = items.slice(-this.capacity);
    this.dirty = true;
    this.flush();
  }

  clear() {
    this.reset([]);
  }

  /** The live array: treat as read-only, and re-read after every version change. */
  all(): readonly T[] {
    return this.items;
  }

  /** Notify subscribers once if anything was pushed since the last flush. */
  flush() {
    if (!this.dirty) return;
    this.dirty = false;
    this.version++;
    this.listeners.forEach((l) => l());
  }

  subscribe = (listener: () => void) => {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  };

  getVersion = () => this.version;
}

/** Re-render when the ring changes; returns its version (use as a memo dependency). */
export function useRing<T>(ring: Ring<T>): number {
  return useSyncExternalStore(ring.subscribe, ring.getVersion, ring.getVersion);
}

/** Every device's TX/RX/info lines, oldest first. Filter by `line.device` in the view. */
export const logBuffer = new Ring<LogLine>(20_000);

const outputs = new Map<ProgramId, Ring<WorkerOutput>>();

/** Script output of one program (PRINT lines, runtime notes). */
export function outputBuffer(program: ProgramId): Ring<WorkerOutput> {
  let ring = outputs.get(program);
  if (!ring) {
    ring = new Ring<WorkerOutput>(5_000);
    outputs.set(program, ring);
  }
  return ring;
}

export function flushBuffers() {
  logBuffer.flush();
  outputs.forEach((ring) => ring.flush());
}
