// What a try shows around the robot in the app's 3D view: the pallet's boards and the boxes
// the tool carries onto it, or the trays of a machine tended and their parts. Drawn only: the
// view moves a part where the tool really took it and let it go on the simulated twin, so a
// box that lands wrong shows where the program put it.

import { toRobot } from "./cell";
import type { Job } from "./program";
import type { Tending, Tray } from "./tending";
import type { Point, SceneBox, TryScene, WorkFrame } from "../../sdk";

/** How high a pallet's boards are drawn, mm (a EUR pallet). */
export const BOARDS_MM = 144;
/** A tended part: its height, mm, and how much of a tray's pitch it fills. */
const PART_H = 40;
const PART_FILL = 0.6;
/** How thick a tray is drawn under its parts, mm. */
const TRAY_MM = 15;

/** The pallet's boards under its placement, and a box like the design's at the pick each time the tool comes on. */
export function palletScene(job: Job, frames: WorkFrame[]): TryScene | null {
  const map = toRobot(job.placement, frames);
  if (!map) return null;
  const d = job.design;
  const c = map([d.pallet.length / 2, d.pallet.width / 2, 0]);
  return {
    boxes: [{ x: c[0], y: c[1], z: c[2] - BOARDS_MM, size: [d.pallet.length, d.pallet.width, BOARDS_MM], turn: map.turn, look: "board" }],
    // Lying at the pick so that, turned as the program turns the tool, it lands as designed.
    carried: { size: [d.box.length, d.box.width, d.box.height], turn: job.moves.pickTurn - job.moves.placeTurn, look: "part" },
  };
}

function trayAt(tray: Tray, points: Point[], full: boolean): { parts: SceneBox[]; board: SceneBox } | null {
  const p = points.find((x) => x.name === tray.point);
  if (!p) return null;
  const size: [number, number, number] = [Math.max(5, Math.abs(tray.pitchX) * PART_FILL), Math.max(5, Math.abs(tray.pitchY) * PART_FILL), PART_H];
  const parts: SceneBox[] = [];
  for (let row = 0; row < tray.rows && full; row++) {
    for (let col = 0; col < tray.columns; col++) {
      parts.push({ x: p.x + col * tray.pitchX, y: p.y + row * tray.pitchY, z: p.z - PART_H, size, look: "part" });
    }
  }
  const across = (n: number, pitch: number) => Math.abs(pitch) * n;
  return {
    parts,
    board: {
      x: p.x + ((tray.columns - 1) * tray.pitchX) / 2,
      y: p.y + ((tray.rows - 1) * tray.pitchY) / 2,
      z: p.z - PART_H - TRAY_MM,
      size: [Math.max(10, across(tray.columns, tray.pitchX)), Math.max(10, across(tray.rows, tray.pitchY)), TRAY_MM],
      look: "machine",
    },
  };
}

/** The tray full of raw parts (and the tray for finished ones, empty): the tool takes them, the machine holds them, they come back. */
export function tendingScene(t: Tending, points: Point[]): TryScene | null {
  const raw = trayAt(t.tray, points, true);
  if (!raw) return null;
  const boxes = [raw.board];
  if (!t.backToSlot) {
    const out = trayAt(t.out, points, false);
    if (out) boxes.push(out.board);
  }
  return { boxes, parts: raw.parts };
}
