// What a carton asks of the robot: how high it must travel to clear the rim, and how many
// layers of parts it stacks. Pure. OWNER: ui-templates.
import { armAngles, platformAt } from "../../../shared/robot3d/rig";
import type { RobotGeometry, Workspace } from "../../api/types";

export interface Carton {
  /** Practice cartons: they stand as high as the parts' belt and are never taught. */
  practice: boolean;
  /** From the carton's floor to its rim, mm. `null`: not answered yet. 0: a flat tray. */
  depth: number | null;
  /** Layers of parts, one on top of the other. More than one needs a carton that stands still. */
  layers: number | null;
  /** How much higher every layer lies, mm. */
  thickness: number | null;
}

/** Room between the rim (or the belt) and what hangs under the tool, mm. */
export const CLEARANCE = 30;
/** The placeholders stay this far below the highest the robot can travel, mm. */
const HEADROOM = 5;
export const MAX_DEPTH = 500;
export const MAX_LAYERS = 20;
export const MAX_THICKNESS = 100;

/** A real carton's depth has no safe default: the tool would hit a rim nobody told it about. */
export const cartonDefaults = (practice: boolean): Carton =>
  ({ practice, depth: practice ? 0 : null, layers: 1, thickness: 10 });

/**
 * The highest Z the robot can travel at everywhere in its workspace, whole mm. The arms of a
 * delta robot reach their limit before the top of the workspace, sooner the farther out: up
 * to 40 mm on the small models. A model without a known geometry gets the top.
 */
export function travelTop(workspace: Workspace, geometry?: RobotGeometry | null): number {
  if (!geometry) return workspace.zMax;
  const { thetaMin, thetaMax, zOffset } = geometry;
  const reaches = (x: number, y: number, z: number) => armAngles(geometry, platformAt({ x, y, z }, zOffset))
    ?.every(a => a >= (thetaMin ?? -Infinity) && a <= (thetaMax ?? Infinity)) ?? false;
  let z = Math.floor(workspace.zMax);
  for (let ring = 0; ring <= 8; ring++) {
    for (let turn = 0; turn < 360; turn += 15) {
      const [r, a] = [workspace.radius * ring / 8, turn * Math.PI / 180];
      while (z > workspace.zMin && !reaches(r * Math.cos(a), r * Math.sin(a), z)) z -= 1;
    }
  }
  return z;
}

/**
 * Height of the lowest pockets before they are taught. For a real cell the placeholder goes
 * down until the rim can be cleared.
 */
export function floorZ(partZ: number, carton: Carton, workspace: Workspace | null, geometry?: RobotGeometry | null): number {
  if (carton.practice || !workspace) return partZ;
  return Math.max(workspace.zMin, Math.min(partZ, travelTop(workspace, geometry) - HEADROOM - (carton.depth ?? 0) - CLEARANCE));
}

/** Why this carton cannot be packed, as an i18n key; null when it can. */
export function cartonProblem(carton: Carton, indexed: boolean, partZ: number, workspace: Workspace | null, geometry?: RobotGeometry | null): string | null {
  const { depth, layers, thickness } = carton;
  if (depth === null) return "templates.carton.need";
  if (!(depth >= 0 && depth <= MAX_DEPTH)) return "templates.carton.range";
  if (layers === null || !Number.isInteger(layers) || layers < 1 || layers > MAX_LAYERS) return "templates.carton.range";
  if (layers > 1) {
    if (!indexed) return "templates.carton.indexed";
    if (thickness === null || !(thickness > 0 && thickness <= MAX_THICKNESS)) return "templates.carton.range";
    if (layers * thickness > depth) return "templates.carton.stack";
  }
  if (workspace && floorZ(partZ, carton, workspace, geometry) + depth + CLEARANCE > travelTop(workspace, geometry)) return "templates.carton.reach";
  return null;
}
