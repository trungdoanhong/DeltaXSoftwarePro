// Drawing a machine between two reports of where it is. The app reads a moving robot about
// ten times a second, and the reports reach the view a little unevenly. A glide draws the
// machine a short, fixed time behind the newest report, between the two reports around that
// moment: a steady motion is drawn steadily however the reports arrive, and a report that
// comes a little late does not stop the drawing.

/** How far behind the newest report the machine is drawn, seconds. */
export const GLIDE_DELAY = 0.18;
/** After this long without a change, the next change starts from where it is drawn. */
const PAUSE = 0.3;
/** Reports kept. */
const KEEP = 12;
/** Once the robot says it has stopped, how fast the drawing closes its delay: seconds of
 * delay per second, on top of the time going by. */
const CATCH_UP = 3;
/** A report is placed in time on the steady beat of the reports before it, but never more
 * than this far from when it arrived, seconds. */
const DRIFT = 0.06;
/** The time between reports assumed at first, and its bounds, seconds. */
const BEAT = 0.1;
const BEAT_MIN = 0.03;
const BEAT_MAX = 0.3;

interface Sample {
  t: number;
  v: number[];
}

export class Glide {
  private samples: Sample[] = [];
  /** When the newest report arrived, and the time between reports seen so far. */
  private arrived = -Infinity;
  private beat = BEAT;
  /** How far behind the newest report it is drawn now, and when it was last drawn. */
  private lag = GLIDE_DELAY;
  private drawnAt = -Infinity;
  /** What is drawn now. */
  shown: number[] | null = null;

  /** `snap`: a jump this large in any value is drawn at once, not glided. */
  constructor(private readonly snap: number) {}

  /** Where to draw at `now` (seconds), the newest report being `target`; `true` while the
   * drawing has not caught up with it. `stopped`: the robot says it has stopped, so a
   * stream of reports has ended and the drawing catches up with the last one at once. */
  step(target: readonly number[], now: number, stopped = false): boolean {
    const dt = Math.min(0.1, Math.max(0, now - this.drawnAt));
    this.drawnAt = now;
    const last = this.samples.at(-1);
    const changed = !last || target.some((v, i) => Math.abs(v - last.v[i]) > 1e-9);
    if (changed) {
      const jump = !last || !this.shown || target.some((v, i) => Math.abs(v - this.shown![i]) > this.snap);
      const gap = now - this.arrived;
      this.arrived = now;
      if (jump) {
        // Drawn where it lands, already there.
        this.samples = [{ t: now - GLIDE_DELAY, v: [...target] }];
        this.beat = BEAT;
        this.lag = GLIDE_DELAY;
      } else if (gap > PAUSE) {
        // From a standstill the change starts where it is drawn, now.
        this.samples = [
          { t: now - GLIDE_DELAY, v: [...this.shown!] },
          { t: now, v: [...target] },
        ];
        this.beat = BEAT;
        this.lag = GLIDE_DELAY;
      } else {
        // Reports reach the view a little unevenly: keep to their beat.
        this.beat = Math.min(BEAT_MAX, Math.max(BEAT_MIN, this.beat * 0.8 + gap * 0.2));
        const onBeat = last.t + this.beat;
        const t = Math.min(now + DRIFT, Math.max(now - DRIFT, onBeat, last.t + BEAT_MIN));
        this.samples.push({ t, v: [...target] });
        if (this.samples.length > KEEP) this.samples.splice(0, this.samples.length - KEEP);
      }
    }
    const s = this.samples;
    const newest = s[s.length - 1];
    // A single change (a move reported once it is over) keeps its glide; a stream ended by
    // a stop is drawn up to its end at once, not a moment later.
    if (stopped && s.length >= 3) this.lag = Math.max(0, this.lag - dt * CATCH_UP);
    else if (!stopped) this.lag = Math.min(GLIDE_DELAY, this.lag + dt);
    const at = now - this.lag;
    if (at >= newest.t) {
      this.shown = [...newest.v];
      return false;
    }
    // The first report after `at`, and the one before it.
    let i = s.length - 1;
    while (i > 0 && s[i - 1].t > at) i--;
    if (i === 0) {
      this.shown = [...s[0].v];
    } else {
      const a = s[i - 1];
      const b = s[i];
      const f = (at - a.t) / (b.t - a.t);
      this.shown = a.v.map((v, k) => v + (b.v[k] - v) * f);
    }
    return true;
  }

  /** Forget what is drawn: the next target is drawn at once. */
  reset() {
    this.samples = [];
    this.arrived = -Infinity;
    this.beat = BEAT;
    this.lag = GLIDE_DELAY;
    this.drawnAt = -Infinity;
    this.shown = null;
  }
}
