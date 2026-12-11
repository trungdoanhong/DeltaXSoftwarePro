// Drawing a machine between two reports of where it is. The app reads a moving robot a few
// times a second; easing towards each report and waiting for the next looks like a stutter.
// A glide moves at an even pace from where it is drawn to the newest report, over about the
// time between the last two reports: a steady motion is drawn steadily, one report behind.

/** The shortest and longest time one glide takes, seconds. */
const SPAN_MIN = 0.05;
const SPAN_MAX = 0.25;

export class Glide {
  private from: number[] | null = null;
  private goal: number[] | null = null;
  private start = 0;
  private span = SPAN_MAX;
  private lastAt = -Infinity;
  /** When it was last drawn: a new glide starts from there, so no frame stands still. */
  private drawnAt = -Infinity;
  /** What is drawn now. */
  shown: number[] | null = null;

  /** `snap`: a jump this large in any value is drawn at once, not glided. */
  constructor(private readonly snap: number) {}

  /** Where to draw at `now` (seconds) on the way to `target`; `true` while still on the way. */
  step(target: readonly number[], now: number): boolean {
    const changed = !this.goal || target.some((v, i) => Math.abs(v - this.goal![i]) > 1e-9);
    if (changed) {
      const jump = !this.shown || target.some((v, i) => Math.abs(v - this.shown![i]) > this.snap);
      this.from = jump ? [...target] : [...this.shown!];
      this.goal = [...target];
      this.span = Math.min(SPAN_MAX, Math.max(SPAN_MIN, now - this.lastAt));
      // A jump is drawn where it lands, already there.
      this.start = jump ? now - this.span : Math.max(now - SPAN_MIN, Math.min(now, this.drawnAt));
      this.lastAt = now;
    }
    this.drawnAt = now;
    const f = Math.min(1, Math.max(0, (now - this.start) / this.span));
    this.shown = this.goal!.map((g, i) => this.from![i] + (g - this.from![i]) * f);
    return f < 1;
  }

  /** Forget what is drawn: the next target is drawn at once. */
  reset() {
    this.from = this.goal = this.shown = null;
    this.lastAt = this.drawnAt = -Infinity;
  }
}
