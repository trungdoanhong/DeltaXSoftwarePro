// The robot the path tools write for: the one selected in the control panel, or the first
// robot of the project. OWNER: ui-paths.
import type { DeviceInfo, Position, ToolInfo, Workspace } from "../../api/types";
import { robotInUse } from "../../store/inUse";
import { effectiveWorkspace } from "../../panels/workspace/geometry";
import { useApp, useDevices } from "../../store/app";
import { useUi } from "../../store/ui";

export interface PathRobot {
  device: DeviceInfo | null;
  /** The reach moves are checked against; null when there is no robot or it has no limits. */
  workspace: Workspace | null;
  tools: readonly ToolInfo[];
  /** Where the tool is now; null when the robot is not connected or does not know. */
  position: Position | null;
}

export function usePathRobot(): PathRobot {
  const active = useUi((s) => s.activeDevice);
  const devices = useDevices();
  const profiles = useApp((s) => s.profiles);
  const device = robotInUse(devices, active);
  if (!device) return { device: null, workspace: null, tools: [], position: null };
  const profile = profiles.find((p) => p.id === device.config.profile);
  return {
    device,
    workspace: effectiveWorkspace(profile?.workspace ?? null, device.config.options.workspace),
    tools: profile?.tools ?? [],
    position: device.connection === "connected" ? (device.state.robot?.position ?? null) : null,
  };
}
