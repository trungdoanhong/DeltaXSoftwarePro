import type { DeviceInfo } from "../../api/types";

type Source = {
  config: Pick<DeviceInfo["config"], "profile" | "kind" | "link">;
  connection: DeviceInfo["connection"];
  state: { signals?: { values: Record<string, number> } };
};

// The host verifies its own device snapshot independently of the plugin's decision.
export function sourceReady(d?: Source) {
  const v = d?.state.signals?.values;
  return d?.config.kind === "io" && d.config.profile === "welder-sim" &&
    d.config.link.type === "simulated" && d.config.link.model === "welder-sim" &&
    d.connection === "connected" && v?.Ready === 1 && v.Fault === 0 &&
    v.ArcOn === 0 && v.TestFault === 0;
}
