// A visual selection never resolves ambiguity. Compare absolute readings,
// including the turn of J6, only under the explicit simulated error bound.
import { spec } from "../../../shared/vision/boards";
import type { HomeObservation } from "../../api/types";

export const BOUND = 15;

function valid(q: number[]) {
  return q.length === 6 && q.every(Number.isFinite);
}

export function review(frame: HomeObservation, bounded: boolean, selected: number) {
  const measured = frame.quality === "measured" && frame.flange && valid(frame.flange) &&
    frame.boards.length === 2 && frame.boards.every((board) => board.length === (spec.grid - 1) ** 2) &&
    frame.rmsPx != null && Number.isFinite(frame.rmsPx) &&
    valid(frame.reported) && frame.candidates.every(valid);
  const choices = measured ? frame.candidates.map((q, index) => ({
    q, index, delta: q.map((v, j) => v - frame.reported[j]),
  })).filter(({ delta }) => !bounded || delta.every((v) => Math.abs(v) <= BOUND)) : [];
  const preview = choices.find((item) => item.index === selected) ?? choices[0];
  return { choices, preview, unique: bounded && choices.length === 1 };
}
