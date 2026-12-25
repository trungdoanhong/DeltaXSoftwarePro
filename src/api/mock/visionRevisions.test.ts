// The set-up as a shared document: the mock refuses what the core refuses, in the same words.
import { beforeAll, describe, expect, it } from "vitest";
import examples from "../../../fixtures/vision/job-tuning.json";
import { api } from "..";
import { toApiError } from "../errors";
import type { ApiError, CoreEvent, VisionJob } from "../types";
import { db, subscribe } from "./state";
import { onlyTuned } from "./vision";

async function rejection(p: Promise<unknown>): Promise<ApiError> {
  try {
    await p;
  } catch (e) {
    return toApiError(e);
  }
  throw new Error("nothing was refused");
}

describe("the Vision set-up is one document for every window", () => {
  let job: VisionJob;
  beforeAll(async () => {
    job = await api.visionPractice(true);
  });

  it("refuses an old copy and keeps what was saved", async () => {
    const saved = await api.visionSaveJob({ ...job, output: { ...job.output, maxParts: 3 } });
    expect(saved.revision).toBeGreaterThan(job.revision!);
    const refused = await rejection(api.visionSaveJob({ ...job, output: { ...job.output, maxParts: 5 } }));
    expect(refused.code).toBe("conflict");
    expect(refused.message).toBe(`vision job "${job.name}" is at revision ${saved.revision}, not ${job.revision}: it was saved by someone else`);
    expect((await api.visionState()).jobs.find((j) => j.id === job.id)?.output.maxParts).toBe(3);
    // The same again is no change.
    expect((await api.visionSaveJob(saved)).revision).toBe(saved.revision);
    job = saved;
  });

  it("tells every window of a change", async () => {
    const heard: CoreEvent[] = [];
    const stop = subscribe((batch) => heard.push(...batch));
    job = await api.visionSaveJob({ ...job, output: { ...job.output, maxParts: 4 } });
    await new Promise((r) => setTimeout(r, 50));
    stop();
    expect(heard.some((e) => e.kind === "vision")).toBe(true);
  });

  it("lets a job only be tuned while a program runs", async () => {
    const cell = db.cell;
    db.cell = { ...cell, mode: "autoRunning", running: ["p1"] };
    try {
      job = await api.visionSaveJob({ ...job, output: { ...job.output, maxParts: 6 } });
      const refused = await rejection(api.visionSaveJob({ ...job, name: "Other" }));
      expect(refused.code).toBe("cellAuto");
      expect(refused.message).toContain("Stop “p1” first");
      expect((await rejection(api.visionDeleteJob(job.id))).code).toBe("cellAuto");
      const setup = (await api.visionState()).setups[0];
      expect((await rejection(api.visionSetCalibration(setup.camera, setup.calibration))).code).toBe("cellAuto");
    } finally {
      db.cell = cell;
    }
  });
});

describe("tuning a job", () => {
  it("is what the core calls tuning", () => {
    expect(examples.changes.length).toBeGreaterThan(20);
    for (const { at, value, tuned } of examples.changes) {
      const next = JSON.parse(JSON.stringify(examples.job)) as Record<string, unknown>;
      const keys = at.split("/").slice(1);
      const last = keys.pop()!;
      const parent = keys.reduce((o, k) => o[k] as Record<string, unknown>, next);
      parent[last] = value;
      expect(onlyTuned(examples.job as unknown as VisionJob, next as unknown as VisionJob), at).toBe(tuned);
    }
  });
});
