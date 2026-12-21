// A bounded teaching run. Both positions use the same timestamps as the
// camera and sensor. The desktop project runs the actual GScript separately.
import { trayPoints } from "../paths/tray";
import { packingGrid, packingProblem, packingZ, sensorX, boxPitch, supplyPitch, type Packing } from "./packing";

export type Incident = "normal" | "hidden" | "double" | "overlap" | "sensor" | "vacuum" | "reverse";
export interface LineSetup extends Packing {
  incident: Incident;
  marked: boolean;
  follow: boolean;
  align: boolean;
}
type Point = { x: number; y: number; w: number; z: number };
export const readyLine = (p: Packing): LineSetup => ({ ...p, marked: true, follow: true, align: true, incident: "normal" });
const bagAt = (p: LineSetup, id: number, time: number): Point => ({
  x: -76 - id * supplyPitch + p.infeed * time, y: Math.round(26 * Math.sin(17 * id + .7)),
  z: packingZ, w: (id * 137 + 329) % 360 - 180,
});
const front = (p: Packing, box: number, t: number) => sensorX + p.outfeed * t - boxPitch * box;
export function schedule(p: LineSetup) {
  if (packingProblem(p)) throw new Error("Invalid packing geometry");
  const slots = trayPoints(packingGrid(p));
  const boxes = 2;
  const duration = ((boxes - 1) * boxPitch + 205) / p.outfeed;
  const cycles: { box: number; slot: number; id: number; take: number; drop: number; angle: number; ok: boolean }[] = [];
  let available = 0, id = 0, rejected = 0, misses = 0;
  for (let box = 0; box < boxes; box++) {
    if (p.incident === "sensor") continue;
    for (const [slot, target] of slots.entries()) {
      const entry = boxPitch * box / p.outfeed;
      const exit = entry + (140 - target.x) / p.outfeed;
      while (available < exit) {
        const take = Math.max(entry, available, (id * supplyPitch + 10) / p.infeed) + 1.15;
        const drop = take + 1.35;
        if (drop > exit || drop > duration) break;
        const bag = bagAt(p, id, take);
        if (bag.x > 90 || (id === 0 && ["hidden", "double", "overlap"].includes(p.incident))) {
          rejected++;
          id++;
          continue;
        }
        available = drop + .42;
        if (!p.follow || (p.incident === "vacuum" && id === 0)) {
          misses++;
          id++;
          continue;
        }
        const angle = !p.align ? bag.w : (!p.marked && Math.abs(bag.w) > 90) || (id === 0 && p.incident === "reverse") ? 180 : 0;
        cycles.push({ box, slot, id, take, drop, angle, ok: Math.abs(angle) <= 3 });
        id++;
        break;
      }
    }
  }
  return { p, slots, cycles, duration, boxes, misses, rejected };
}
export type Run = ReturnType<typeof schedule>;
export function report(run: Run, time: number) {
  const { p, slots, cycles, boxes } = run;
  const placed = cycles.filter(c => c.drop <= time);
  let full = 0, short = 0;
  for (let box = 0; box < boxes; box++) {
    if (p.incident === "sensor") break;
    const good = new Set(placed.filter(c => c.box === box && c.ok).map(c => c.slot));
    if (good.size === slots.length) full++;
    else if (front(p, box, time) >= 154.99) short++;
  }
  const ended = time >= run.duration;
  const good = placed.filter(c => c.ok).length;
  return { full, short, good, wrong: placed.length - good, ended,
    passed: ended && full === boxes && !run.misses && p.incident === "normal" && p.marked && p.align && p.follow };
}

export function lineFrame(run: Run, time: number) {
  const { p, slots, cycles } = run;
  const slotAt = (c: Run["cycles"][number], t: number) => ({
    ...slots[c.slot], x: slots[c.slot].x + front(p, c.box, t) - sensorX, w: c.angle,
  });
  const bags: (Point & { id: number })[] = [];
  for (let i = 0; i < (time * p.infeed + 280) / supplyPitch; i++) {
    const at = bagAt(p, i, time);
    if (at.x < -253 || at.x > 255 || cycles.some(c => c.id === i && time >= c.take)) continue;
    bags.push({ ...at, id: i });
    if (i === 0 && p.incident === "overlap") bags.push({ ...at, x: at.x+8, w: at.w+53, z: at.z+3, id: -1 });
  }
  const cartons = Array.from({ length: run.boxes }, (_, i) => ({ front: front(p, i, time),
    filled: cycles.filter(c => c.box === i && c.drop <= time).map(c => c.slot) }));
  const placed = cycles.filter(c => c.drop <= time).map(c => slotAt(c, time));
  const rest = { x: -46, y: -70, z: packingZ + 75, w: 0 };
  const c = cycles.find(c => time >= c.take - 1.1 && time < c.drop + .41);
  if (!c) return { bags, cartons, placed, tip: rest, held: false, phase: "scan" };
  const held = c.take <= time && time < c.drop;
  const pick = bagAt(p, c.id, time);
  const dest = slotAt(c, time);
  const high = (a: Point) => ({ ...a, z: packingZ + 48 });
  const blend = (a: Point, b: Point, k: number) => {
    const u = (1 - Math.cos(Math.PI * Math.min(1, Math.max(k, 0)))) / 2;
    const lerp = (q: keyof Point) => a[q] * (1 - u) + b[q] * u;
    return { x: lerp("x"), y: lerp("y"), z: lerp("z"), w: lerp("w") };
  };
  const t = time - c.take;
  const tip = t < -.25 ? blend(rest, high(pick), (t + 1.1) / .85) :
    t < .25 ? blend(pick, high(pick), Math.abs(t) / .25) :
    t < 1.1 ? blend(high(pick), high(dest), (t - .25) / .85) :
    t < 1.55 ? blend(dest, high(dest), t < 1.35 ? (1.35 - t) / .25 : (t - 1.35) / .2) :
    blend(high(dest), rest, (t - 1.55) / .21);
  return { bags, cartons, placed, tip, held, phase: t < .25 ? "pick" : t < 1.1 ? "rotate" : "place" };
}
