import type { DeviceInfo, RobotState } from "./types";

// Mirrors the broker's admission checks. An unknown reference is expected during setup.
export function homeBlock(device: DeviceInfo, robot: RobotState) {
  const { drives } = robot;
  if (device.config.profile !== "elbot" || device.connection !== "connected" || !drives) return "unavailable";
  if (robot.stopped || drives.estopPressed || drives.motionStop || drives.fault != null ||
    drives.statusWords?.some(word => word != null && (word & 8) !== 0)) return "stopped";
  if (robot.moving || robot.tracking || robot.homed === "homing" || device.queue.quarantined ||
    device.queue.pending || device.queue.inFlight != null) return "busy";
  return null;
}

export function homePose(device: DeviceInfo, robot: RobotState) {
  return JSON.stringify([device.config.id, device.config.link, robot.homed, robot.positionTrusted, robot.position, robot.joints]);
}
