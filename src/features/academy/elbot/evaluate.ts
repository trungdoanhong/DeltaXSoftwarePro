import type { DeviceInfo, DryRunReport, WorkerInfo } from "../../../api/types";
import { runKey, type Observer, type TaskFact } from "../../../workspace/tasks";
import { switches } from "../../dryview/load";
import { corners, destinations, hasTool, interrupted, pick, program, sameXYZ, slots, taughtAt, validTray, type Vars } from "./course";

export function verifyTransfer(report: DryRunReport, device: string, id: number) {
  if (report.verdict !== "completed" || report.collisions?.length || report.problems?.length) return false;
  const arm = report.devices.find(d => d.id === device && d.profile === "elbot" && d.simulated);
  const changes = switches(arm?.robot?.path ?? []);
  const places = destinations(id);
  return changes.length === places.length * 2 && places.every((slot, i) => {
    const on = changes[i * 2], off = changes[i * 2 + 1];
    return on.on && !off.on && sameXYZ(on.at, pick) && sameXYZ(off.at, slot);
  });
}

export function evidence(id: number, d: DeviceInfo, vars: Vars, task: Observer, worker?: WorkerInfo) {
  const r = d.state.robot;
  const device = d.config.id;
  const connected = d.connection === "connected" && !!r && d.config.link.type === "simulated";
  const homed = connected && r.homed === "homed" && !r.stopped && r.positionTrusted;
  const tcpOk = hasTool(d);
  const { facts, trial, history } = task;
  const ordered = (...events: [TaskFact, string][]) => {
    let n = 0;
    for (const event of history) {
      if (events[n][0] === event.fact && events[n][1] === event.value && ++n === events.length) return true;
    }
    return false;
  };
  const ready = homed && !!r.joints && r.joints.length === 6 &&
    r.joints.every((v, i) => Math.abs(v - (i === 4 ? -90 : 0)) < .1);
  const taught = taughtAt(vars.Pick, pick);
  const placed = taughtAt(vars.Place, corners.A);
  const tray = validTray(vars.Tray);
  const count = vars.ElbotCount?.value;
  const total = id === 7 ? 1 : id === 9 ? 2 * slots.length : slots.length;
  const stop = history.reduce((last, e, i) => e.fact === "driveRead" && e.value === "stopped" ? i : last, -1);
  const recovering = stop >= 0 && history.slice(stop + 1).some(e => e.fact === "home" && e.value === device) && homed;
  const reset = recovering && history.slice(stop + 1).some(e => e.fact === "reconciled" && e.value === String(interrupted));
  const setup = homed && tcpOk && taught && (id === 7 ? placed : tray) &&
    (id !== 8 || facts.traySaved === "Tray") && (id !== 10 || reset);
  const created = !!facts.created;
  const checked = setup && created && !!trial && trial.program === facts.created && trial.source === program(id, device)
    && verifyTransfer(trial.report, device, id);
  const off = r?.outputs.some(p => !p.analog && p.index === 0 && p.value === 0) === true;
  const done = checked && worker?.program === facts.created && worker?.state === "completed" &&
    facts.runProof === runKey(worker) && count?.type === "number" && count.value === total && off && !r?.endEffector.on;
  const pin = device + "/0";
  const tasks = (): boolean[] => {
    switch (id) {
      case 1: return [connected, facts.anglesRead === device && r?.joints?.length === 6, !!facts.driveRead && !!r?.drives];
      case 2: return [facts.home === device && homed, ordered(["home", device], ["ready", device]), ready];
      case 3: return [ordered(["baseStep", "x5"]), ordered(["baseStep", "x5"], ["baseStep", "x-5"]), ready];
      case 4: return [tcpOk, ready, ready && Math.abs((r.position?.z ?? 0)-700) < .1];
      case 5: return [facts.inputs === device, facts.pinOn === pin,
        ordered(["pinOn", pin], ["pinOff", pin]) && off];
      case 6: return [homed && tcpOk, ordered(["taught", "Pick"]) && taught, ordered(["taught", "Place"]) && placed];
      case 10: return [recovering, reset, !!checked, !!done];
      default: return [setup, created, !!checked, !!done];
    }
  };
  return { tasks: tasks(), connected, homed, ready, tcpOk, recovering, reset, setup, checked, total,
    count: count?.type === "number" ? count.value : 0 };
}
