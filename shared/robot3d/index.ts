// Build-time interface for the workbench and bundled plugins. No host or SDK calls.
export { default as elbot } from "./models/elbot.glb?url";
export { poseArm, readArmRig, type ArmRig } from "./armRig";
export { fromFrame } from "./armPose";
export { disposeCell } from "./dispose";
export { apply } from "./rig";
export { sampleAt, type Timeline } from "./sample";
export { phaseAt, weldTrack } from "./track";
export { buildRuns, torchModel, torchLength, torchClearance } from "./weld";
export type { WeldPass } from "./types";
