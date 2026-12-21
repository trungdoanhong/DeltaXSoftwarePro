// One-shot navigation, never serialized into a project or replayed by a layout restore.
import { useEffect } from "react";
import { create } from "zustand";
import { remoteSession, type DeviceInfo } from "../../api";
import { openPanel } from "../../workspace/panels";

type Destination = "points" | "recovery";
interface Request { device: string; destination: Destination }

const useRequest = create<{ pending: Request | null }>(() => ({ pending: null }));

export function canReviewHome(device?: DeviceInfo) {
  return !remoteSession && device?.connection === "connected" && device.config.profile === "elbot" &&
    device.config.link.type === "simulated" && device.config.link.model === "elbot";
}

export function revealControl(device: DeviceInfo, destination: Destination) {
  const pending = { device: device.config.id, destination };
  useRequest.setState({ pending });
  openPanel("control");
  // Discard a request if the selected device disappears while the dock is mounting.
  window.setTimeout(() => {
    if (useRequest.getState().pending === pending) useRequest.setState({ pending: null });
  }, 2000);
}

export function useReveal(device: string, destination: Destination) {
  const request = useRequest((s) => s.pending);
  const reveal = request?.device === device && request.destination === destination;
  useEffect(() => {
    if (reveal && useRequest.getState().pending === request) useRequest.setState({ pending: null });
  }, [request, reveal]);
  return reveal;
}
