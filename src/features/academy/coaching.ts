import { byId, isBatch } from "./curriculum";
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
  return complete ? "tray" : byId(id).scene;
}

export function advice(id: number, done: boolean[], app: AppState, device: DeviceInfo, facts: Facts, batch = batchState(app, facts, byId(id).skill === "operator")): Advice {
  const { skill } = byId(id);
  const robot = device.state.robot;
  const p = robot?.position;
  const control = (target: string, help?: string) => ({ panel: "control", target, help });
  const vision = (target: string, help?: string) =>
    ({ panel: "vision", target: facts.visionStep === "other" ? "visionJob" : target, help });
  if (device.connection !== "connected") return { help: "connect" };
  if (robot?.stopped) return control("home", "stopHelp");
  if (done.every(Boolean)) return {};
  if (skill === "matrix" && !done[0]) return { panel: "variables", target: "tray" };
  if (skill === "fixed" && !done[0]) return { help: "points", jump: 5 };
  if (["wrist", "position", "vacuum", "points", "batch", "feed", "matrix"].includes(skill)) {
    if (robot?.homed !== "homed" || !robot.positionTrusted || !p) return control("home", skill === "wrist" ? undefined : "home");
    if (robot.endEffector?.on && skill !== "vacuum") return control("toolOff", "off");
    if (skill === "wrist") {
      if ((p.w ?? 0) < 0 || (!done[1] && p.w)) return control("home", "resetPose");
      return control(done[1] && p.w ? "W−" : "W+");
    }
    if (skill === "position") {
      if (p.z < -672 || p.x < 0 || p.x > 20 || p.x % 10 || ![0, -10].includes(p.y)) return control("home", "resetPose");
      if ((!done[0] || !done[1]) && app.settings?.jog.step !== 10) return control("step-10");
      return control(!done[0] ? "X+" : !done[1] ? "Y−" : "move");
    }
    if (skill === "vacuum") {
      if (robot.endEffector?.on) return control("toolOff");
      return done[0] ? control("toolOn") : control("home", "resetPose");
    }
    if (skill === "points") {
      const [point, x, y, z] = taught[done.indexOf(false)];
      return Math.hypot(p.x - x, p.y - y, p.z - z) < 0.1 ? { ...control("point"), point } : control("move");
    }
  }
  if ((skill === "fixed" || skill === "feed") && facts.created && !facts.assembled) return {};
  if (skill === "tour" && !done[1]) return { panel: "workspace", target: "table" };
  if (skill === "fixed" && done[1]) return { panel: "program", target: "dry", help: facts.dry === "failed" ? "dryFail" : undefined };
  if (skill === "feed" && done[0] && !done[1]) return { panel: "program", target: "programRun" };
  if (skill === "scale" && !done[0]) return vision("calibration", facts.calibration ? "calHelp" : undefined);
  if (facts.barsVisible === "no" && facts.proposal !== "yes" &&
      ((skill === "model" && !done[1] && facts.visionStep === "parts") || (skill === "region" && facts.visionStep === "image"))) {
    return { ...vision(skill === "model" || facts.drawing === "yes" ? "picture" : "region", "empty"), jump: 11 };
  }
  if (skill === "region" && !done[1]) return vision(facts.visionStep !== "image" ? "image" : facts.drawing === "yes" ? "picture" : "region");
  if (skill === "model" && (!done[1] || facts.proposal === "yes")) {
    return vision(facts.visionStep !== "parts" ? "parts" : facts.proposal === "yes" ? "discard" : "picture");
  }
  if (skill === "model" && facts.output && Number(facts.detected) > 0) return {};
  if (skill === "region" || skill === "model" || (skill === "feed" && done[1])) {
    const help = facts.detected === "0" ? "empty" : facts.detected && skill === "feed" ? "missingBars" : undefined;
    return { ...vision(facts.visionStep === "output" ? "detect" : "output", help), jump: help === "empty" && skill !== "feed" ? 11 : undefined };
  }
  if (isBatch(skill)) {
    if (!batch.main) return { target: "startList", help: "noMain" };
    if (batch.countsOK && !batch.success && facts.rejected !== batch.key) return {};
    const help = batch.countsOK && !batch.success ? "misplaced" : batch.finished && !batch.success ? "mismatch" : undefined;
    return skill === "operator" ? { panel: "production", help } : { panel: "workspace", target: "run", help };
  }
  return {};
}
