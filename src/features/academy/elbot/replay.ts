// Recorded by elbot_academy_transfers using the same virtual controller and TCP as practice.
import intro from "../../../../fixtures/templates/elbot-intro.json";
import transfer from "../../../../fixtures/templates/elbot-transfer.json";
import tray from "../../../../fixtures/templates/elbot-tray.json";
import stack from "../../../../fixtures/templates/elbot-stack.json";
import recovery from "../../../../fixtures/templates/elbot-recover.json";
import type { DryRunPoint } from "../../../api/types";
import { switches, type DryScene, type SceneBox } from "../../dryview/load";
import { corners, interrupted, partHeight, pick, slots } from "./course";

function decode(frames: number[][]) {
  return frames.map(([tMs, x, y, z, on, ...joints]) => ({
    tMs, x: x / 100, y: y / 100, z: z / 100, tool: !!on, joints: joints.map(n => n / 100),
  }));
}

const setup = decode(intro);
const batch = decode(stack);
const rescue = decode(recovery);
const single = decode(transfer);
const rowPair = decode(tray);
const ready = setup.find(p => p.joints[4] === -90)!;
const jog = setup.find(p => p.x > 0)!;
const size: [number, number, number] = [36, 30, partHeight];
const part = (p: typeof pick): SceneBox => ({ x: p.x, y: p.y, z: p.z - partHeight, turn: 0, look: "part", size });

export function replay(id: number) {
  const source = id <= 5 ? setup : id <= 7 ? single : id === 8 ? rowPair : id === 10 ? rescue : batch;
  const from = id === 3 ? jog.tMs - 250 : id === 5 ? switches(setup)[0].tMs - 600 : 0;
  const until = id === 1 || id === 2 ? ready.tMs + 400 : id === 3 ? switches(setup)[0].tMs - 200 :
    id === 4 ? ready.tMs + 500 : Infinity;
  const path: DryRunPoint[] = source.filter(p => p.tMs >= from && p.tMs <= until)
    .map(p => ({ ...p, tMs: p.tMs - from }));
  const scene: DryScene = {
    boxes: [
      { x: pick.x, y: pick.y, z: 245, turn: 0, size: [72, 72, 30], look: "machine" },
      { x: (corners.A.x+corners.B.x)/2, y: (corners.A.y+corners.C.y)/2,
        z: 255, turn: 0, size: [210,110,20], look: "board" },
    ],
    parts: [part(pick), ...(id === 10 ? slots.slice(0, interrupted).map(part) : [])],
    carried: { size, turn: 0, look: "part" },
  };
  // The sample moves with W180 U0 V0 throughout each grip. Use the recorded
  // TCP directly for the part tracks rather than estimating it from the model.
  const contacts = path.map(({ tMs, x, y, z, tool }) => ({ tMs, x, y, z, tool }));
  return { readyAt: Math.max(0, ready.tMs - from), points: path, durationMs: path.at(-1)!.tMs!, load: id >= 6 ? { scene, path: contacts } : undefined,
    releases: switches(path).filter(e => !e.on), initial: id === 10 ? interrupted : 0 };
}
