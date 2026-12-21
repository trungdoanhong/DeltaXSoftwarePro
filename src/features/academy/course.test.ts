import { expect, it } from "vitest";
import type { DeviceInfo, ProjectInfo, VarEntry } from "../../api/types";
import { guide } from "../../i18n/guide";
import { templates } from "../../i18n/templates";
import { useApp, type AppState } from "../../store/app";
import { observeTask, projectKey, runKey, taskReporter, useTask } from "../../workspace/tasks";
import { trayValue } from "../paths/tray";
import { defaultTray, feederRobot, feederSlots, FEEDER_MODEL, FEEDER_PROFILE, FEEDER_TABLE_Z, readFeederTray, validFeederTray } from "../templates/feeder";
import { inspectionKey } from "./inspection";
import { advice, lessonScene } from "./coaching";
import { assessExam, batchState, evaluateLesson, feedSource, fixedSource, course, lessons, readProgress, taught } from "./course";

it("provides 15 bilingual guides and restores only known lessons", () => {
  expect(Object.keys(guide.vi)).toEqual(Object.keys(guide.en));
  expect(lessons).toHaveLength(15);
  expect(course.every(row => row.panels.length && row.panels[0])).toBe(true);
  for (const n of lessons) for (const key of [1, 2, 3, "why", "goal", "hint", "quiz", "yes", "no"]) {
    for (const dict of [guide.en, guide.vi]) expect(dict["guide." + n + "." + key]?.trim()).toBeTruthy();
  }
  expect(readProgress("{")).toEqual({ step: 1, done: [] });
  expect(readProgress('{"step":16,"done":[5,2,5,-1]}')).toEqual({ step: 1, done: [2, 5] });
});

it("ignores late reports across attempts and projects with reused names", () => {
  const before = useApp.getState().project;
  const project = { path: "/example", createdAt: 1 } as ProjectInfo;
  try {
    useApp.setState({ project });
    observeTask(projectKey(project), 7);
    const late = taskReporter();
    observeTask(projectKey(project), 9);
    late("image");
    const report = taskReporter();
    report("parts");
    expect(useTask.getState().observer?.facts).toEqual({ parts: "yes" });
    report("sample", "pending");
    report("detected", "3");
    expect(useTask.getState().observer?.facts.detected).toBeUndefined();
    taskReporter()("detected", "3");
    expect(useTask.getState().observer?.facts.detected).toBe("3");
    taskReporter()("sample");
    expect(useTask.getState().observer?.facts.detected).toBeUndefined();
    useApp.setState({ project: { ...project, createdAt: 2 } });
    useApp.setState({ project });
    observeTask(projectKey(project), 9);
    report("sample");
    expect(useTask.getState().observer?.facts).toEqual({});
  } finally {
    useApp.setState({ project: before });
    useTask.setState({ observer: null });
  }
});

it("recognizes only a single simulated D600 with the matching wrist and table", () => {
  const config = { profile: FEEDER_PROFILE, link: { type: "simulated", model: FEEDER_MODEL },
    options: { extraAxes: 1, tableZ: FEEDER_TABLE_Z } };
  const robot = { config } as DeviceInfo;
  expect(feederRobot([robot])).toBe(robot);
  expect(feederRobot([robot, robot])).toBeNull();
  for (const change of [{ link: { type: "tcp" } }, { options: { extraAxes: 0 } }, { profile: "delta-x-3" }]) {
    expect(feederRobot([{ config: { ...config, ...change } } as DeviceInfo])).toBeNull();
  }
});

it("round trips each tray size and leaves malformed and out-of-reach grids alone", () => {
  for (const rows of [1, 2]) for (const columns of [1, 2, 3, 4]) {
    const spec = { ...defaultTray, rows, columns, offset: 5 };
    expect(readFeederTray(trayValue(feederSlots(spec)))).toEqual(spec);
  }
  const slots = feederSlots(defaultTray);
  slots[1].y++;
  expect(readFeederTray(trayValue(slots))).toBeNull();
  expect(validFeederTray({ rows: 2, columns: 4, pitch: 64, offset: 80 })).toBe(false);
  expect(validFeederTray({ ...defaultTray, pitch: NaN })).toBe(false);
});

