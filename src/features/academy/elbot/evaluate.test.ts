import { describe, expect, it } from "vitest";
import type { DeviceInfo, DryRunReport, VarValue, WorkerInfo } from "../../../api/types";
import { elbotAcademy } from "../../../i18n/elbotAcademy";
import { runKey, type Observer, type TaskFact } from "../../../workspace/tasks";
import { trayValue } from "../../paths/tray";
import { decode, grade } from "../progress";
import { answers, destinations, ids, practiceRobot, program, samples, slots, validTray, type Vars } from "./course";
import { evidence, verifyTransfer } from "./evaluate";
import { replay } from "./replay";

function variables(values: Record<string, VarValue>): Vars {
  return Object.fromEntries(Object.entries(values).map(([name, value]) =>
    [name, { name, value, persistent: true, updatedAt: 0 }]));
}

const arm = {
  config: { id: "robot0", profile: "elbot", link: { type: "simulated", model: "elbot" },
    options: { toolLength: 60, endEffector: "vacuum" } },
  connection: "connected",
  state: { robot: { homed: "homed", positionTrusted: true, position: { x: 0, y: 740, z: 700 },
    joints: [0, 0, 0, 0, -90, 0], drives: {}, endEffector: { on: false },
    outputs: [{ analog: false, index: 0, value: 0 }] } },
} as unknown as DeviceInfo;

function observed(step: number, ...events: [TaskFact, string][]): Observer {
  return { step, attempt: Symbol(), key: "test", history: events.map(([fact, value]) => ({ fact, value })),
    facts: Object.fromEntries(events) };
}

function report(id: number) {
  return { verdict: "completed", devices: [{ id: "robot0", profile: "elbot", simulated: true,
    robot: { path: replay(id).points } }] } as DryRunReport;
}

it("requires an isolated Elbot simulator and the project marker", () => {
  const vars = variables({ ElbotAcademy: { type: "number", value: 1 } });
  expect(practiceRobot([arm], vars)).toBe(arm);
  expect(practiceRobot([arm], {})).toBeNull();
  expect(practiceRobot([arm, arm], vars)).toBeNull();
  const other = (link: unknown) => ({ ...arm, config: { ...arm.config, link } }) as DeviceInfo;
  expect(practiceRobot([other({ type: "serial" })], vars)).toBeNull();
  expect(practiceRobot([other({ type: "simulated", model: "delta-x" })], vars)).toBeNull();
  expect(() => program(8, "robot0\nrobot1")).toThrow();
});

it("provides ten complete bilingual lessons with finite six-joint replays and separate grades", () => {
  expect(ids).toHaveLength(10);
  expect(answers).toHaveLength(ids.length);
  let progress = decode(null, ids);
  for (const id of ids) {
    const ev = evidence(id, arm, {}, observed(id));
    const fields = ["title", "goal", "challenge", "look", "hint", "quiz", ...ev.tasks.map((_, i) => String(i+1))];
    for (const dict of Object.values(elbotAcademy)) for (const field of fields) {
      expect(dict["armLab." + id + "." + field]?.trim()).toBeTruthy();
    }
    const clip = replay(id);
    expect(clip.durationMs).toBeGreaterThan(0);
    expect(clip.points.every(p => p.joints?.length === 6 && p.joints.every(Number.isFinite))).toBe(true);
    if (id >= 7) {
      expect(verifyTransfer(report(id), "robot0", id)).toBe(true);
      expect(clip.points.at(-1)).toMatchObject({ z: 400, tool: false });
      expect(clip.releases.length + clip.initial).toBe(ev.total);
    }
    progress = grade(progress, id, "solo", 1);
  }
  expect(Math.max(...replay(3).points.map(p => p.x))).toBe(5);
  expect(decode(JSON.stringify(progress), ids).done).toEqual(ids);
  expect(progress.results[10]).toMatchObject({ best: 90, independent: true });
});

describe("control tasks", () => {
  const vars = variables(samples(7));
  const steps = (id: number, ...events: [TaskFact, string][]) => evidence(id, arm, vars, observed(id, ...events)).tasks;
  it("checks diagnostics, Home before Ready and both Cartesian steps", () => {
    expect(steps(1)).toEqual([true, false, false]);
    expect(steps(1, ["anglesRead","robot0"], ["driveRead","robot0"]).every(Boolean)).toBe(true);
    expect(steps(2, ["ready","robot0"], ["home","robot0"]).every(Boolean)).toBe(false);
    expect(steps(2, ["home","robot0"], ["ready","robot0"]).every(Boolean)).toBe(true);
    expect(steps(3, ["baseStep","x-5"], ["baseStep","x5"]).every(Boolean)).toBe(false);
    expect(steps(3, ["baseStep","x5"], ["baseStep","x-5"]).every(Boolean)).toBe(true);
  });
  it("checks the tool, input read, D0 pulse and explicitly taught points", () => {
    expect(steps(4).every(Boolean)).toBe(true);
    const tool = { ...arm, config: { ...arm.config, options: { ...arm.config.options, toolLength: 50 } } };
    expect(evidence(4, tool, vars, observed(4)).tasks.every(Boolean)).toBe(false);
    expect(steps(5, ["inputs","robot0"], ["pinOn","robot0/1"], ["pinOff","robot0/0"]).every(Boolean)).toBe(false);
    expect(steps(5, ["inputs","robot0"], ["pinOn","robot0/0"], ["pinOff","robot0/0"]).every(Boolean)).toBe(true);
    expect(steps(6)).toEqual([true, false, false]);
    expect(steps(6, ["taught","Pick"], ["taught","Place"]).every(Boolean)).toBe(true);
  });
});

it("rejects reversed trays, wrong drops, collisions, stale runs and modified source", () => {
  expect(validTray(variables({ Tray: trayValue([...slots].reverse()) }).Tray)).toBe(false);
  const trial = report(8);
  expect(verifyTransfer(trial, "robot1", 8)).toBe(false);
  expect(verifyTransfer(report(10), "robot0", 8)).toBe(false);
  expect(verifyTransfer({ ...trial, collisions: [{}] } as DryRunReport, "robot0", 8)).toBe(false);
  const worker = { program: "sample", startedAt: 99, state: "completed" } as WorkerInfo;
  const task = observed(8, ["created", "sample"], ["traySaved", "Tray"], ["runProof", runKey(worker)]);
  const vars = variables({ ...samples(9), ElbotCount: { type: "number", value: 8 } });
  const passed = () => evidence(8, arm, vars, task, worker).tasks.every(Boolean);
  expect(passed()).toBe(false);
  task.trial = { program: "sample", source: program(8, "robot0"), report: trial };
  expect(passed()).toBe(true);
  const active = structuredClone(arm);
  active.state.robot!.outputs[0].value = 1;
  expect(evidence(8, active, vars, task, worker).tasks.every(Boolean)).toBe(false);
  worker.startedAt = 100;
  expect(passed()).toBe(false);
  worker.startedAt = 99;
  task.trial.source += "G28";
  expect(passed()).toBe(false);
});

it("requires reconciliation after the most recent STOP, even if a full tray was previously recorded", () => {
  const vars = variables({ ...samples(10), ElbotCount: { type: "number", value: 8 } });
  const events: [TaskFact, string][] = [["driveRead", "stopped"], ["home", "robot0"], ["reconciled", "3"]];
  expect(evidence(10, arm, vars, observed(10, ...events)).reset).toBe(true);
  expect(evidence(10, arm, vars, observed(10, ...events, ["driveRead","stopped"], ["home","robot0"])).reset).toBe(false);
  expect(destinations(10)).toEqual(slots.slice(3));
});
