// The 3D view's props and what the workspace panel hands it: types only, so the panel can
// name them without loading three.js. OWNER: ui-robot3d.
import type { ReactNode } from "react";
import type { Axis, BeltDrawing, DryRunCollision, DryRunPoint, KeepOut, PracticeWorld, RobotGeometry, TrackedList, Workspace } from "../../api/types";
import type { CellBelt, CellCamera } from "../cellmap/model";
import type { DryScene } from "../dryview/load";

export interface Robot3DProps {
  guidedView?: import("../../workspace/tasks").TaskScene;
  feeder?: import("../templates/feeder").FeederTray | null;
  profile: string;
  /** The profile's name, for the "no model" note. */
  profileName: string;
  geometry: RobotGeometry | null;
  /** Where the tool is (and, on an arm, which way it points: W U V); null when it is not known. */
  pos: { x: number; y: number; z: number; w?: number | null; u?: number | null; v?: number | null } | null;
  /** A six-joint arm's joint angles J1 to J6 (degrees); null or missing: drawn resting. */
  joints?: readonly number[] | null;
  /** The robot says whether it is moving; `false` once it has stopped (an arm's drawing then
   * catches up with the last report at once). Unknown: left out. */
  moving?: boolean;
  /** Independent IK solutions, with no implied path from one to the next. */
  still?: boolean;
  /** The robot's reach; null when its profile gives none. */
  ws: Workspace | null;
  points: { name: string; point: { x: number; y: number; z: number } }[];
  /** The axes the robot has fitted: the parts of the others (a wrist shaft, a wrist) are hidden. */
  axes: readonly Axis[];
  /** The cell around the robot; null or missing: not drawn. */
  cell?: Cell3D | null;
  /** A dry run played back: its path, its collisions, and those that have happened by now. */
  playback?: { path: readonly DryRunPoint[]; hits: readonly DryRunCollision[] } | null;
  /** A plugin's try played back: what it has around it and carries, along its path (see `dryview/load`). */
  load?: { scene: DryScene; path: readonly DryRunPoint[] } | null;
  /** The time of the dry run shown, ms: where the parts of `load` are. */
  loadAt?: number;
  /** Taught points, boxes and belts may be dragged; each drag that ends is handed to these. */
  editing?: boolean;
  onMovePoint?: (name: string, xy: [number, number]) => void;
  onMoveBox?: (index: number, xy: [number, number], start: [number, number]) => void;
  /** A belt dragged sideways, or one of its ends: the number of its drawing that changes. */
  onMoveBelt?: (job: string, change: Partial<BeltDrawing>) => void;
  /** Can the robot reach this point? A point dragged outside is not moved. */
  allowPoint?: (p: { x: number; y: number; z: number }) => boolean;
  /** Bumped by the panel when a move could not be saved: the view draws what is saved again. */
  revision?: number;
  /** Shown right under the picture (the dry run's timeline). */
  below?: ReactNode;
  /** The other robots of the cell that can be placed (see `OtherRobot`). */
  others?: readonly OtherRobot[];
  /** What rides the belts now (the tracking's answer) and when it came; drawn with the cell. */
  tracked?: { lists: readonly TrackedList[]; at: number; world?: PracticeWorld | null } | null;
  /** This robot's tool grips (its end effector is on). */
  toolOn?: boolean;
  /** The tool fitted to it (its end effector: vacuum, gripper…): drawn under the platform. */
  effector?: string | null;
  /** How long that tool is, flange to tip, mm; null = not set (a usual one is drawn). */
  toolLength?: number | null;
  /** The trail the tool's tip left while the robot moved (null splits it); `version` grows with it. */
  trail?: { points: readonly ([number, number, number] | null)[]; version: number } | null;
  /** A six-joint arm: its tool's tip off the flange's axis (X, Y in the flange's frame, mm). */
  toolOffset?: readonly number[] | null;
  /** The axes drawn at the tool's tip: the tool's own (`tool`) or the robot's (`robot`), as
   *  the jog buttons go. */
  /** Focus the camera on the arm and show the jog axes even at the bare flange. */
  controlView?: boolean;
  jogDirection?: { axis: Axis; direction: -1 | 1 } | null;
  jogBasis?: import("../../api/armPose").M3 | null;
  tcpAxes?: "robot" | "tool";
  /** This robot's id and name: a program claims parts for it by one of them. */
  names?: readonly string[];
}

/**
 * Another robot of the cell, drawn where it stands and posed where its tool is. Where it
 * stands comes from a camera both robots are calibrated with.
 */
export interface OtherRobot {
  id: string;
  name: string;
  profile: string;
  geometry: RobotGeometry | null;
  axes: readonly Axis[];
  /** Where its tool is, in its own coordinates; null when not known. */
  pos: { x: number; y: number; z: number } | null;
  /** Its tool grips (its end effector is on). */
  toolOn?: boolean;
  /** The tool fitted to it, and how long it is (null: a usual one). */
  effector?: string | null;
  toolLength?: number | null;
  /**
   * Its origin in this robot's coordinates (mm) and how far its X axis is turned from this
   * one's (degrees).
   */
  place: { x: number; y: number; z: number; turn: number };
}

export interface Cell3D {
  tableZ: number | null;
  boxes: KeepOut[];
  belts: CellBelt[];
  cameras: CellCamera[];
  /** The size of each camera's pictures in pixels, by camera: with it the view finds where the camera hangs. */
  pictures?: Record<string, [number, number]>;
  /** The colour of each kind of part, by "job:kind". */
  colours?: Record<string, string>;
  /** The name of the conveyor (or encoder) of each belt, by job. */
  conveyors?: Record<string, string>;
  /** The PLCs and I/O modules of the project: a cabinet each. */
  cabinets?: string[];
}

/** Another robot standing too near this one: their stands would be one in the other. */
export interface Overlap {
  name: string;
  gap: number;
  need: number;
}