it("requires a fresh completion, matching pick and release deltas and the operator origin", () => {
  const number = (value: number) => ({ value: { type: "number", value } }) as VarEntry;
  const run = { program: "main", startedAt: 100, state: "completed" };
  const app = { programs: { main: { id: "main", startOrder: 0 } }, workers: { main: run },
    vars: { Tray: { value: trayValue(feederSlots({ ...defaultTray, rows: 2 })) }, Made: number(6),
      StartTaken: number(7), StartPlaced: number(6), "Practice.Taken": number(13), "Practice.PutDown": number(12) } } as unknown as AppState;
  const robot = { state: { robot: { homed: "homed", positionTrusted: true } } } as DeviceInfo;
  const running = runKey(run);
  const inspected = inspectionKey(running, { ...defaultTray, rows: 2 });
  expect(evaluateLesson(12, app, robot, { running }, [])).toEqual([true, true, false]);
  expect(evaluateLesson(12, app, robot, { running, inspected }, [])).toEqual([true, true, true]);
  expect(evaluateLesson(14, app, robot, { running }, ["journal"])[2]).toBe(false);
  expect(evaluateLesson(14, app, robot, { setup: "yes", operator: running, inspected }, ["journal"])).toEqual([true, true, true]);
  const exam = { created: "main", dry: "main", region: "yes", output: "yes", detected: "3", running, inspected, qualified: running };
  const result = (changes = {}) => {
    const facts = { ...exam, ...changes };
    return assessExam(batchState(app, facts, false), facts);
  };
  expect(result()).toMatchObject({ pass: true, score: 100 });
  expect(result({ qualified: "earlier" })).toMatchObject({ pass: false, score: 80 });
  expect(result({ inspected: "earlier" }).score).toBe(80);
  expect(result({ detected: "2" }).score).toBe(60);
  expect(result({ dry: "another" }).ready).toBe(false);
  expect(result({ created: "another" }).score).toBe(40);
  expect(lessonScene(12, batchState(app, { running, inspected }, false).success)).toBe("tray");
  run.startedAt++;
  expect(batchState(app, { running }, false)).toMatchObject({ current: false, placed: 0, picked: 0, released: 0 });
  expect(lessonScene(12, false)).toBe("transfer");
  expect(evaluateLesson(10, app, robot, { running }, [])[2]).toBe(false);
  app.vars["Practice.PutDown"] = number(11);
  expect(batchState(app, { running: runKey(run) }, false)).toMatchObject({ placed: 5, success: false });
  expect(evaluateLesson(12, app, robot, { running: runKey(run) }, [])[2]).toBe(false);
});

it("uses the exact lesson programs exercised by the Rust simulator", async () => {
  const guard = templates.en["templates.feeder.only"];
  const fixture = { fixed: fixedSource("robot0", guard), feed: feedSource("robot0", guard),
    points: Object.fromEntries(taught.map(([key, x, y, z]) => [key, { type: "point3", value: { x, y, z } }])) };
  const env = (globalThis as { process?: { env: Record<string, string | undefined> } }).process?.env;
  // @ts-expect-error -- Node types are absent from the frontend build.
  const { readFileSync, writeFileSync } = await import("node:fs");
  const path = new URL("../../../fixtures/templates/academy.json", import.meta.url);
  if (env?.UPDATE_FIXTURES) writeFileSync(path, JSON.stringify(fixture, null, 2) + "\n");
  expect(JSON.parse(readFileSync(path, "utf8"))).toEqual(fixture);
});

it("points at the next jog and requires the return press as well as zero wrist angle", () => {
  const position = { x: 0, y: 0, z: -608, w: 0 };
  const robot = { homed: "homed", positionTrusted: true, stopped: false, position };
  const device = { connection: "connected", state: { robot } } as DeviceInfo;
  const app = { settings: { jog: { step: 5 } }, vars: {}, programs: {}, workers: {} } as AppState;
  const cue = (n: number, facts = {}) => advice(n, evaluateLesson(n, app, device, facts, []), app, device, facts);
  expect(cue(2).target).toBe("W+");
  position.w = 5;
  expect(cue(2, { turned: "yes", jog: "w+" }).target).toBe("W−");
  position.w = 0;
  expect(cue(2, { turned: "yes", jog: "w+" }).target).toBe("W+");
  expect(cue(2, { turned: "yes", jog: "w-" })).toEqual({});
  expect(cue(3).target).toBe("step-10");
  app.settings!.jog.step = 10;
  expect(cue(3).target).toBe("X+");
  position.x = 20;
  expect(cue(3).target).toBe("Y−");
  position.y = -10;
  expect(cue(3).target).toBe("move");
  position.x = 30;
  expect(cue(3).help).toBe("resetPose");
  robot.stopped = true;
  expect(cue(3)).toMatchObject({ target: "home", help: "stopHelp" });
});

it("routes interrupted practice to prerequisites, preserving the existing part model", () => {
  const app = { vars: {}, programs: {}, workers: {} } as AppState;
  const device = { connection: "connected", state: { robot: {} } } as DeviceInfo;
  const cue = (n: number, facts = {}) => advice(n, evaluateLesson(n, app, device, facts, []), app, device, facts);
  expect(cue(6)).toEqual({ help: "points", jump: 5 });
  expect(cue(7, { image: "yes", visionStep: "image", drawing: "yes" }).target).toBe("picture");
  expect(cue(9, { parts: "yes", visionStep: "parts", barsVisible: "no" })).toMatchObject({ help: "empty", jump: 11 });
  const proposal = { parts: "yes", sample: "pending", proposal: "yes", visionStep: "parts" };
  expect(cue(9, proposal).target).toBe("discard");
  const sample = { ...proposal, proposal: "no", sample: "yes", visionStep: "output", output: "yes" };
  expect(cue(9, { ...sample, detected: "0" })).toMatchObject({ help: "empty", jump: 11 });
  expect(cue(9, { ...sample, detected: "3" })).toEqual({});
  const captured = { ...sample, detected: "3" };
  expect(evaluateLesson(9, app, device, captured, [])[2]).toBe(false);
  expect(evaluateLesson(9, app, device, captured, ["classified"])[2]).toBe(true);
  expect(cue(12).target).toBe("tray");
  expect(cue(14).target).toBe("startList");
  for (const n of [1, 2, 6, 7, 8, 9, 10, 12, 14]) {
    const { target } = cue(n);
    if (target) expect(guide.vi["guide.cue." + target]).toBeTruthy();
  }
});
