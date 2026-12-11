import { describe, expect, it } from "vitest";
import { Glide, GLIDE_DELAY } from "./glide";

/** The 3D view's loop: a frame every 1/60 s while the glide is on its way, and one when a
 * report arrives (it wakes the view); none otherwise. Returns [time, drawn value] per frame. */
function draw(glide: Glide, reports: [number, number][], until: number): [number, number][] {
  const frames: [number, number][] = [];
  let busy = false;
  let target = reports[0][1];
  let next = 0;
  for (let tick = 0; tick / 60 <= until; tick++) {
    const now = tick / 60;
    let woken = false;
    while (next < reports.length && reports[next][0] <= now) {
      target = reports[next][1];
      next++;
      woken = true;
    }
    if (!busy && !woken && tick > 0) continue;
    busy = glide.step([target], now);
    frames.push([now, glide.shown![0]]);
  }
  return frames;
}

describe("a glide between reports", () => {
  it("draws the first report at once", () => {
    const g = new Glide(90);
    expect(g.step([10, 20], 0)).toBe(false);
    expect(g.shown).toEqual([10, 20]);
  });

  it("moves at an even pace while reports arrive unevenly", () => {
    // A report every 0.1 s, each 0 to 50 ms late, 5 apart: 50 per second.
    const late = [0, 0.04, 0.01, 0.05, 0, 0.03, 0.05, 0.02, 0, 0.04, 0.05, 0.01, 0.03, 0, 0.05, 0.02];
    const reports: [number, number][] = late.map((d, i) => [i * 0.1 + d, i * 5]);
    const frames = draw(new Glide(90), reports, 2);
    const moving = frames.filter(([t]) => t > 0.3 && t < 1.45);
    const steps = moving.slice(1).map(([t, v], i) => (v - moving[i][1]) / (t - moving[i][0]));
    // Never standing still, never leaping: within a third of the true speed.
    for (const speed of steps) {
      expect(speed).toBeGreaterThan(50 / 3);
      expect(speed).toBeLessThan(50 * 2);
    }
    expect(moving.length).toBeGreaterThan(60);
  });

  it("comes to rest on the last report", () => {
    const g = new Glide(90);
    const frames = draw(g, [[0, 0], [0.1, 5], [0.2, 10]], 1);
    expect(frames.at(-1)![1]).toBe(10);
    expect(frames.at(-1)![0]).toBeLessThan(0.2 + GLIDE_DELAY + 0.05);
  });

  it("glides a lone change from where it is drawn", () => {
    const g = new Glide(90);
    const frames = draw(g, [[0, 0], [2, 30]], 3);
    const after = frames.filter(([t]) => t >= 2);
    expect(after[0][1]).toBeLessThan(5);
    expect(after.some(([, v]) => v > 10 && v < 20)).toBe(true);
    expect(after.at(-1)![1]).toBe(30);
  });

  it("catches up at once when the robot says it has stopped", () => {
    const g = new Glide(90);
    let now = 0;
    for (let i = 0; i <= 10; i++, now += 0.1) g.step([i * 5], now);
    // Released: the last report has come, and the robot has stopped.
    const end = now;
    let busy = true;
    while (busy && now < end + 1) {
      busy = g.step([50], now, true);
      now += 1 / 60;
    }
    expect(g.shown).toEqual([50]);
    expect(now - end).toBeLessThan(0.08);
  });

  it("keeps the glide of a move reported once it is over", () => {
    const g = new Glide(90);
    g.step([0], 0, true);
    g.step([30], 5, true);
    g.step([30], 5 + GLIDE_DELAY / 2, true);
    expect(g.shown![0]).toBeGreaterThan(5);
    expect(g.shown![0]).toBeLessThan(25);
  });

  it("jumps instead of gliding across a large change", () => {
    const g = new Glide(90);
    g.step([0], 0);
    g.step([170], 0.1);
    expect(g.shown).toEqual([170]);
  });
});
