// Measuring the belt with the camera until the user stops: one short measurement after the
// other, added up. Each part followed counts once, so a round with many parts weighs more.
// OWNER: ui-vision.
import type { BeltMeasurement } from "../../api/types";

export interface MeasureTotal {
  /** Rounds that followed at least one moving part. */
  rounds: number;
  /** Parts followed in those rounds. */
  parts: number;
  /** Time those rounds watched the belt, s. */
  seconds: number;
  /** Velocity × parts, summed: the average is this over `parts`. */
  sum: [number, number];
  /** The speed of each round, mm/s. */
  speeds: number[];
}

export const NO_TOTAL: MeasureTotal = { rounds: 0, parts: 0, seconds: 0, sum: [0, 0], speeds: [] };

/** Below this a round saw nothing move, mm/s. */
export const STILL_MM_S = 0.5;

/** `total` with one more round. A round that followed nothing moving adds nothing. */
export function addRound(total: MeasureTotal, round: BeltMeasurement): MeasureTotal {
  const parts = Math.max(0, Math.round(round.tracks));
  if (parts === 0 || !(round.speed >= STILL_MM_S) || !round.velocity.every(Number.isFinite)) {
    return total;
  }
  return {
    rounds: total.rounds + 1,
    parts: total.parts + parts,
    seconds: total.seconds + (Number.isFinite(round.seconds) ? round.seconds : 0),
    sum: [total.sum[0] + round.velocity[0] * parts, total.sum[1] + round.velocity[1] * parts],
    speeds: [...total.speeds, round.speed],
  };
}

/** The average velocity over every part followed; `null` before the first. */
export function averageVelocity(total: MeasureTotal): [number, number] | null {
  if (total.parts === 0) {
    return null;
  }
  return [total.sum[0] / total.parts, total.sum[1] / total.parts];
}

/** Slowest and fastest round, mm/s; `null` before the first. */
export function roundRange(total: MeasureTotal): [number, number] | null {
  if (total.speeds.length === 0) {
    return null;
  }
  return [Math.min(...total.speeds), Math.max(...total.speeds)];
}

/** The rounds disagree more than a steady belt would: it speeds up and slows down, or parts
 * slip on it. */
export function uneven(total: MeasureTotal): boolean {
  const range = roundRange(total);
  const average = averageVelocity(total);
  if (!range || !average || total.rounds < 2) {
    return false;
  }
  return range[1] - range[0] > Math.max(1, 0.04 * Math.hypot(average[0], average[1]));
}
