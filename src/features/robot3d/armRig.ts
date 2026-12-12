// How the 3D model of a six-joint arm (Elbot) is posed: every link turns about its joint, as
// the joints before it moved that joint. Pure math, no three.js, so it can be checked in the
// tests.
//
// The model is drawn in the robot's frame (mm, Z up) in the pose its CAD was drawn in. Its
// rig, written by scripts/models/build_urdf.py, gives for each joint the point and axis it
// turns about in that pose and the angle the robot's firmware gives the joint there.
// OWNER: ui-robot3d.
import { turnMatrix } from "../../api/armPose";
import { apply, IDENTITY, multiply, rotation, translation, type Mat4, type Vec3 } from "./rig";

export interface ArmJoint {
  /** The node of the link this joint turns. */
  node: string;
  /** The point and the unit axis it turns about, in the drawn pose; positive angles turn it this way. */
  pivot: Vec3;
  axis: Vec3;
  /** The joint's angle in the drawn pose, degrees. */
  zero: number;
}

export interface ArmRig {
  /** Joints 1 to 6, from the base out. */
  joints: ArmJoint[];
  /** The point the robot reports (its flange), in the drawn pose. */
  tool: Vec3;
}

export interface ArmPosed {
  /** Transform of each link's node, from the drawn pose to this one. */
  nodes: Map<string, Mat4>;
  /** Where the point the robot reports lies. */
  tool: Vec3;
}

/** The transforms that put the arm at these joint angles (degrees, J1 to J6). */
export function poseArm(rig: ArmRig, angles: readonly number[]): ArmPosed {
  const nodes = new Map<string, Mat4>();
  let m = IDENTITY;
  rig.joints.forEach((joint, k) => {
    const angle = angles[k];
    const turn = Number.isFinite(angle) ? ((angle - joint.zero) * Math.PI) / 180 : 0;
    // The pivot and axis as the joints before this one moved them.
    const pivot = apply(m, joint.pivot);
    const origin = apply(m, [0, 0, 0]);
    const tip = apply(m, joint.axis);
    const axis: Vec3 = [tip[0] - origin[0], tip[1] - origin[1], tip[2] - origin[2]];
    const about = multiply(translation(pivot), multiply(rotation(axis, turn), translation([-pivot[0], -pivot[1], -pivot[2]])));
    m = multiply(about, m);
    nodes.set(joint.node, m);
  });
  return { nodes, tool: apply(m, rig.tool) };
}

/** The joint angles of the drawn pose: the arm as the model shows it resting. */
export function drawnAngles(rig: ArmRig): number[] {
  return rig.joints.map((j) => j.zero);
}

/**
 * The tool's frame as a matrix: at `at`, turned `W U V` degrees (`R = Rz(V)·Ry(U)·Rx(W)`),
 * then half a turn about X, so that a tool drawn hanging down its −Z (as on a delta robot)
 * points along the arm's tool axis.
 */
export function toolFrame(at: Vec3, [w, u, v]: Vec3): Mat4 {
  const r = turnMatrix([w, u, v]);
  // By columns, as the 3D view's matrices are.
  const turn: Mat4 = [r[0][0], r[1][0], r[2][0], 0, r[0][1], r[1][1], r[2][1], 0, r[0][2], r[1][2], r[2][2], 0, 0, 0, 0, 1];
  return multiply(translation(at), multiply(turn, rotation([1, 0, 0], Math.PI)));
}

/** Read the rig the model builder put in the scene's extras; null when it is not an arm's. */
export function readArmRig(extras: unknown): ArmRig | null {
  const rig = (extras as { armRig?: ArmRig } | null)?.armRig;
  if (!rig || !Array.isArray(rig.joints) || rig.joints.length !== 6 || !Array.isArray(rig.tool)) return null;
  return rig;
}
