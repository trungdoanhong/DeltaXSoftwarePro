// Geometry and trajectory data shared by the workbench and offline plugins.
export type Axis = "x" | "y" | "z" | "w" | "u" | "v";

export interface NamedTool {
  name: string;
  length: number;
  offset?: [number, number] | null;
  mass?: number | null;
}

export interface WorkFrame {
  name: string;
  origin: [number, number, number];
  xPoint: [number, number, number];
  planePoint: [number, number, number];
}

export interface DryRunPoint {
  tMs?: number;
  x: number;
  y: number;
  z: number;
  tool?: boolean;
  /** A path point: the program line running then (the first point may have none). */
  line?: number;
  /** A path point of a six-joint arm: its joint angles J1 to J6 (degrees). */
  joints?: number[] | null;
  /** A path point of a robot with a turning axis W and no arm joints: how far W is turned (degrees). */
  w?: number | null;
}

export interface WeldPass {
  start: [number, number, number];
  end: [number, number, number];
  torchLength: number;
  sourceId?: string;
  process?: { pre:number; current:number; crater:number; post:number; seam:number }[];
  /** Ordered contact polylines. Travel between them is always cold. */
  runs?: [number, number, number][][];
}
