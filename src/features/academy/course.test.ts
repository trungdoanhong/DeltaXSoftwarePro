import { expect, it } from "vitest";
import type { DeviceInfo, ProjectInfo, VarEntry } from "../../api/types";
import { guide } from "../../i18n/guide";
import { templates } from "../../i18n/templates";
import { useApp, type AppState } from "../../store/app";
import { observeTask, projectKey, runKey, taskReporter, useTask } from "../../workspace/tasks";
import { trayValue } from "../paths/tray";
import { defaultTray, feederRobot, feederSlots, FEEDER_MODEL, FEEDER_PROFILE, FEEDER_TABLE_Z, readFeederTray, validFeederTray } from "../templates/feeder";
import { evaluateLesson, feedSource, fixedSource, course, lessons, readProgress, taught } from "./course";

it("provides 15 bilingual guides and restores only known lessons", () => {
  expect(Object.keys(guide.vi)).toEqual(Object.keys(guide.en));
  expect(lessons).toHaveLength(15);
  expect(course.every(row => row.panels.length && row.panels[0])).toBe(true);
  for (const n of lessons) for (const key of [1, 2, 3, "why"]) {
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
  expect(evaluateLesson(12, app, robot, { running }, [])).toEqual([true, true, true]);
  expect(evaluateLesson(14, app, robot, { running }, ["journal"])[2]).toBe(false);
  expect(evaluateLesson(14, app, robot, { setup: "yes", operator: running }, ["journal"])).toEqual([true, true, true]);
  run.startedAt++;
  expect(evaluateLesson(10, app, robot, { running }, [])[2]).toBe(false);
  app.vars["Practice.PutDown"] = number(11);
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
