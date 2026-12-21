import type { DeviceInfo } from "../../api/types";
import type { AppState } from "../../store/app";
import type { TaskFact, TaskScene } from "../../workspace/tasks";
import { batchState, taught } from "./course";

type Facts = Partial<Record<TaskFact, string>>;
export interface Advice {
  panel?: string;
  target?: string;
  help?: string;
  jump?: 5 | 11;
  point?: string;
}

export function lessonScene(id: number, complete: boolean): TaskScene {
  if (id >= 2 && id <= 4) return "tool";
  if ([5, 6, 10, 12, 14].includes(id)) return complete ? "tray" : "transfer";
  return [7, 8, 9, 11, 13].includes(id) ? "tray" : "cell";
}

export function advice(id: number, done: boolean[], app: AppState, device: DeviceInfo, facts: Facts, batch = batchState(app, facts, id === 14)): Advice {
  const robot = device.state.robot;
  const p = robot?.position;
  const control = (target: string, help?: string) => ({ panel: "control", target, help });
  const vision = (target: string, help?: string) =>
    ({ panel: "vision", target: facts.visionStep === "other" ? "visionJob" : target, help });
  if (device.connection !== "connected") return { help: "connect" };
  if (robot?.stopped) return control("home", "stopHelp");
  if (done.every(Boolean)) return {};
  if (id === 12 && !done[0]) return { panel: "variables", target: "tray" };
  if (id === 6 && !done[0]) return { help: "points", jump: 5 };
  if ([2, 3, 4, 5, 10, 11, 12].includes(id)) {
    if (robot?.homed !== "homed" || !robot.positionTrusted || !p) return control("home", id === 2 ? undefined : "home");
    if (robot.endEffector?.on && id !== 4) return control("toolOff", "off");
    if (id === 2) {
      if ((p.w ?? 0) < 0 || (!done[1] && p.w)) return control("home", "resetPose");
      return control(done[1] && p.w ? "W−" : "W+");
    }
    if (id === 3) {
      if (p.z < -672 || p.x < 0 || p.x > 20 || p.x % 10 || ![0, -10].includes(p.y)) return control("home", "resetPose");
      if ((!done[0] || !done[1]) && app.settings?.jog.step !== 10) return control("step-10");
      return control(!done[0] ? "X+" : !done[1] ? "Y−" : "move");
    }
    if (id === 4) {
      if (robot.endEffector?.on) return control("toolOff");
      return done[0] ? control("toolOn") : control("home", "resetPose");
    }
    if (id === 5) {
      const [point, x, y, z] = taught[done.indexOf(false)];
      return Math.hypot(p.x - x, p.y - y, p.z - z) < 0.1 ? { ...control("point"), point } : control("move");
    }
  }
  if (id === 1 && !done[2]) return { panel: "workspace", target: "table" };
  if (id === 6 && done[1]) return { panel: "program", target: "dry", help: facts.dry === "failed" ? "dryFail" : undefined };
  if (id === 11 && done[0] && !done[1]) return { panel: "program", target: "programRun" };
  if (id === 8 && !done[1]) return vision("calibration", done[0] ? "calHelp" : undefined);
  if (facts.barsVisible === "no" && facts.proposal !== "yes" &&
      ((id === 9 && !done[1] && facts.visionStep === "parts") || (id === 7 && facts.visionStep === "image"))) {
    return { ...vision(id === 9 || facts.drawing === "yes" ? "picture" : "region", "empty"), jump: 11 };
  }
  if (id === 7 && !done[1]) return vision(facts.visionStep !== "image" ? "image" : facts.drawing === "yes" ? "picture" : "region");
  if (id === 9 && (!done[1] || facts.proposal === "yes")) {
    return vision(facts.visionStep !== "parts" ? "parts" : facts.proposal === "yes" ? "discard" : "picture");
  }
  if (id === 7 || id === 9 || (id === 11 && done[1])) {
    const help = facts.detected === "0" ? "empty" : facts.detected && id === 11 ? "missingBars" : undefined;
    return { ...vision(facts.visionStep === "output" ? "detect" : "output", help), jump: help === "empty" && id !== 11 ? 11 : undefined };
  }
  if ([10, 12, 14].includes(id)) {
    if (!batch.main) return { target: "startList", help: "noMain" };
    const help = batch.finished && !batch.success ? "mismatch" : undefined;
    return id === 14 ? { panel: "production", help } : { panel: "workspace", target: "run", help };
  }
  return {};
}
