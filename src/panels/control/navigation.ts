// One-shot navigation, never serialized into a project or replayed by a layout restore.
import { useEffect } from "react";
import { useApp } from "../../store/app";
import { ui, useUi, type ControlRequest } from "../../store/ui";
import { remoteSession, type DeviceInfo } from "../../api";
import { openPanel } from "../../workspace/panels";

type Destination = ControlRequest["destination"];

export function canReviewHome(device?: DeviceInfo) {
  return !remoteSession && device?.connection === "connected" && device.config.profile === "elbot" &&
    device.config.link.type === "simulated" && device.config.link.model === "elbot";
}

export function revealControl(device: DeviceInfo, destination: Destination) {
  ui.requestControl({ device: device.config.id, project: useApp.getState().project?.path, destination });
  openPanel("control");
}

// The panel acknowledges the render even if the target device disappeared.
// A slow dock mount must not expire a valid request.
export function useControlArrival() {
  const request = useUi((s) => s.controlRequest);
  useEffect(() => {
    if (request) ui.finishControlRequest(request);
  }, [request]);
}

export function useReveal(device: string, destination: Destination) {
  const request = useUi((s) => s.controlRequest);
  const project = useApp((s) => s.project?.path);
  return request?.device === device && request.project === project && request.destination === destination;
}
