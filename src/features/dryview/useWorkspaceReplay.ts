// OWNER: ui-dryview.
import { useMemo } from "react";
import type { DeviceId } from "../../api/types";
import { hitCount, playbackOf, sampleAt } from "./model";
import { useDryView, type DryShown } from "./store";

export function workspaceReplay(shown: DryShown | null, id: DeviceId) {
  const playback = shown && playbackOf(shown.report, id);
  // A multi-robot report may share a cell, but the torch belongs only to the selected arm.
  const scene = shown?.scene;
  const load = playback && scene && (!scene.weld || shown.device === id)
    ? { scene, path: playback.points }
    : null;
  return { playback, load };
}

export function useWorkspaceReplay(id: DeviceId, visible: boolean) {
  const shown = useDryView((s) => visible ? s.shown : null);
  const dryAt = useDryView((s) => visible ? s.at : 0);
  const { playback, load } = useMemo(() => workspaceReplay(shown, id), [shown, id]);
  const sample = playback ? sampleAt(playback, dryAt) : null;
  // Keep markers between frames, never between reports with coincident hit times.
  const count = playback ? hitCount(playback, dryAt) : 0;
  const played = useMemo(
    () => playback && { path: playback.points, hits: playback.collisions.slice(0, count) },
    [playback, count],
  );
  return { dryAt, playback, sample, played, load };
}
