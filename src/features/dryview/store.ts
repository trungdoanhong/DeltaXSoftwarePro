// The dry run shown in the workspace view: which report, the time being shown, whether it
// plays and how fast. One clock for the whole window, so two views of it never play it twice
// as fast. Nothing here talks to a device.
// OWNER: ui-dryview.
import { create } from "zustand";
import type { DeviceId, DryRunReport, ProgramId } from "../../api/types";
import type { DryScene } from "./load";
import { playbackOf } from "./model";
import { weldTrack } from "./weld";

export interface DryShown {
  report: DryRunReport;
  program: ProgramId;
  programName: string;
  /** The robot it was opened for. */
  device: DeviceId;
  /** What a plugin's try has around it and carries (its pallet, its parts); drawn in the 3D view. */
  scene?: DryScene | null;
}

export type DrySpeed = 0.5 | 1 | 2;

interface DryViewState {
  shown: DryShown | null;
  /** The time shown, ms from the start of the run. */
  at: number;
  playing: boolean;
  speed: DrySpeed;
}

export const useDryView = create<DryViewState>(() => ({ shown: null, at: 0, playing: false, speed: 1 }));

/** How long the shown run lasts: its longest robot path, or the simulated time. */
export function shownDurationMs(shown: DryShown | null): number {
  if (!shown) return 0;
  let ms = shown.report.simulatedMs;
  for (const d of shown.report.devices) ms = Math.max(ms, playbackOf(shown.report, d.id)?.durationMs ?? 0);
  return ms;
}

// ── the clock ──

let frame: number | null = null;
let lastNow = 0;

const now = () => globalThis.performance?.now() ?? Date.now();

function schedule(step: () => void): number {
  return globalThis.requestAnimationFrame ? globalThis.requestAnimationFrame(step) : (setTimeout(step, 16) as unknown as number);
}

function cancel(id: number) {
  if (globalThis.cancelAnimationFrame) globalThis.cancelAnimationFrame(id);
  else clearTimeout(id);
}

function tick() {
  frame = null;
  const s = useDryView.getState();
  if (!s.playing || !s.shown) return;
  const t = now();
  const end = shownDurationMs(s.shown);
  const at = Math.min(end, s.at + (t - lastNow) * s.speed);
  lastNow = t;
  if (at >= end) {
    useDryView.setState({ at: end, playing: false });
    return;
  }
  useDryView.setState({ at });
  frame = schedule(tick);
}

function startClock() {
  if (frame !== null) return;
  lastNow = now();
  frame = schedule(tick);
}

function stopClock() {
  if (frame !== null) cancel(frame);
  frame = null;
}

export const dryView = {
  /** Open a successful weld at the seam. The full approach stays on the timeline. */
  show(shown: DryShown) {
    stopClock();
    const { report, scene, device } = shown;
    const pass = scene?.weld;
    const pb = pass && report.verdict === "completed" && !report.collisions?.length ? playbackOf(report, device) : null;
    const at = pass && pb ? weldTrack(pass, pb.points)?.from ?? 0 : 0;
    useDryView.setState({ shown, at, playing: true });
    startClock();
  },
  close() {
    stopClock();
    useDryView.setState({ shown: null, at: 0, playing: false });
  },
  setAt(ms: number) {
    const end = shownDurationMs(useDryView.getState().shown);
    useDryView.setState({ at: Math.min(Math.max(Number.isFinite(ms) ? ms : 0, 0), end) });
  },
  /** Play (from the start again when at the end) or pause. */
  setPlaying(on: boolean) {
    const s = useDryView.getState();
    if (!on || !s.shown) {
      stopClock();
      useDryView.setState({ playing: false });
      return;
    }
    const end = shownDurationMs(s.shown);
    useDryView.setState({ playing: true, at: s.at >= end ? 0 : s.at });
    startClock();
  },
  setSpeed(speed: DrySpeed) {
    useDryView.setState({ speed });
  },
};
