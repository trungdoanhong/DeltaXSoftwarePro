// The browser preview of the D600 feeder. Follow D0 transitions from the
// simulator so a failed move or a bad pick cannot advance the camera scene.
import { feederPoses as poses } from "../../practiceScene";
import type { DeviceInfo, PracticeWorld, VarValue } from "../../types";
import { db, fail, now } from "../state";
import { SCENE_ITEMS, type SceneItem } from "./scene";

type Writer = (name: string, value: VarValue) => void;
const emptyWorld = (): PracticeWorld => ({ taken: 0, missed: 0, putDown: 0, events: [], holding: [], robots: [] });

class Batch {
  readonly world = emptyWorld();
  parts: SceneItem[] = [];
  private placed = new Set<SceneItem>();
  sign = 1;
  held: { item: SceneItem; w: number } | null = null;
  on = false;

  constructor(readonly robot: string, readonly write: Writer) {
    this.world.robots = [robot];
  }

  counts() {
    for (const [name, value] of Object.entries({ Taken: this.world.taken, Missed: this.world.missed, PutDown: this.world.putDown })) {
      this.write(`Practice.${name}`, { type: "number", value });
    }
  }

  refill(keepTray: boolean) {
    if (this.on || this.held) fail("invalidArgument", "Release the simulated tool before refilling.");
    if (!keepTray) this.placed.clear();
    this.parts = SCENE_ITEMS.filter((p) => p.name === "Blue bar").slice(0, poses.length).map((item, i) => {
      const [x, y, angle] = poses[i];
      return { ...item, x: this.sign * x, y, angle: this.sign * angle };
    });
    this.parts.push(...this.placed);
    this.sign *= -1;
    this.counts();
  }

  observe(device: DeviceInfo) {
    const state = device.state.robot;
    const pose = state?.position;
    if (!state || !pose || device.config.id !== this.robot || device.config.link.type !== "simulated") return;
    const on = state.outputs[0]?.value === 1;
    if (on === this.on) return;
    this.on = on;
    const { x, y, z } = pose;
    const w = pose.w ?? 0;
    const event = { x, y, atMs: now(), robot: this.robot };
    if (on) {
      const height = device.config.options.tableZ;
      const i = this.parts.findIndex((p) => {
        const a = p.angle * Math.PI / 180;
        const dx = x - p.x, dy = y - p.y;
        return p.shape.kind === "bar" && Math.abs(dx*Math.cos(a) + dy*Math.sin(a)) <= p.shape.length / 2 &&
          Math.abs(dy*Math.cos(a) - dx*Math.sin(a)) <= p.shape.width / 2;
      });
      if (i < 0 || height == null || z > height + 6) {
        this.world.missed++;
        this.world.events.push({ ...event, kind: "missed" });
      } else {
        const [item] = this.parts.splice(i, 1);
        this.placed.delete(item);
        this.held = { item, w };
        this.world.taken++;
        this.world.holding = [{ robot: this.robot, part: item.name, color: item.color }];
        this.world.events.push({ ...event, kind: "taken", part: item.name });
      }
    } else if (this.held) {
      const { item, w: previous } = this.held;
      const placed = { ...item, x, y, angle: item.angle + w - previous };
      this.parts.push(placed);
      this.placed.add(placed);
      this.world.putDown++;
      this.world.holding = [];
      this.world.events.push({ ...event, kind: "putDown", part: item.name });
      this.held = null;
    }
    this.world.events = this.world.events.slice(-100);
    this.counts();
  }
}

const batches = new WeakMap<typeof db.project, Batch>();
export const currentBatch = () => batches.get(db.project);
export function practiceWorld(): PracticeWorld {
  const batch = currentBatch();
  if (!batch) return emptyWorld();
  return { ...structuredClone(batch.world), feeder: batch.parts.map(p => [p.x, p.y, p.angle]) };
}
export function clearBatch() {
  batches.delete(db.project);
}

export function feed(robot: string | null, write: Writer, keepTray = false) {
  const device = robot && db.devices.get(robot);
  if (!device || db.devices.size !== 1 || device.connection !== "connected" ||
      device.config.options.tableZ == null || device.config.profile !== "delta-x-s-d600" || device.config.options.extraAxes !== 1 ||
      device.config.link.type !== "simulated" || device.config.link.model !== "delta-x-s-d600?axes=4" ||
      device.state.robot?.outputs[0]?.value === 1) {
    fail("invalidArgument", "Use the four-axis D600 simulator with its tool off.");
  }
  const batch = currentBatch() ?? new Batch(device.config.id, write);
  batch.refill(keepTray);
  batches.set(db.project, batch);
}
