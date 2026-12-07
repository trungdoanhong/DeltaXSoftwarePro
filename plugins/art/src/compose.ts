// From a picture on the paper to what the app's drawing program needs: the pens' strokes in
// robot millimetres, the heights and the tilt of the paper. Pure.

import { highestZ, paperCorners, toRobot, type Paper } from "./paper";
import type { Art, Pt } from "./patterns";

export interface Pen {
  /** Pressed this far below the paper's surface while drawing (a pen on a spring), mm. */
  press: number;
  /** Lifted this far above the highest point of the paper between strokes, mm. */
  lift: number;
  drawSpeed: number;
  travelSpeed: number;
}

/** The most points one drawing may have (the app refuses more). */
export const MAX_POINTS = 48000;

export function pointCount(art: Art): number {
  let n = 0;
  for (const pen of art) for (const s of pen) n += s.length;
  return n;
}

/** The picture's strokes in robot mm, one list per pen. */
export function onRobot(art: Art, paper: Paper): Pt[][][] {
  return art.map((pen) => pen.map((stroke) => stroke.map((p) => toRobot(paper, p))));
}

export interface Heights {
  drawZ: number;
  travelZ: number;
  /** For the program: the paper's tilt around its middle; null when level. */
  surface: { x0: number; y0: number; sx: number; sy: number } | null;
}

export function heights(paper: Paper, pen: Pen): Heights {
  const level = paper.sx === 0 && paper.sy === 0;
  return {
    drawZ: round(paper.z0 - pen.press),
    travelZ: round(highestZ(paper) + pen.lift),
    surface: level ? null : { x0: paper.center[0], y0: paper.center[1], sx: paper.sx, sy: paper.sy },
  };
}

/** Where the pen waits while it is changed: over the near left corner of the paper. */
export function penSpot(paper: Paper): { x: number; y: number } {
  const [x, y] = paperCorners(paper)[0];
  return { x, y };
}

/** The box a picture is fitted into: the paper less its margins. */
export function drawingBox(paper: Paper, margin: number): { width: number; height: number } {
  return { width: Math.max(10, paper.width - 2 * margin), height: Math.max(10, paper.height - 2 * margin) };
}

/** "12 min 5 s", "1 h 4 min". */
export function duration(seconds: number, units: { h: string; min: string; s: string }): string {
  const s = Math.max(0, Math.round(seconds));
  if (s >= 3600) return `${Math.floor(s / 3600)} ${units.h} ${Math.round((s % 3600) / 60)} ${units.min}`;
  if (s >= 60) return `${Math.floor(s / 60)} ${units.min} ${s % 60} ${units.s}`;
  return `${s} ${units.s}`;
}

function round(value: number): number {
  return Math.round(value * 100) / 100;
}
