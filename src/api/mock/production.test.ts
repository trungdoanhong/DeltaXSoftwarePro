import { afterEach, beforeEach, describe, expect, it } from "vitest";
import type { ApiError } from "../types";
import { mockApi as api } from "./index";
import { resetProductionMock } from "./production";
import { db } from "./state";

const sleep = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));
const all = () => api.productionReport(0, Number.MAX_SAFE_INTEGER);

async function eventually<T>(check: () => Promise<T | null | undefined | false>, timeoutMs = 4000): Promise<T> {
  const started = Date.now();
  for (;;) {
    const found = await check();
    if (found) return found;
    if (Date.now() - started > timeoutMs) throw new Error("timed out");
    await sleep(15);
  }
}

async function rejection(promise: Promise<unknown>): Promise<ApiError> {
  try {
    await promise;
  } catch (e) {
    return e as ApiError;
  }
  throw new Error("expected the call to be rejected");
}

let made: string[] = [];
async function program(name: string, source: string): Promise<string> {
  const meta = await api.createProgram(name, source);
  made.push(meta.id);
  return meta.id;
}

beforeEach(() => {
  resetProductionMock();
  made = [];
});

afterEach(async () => {
  await api.stopAllPrograms();
  await api.setProjectStartList([]);
  for (const id of made) await api.deleteProgram(id);
  db.vars.delete("t.made");
  db.cell = { mode: "ready", fault: null, quarantined: [], running: [] };
  resetProductionMock();
});

describe("mock production slice", () => {
  it("cleans the setup like the core", async () => {
    expect(await api.setProductionSetup({ countVar: " #t.made ", shifts: [840, 360, 840] })).toEqual({
      countVar: "t.made",
      shifts: [360, 840],
    });
    expect(await api.productionSetup()).toEqual({ countVar: "t.made", shifts: [360, 840] });
    expect((await rejection(api.setProductionSetup({ countVar: null, shifts: [1440] }))).code).toBe("invalidArgument");
    expect((await rejection(api.setProductionSetup({ countVar: "two words", shifts: [] }))).code).toBe("invalidArgument");
  });

  it("writes a run of Run project with what the count variable rose by", async () => {
    await api.setProductionSetup({ countVar: "t.made", shifts: [] });
    await api.setVar("t.made", { type: "number", value: 5 }, false);
    const id = await program("t-make", "#t.made = #t.made + 1\ndelay(30)\n#t.made = #t.made + 1\n");

    // A single program started from the editor is a test, not production.
    await api.runProgram(id);
    await eventually(async () => db.workers.get(id)?.state === "completed");
    expect((await all()).runs).toEqual([]);

    await api.setProjectStartList([id]);
    await api.runProject();
    const report = await eventually(async () => {
      const r = await all();
      return r.runs[0]?.end ? r : null;
    });
    expect(report.runs).toHaveLength(1);
    expect(report.runs[0]).toMatchObject({ product: null, door: "app", end: "finished", count: 2, countInRange: 2, programs: [id] });
    expect(report.total).toMatchObject({ runs: 1, count: 2, faults: 0 });
    expect(report.products).toHaveLength(1);
  });

  it("says who stopped a run and refuses to clear while it runs", async () => {
    const id = await program("t-loop", "LABEL AGAIN\ndelay(20)\nJUMP AGAIN\n");
    await api.setProjectStartList([id]);
    await api.runProject();
    expect((await all()).runs[0]).toMatchObject({ end: null, endedAt: null, count: null });
    expect((await rejection(api.clearProduction())).code).toBe("busy");
    await api.stopAll();
    const report = await eventually(async () => {
      const r = await all();
      return r.runs[0]?.end ? r : null;
    });
    expect(report.runs[0]).toMatchObject({ end: "halted", endedBy: "app" });

    await api.clearProduction();
    expect((await all()).total.runs).toBe(0);
  });

  it("changes the product while the cell runs: the new product's job, and the run ends as a changeover", async () => {
    const practice = await api.visionPractice();
    expect(practice.parts.length).toBeGreaterThanOrEqual(2);
    const only = async (keep: number) =>
      api.visionSaveJob({ ...practice, id: "", name: `t-only-${keep}`, parts: practice.parts.map((p, i) => ({ ...p, enabled: i === keep })) });
    const [first, second] = [await only(0), await only(1)];
    const look = 'detect("Parts camera", "Parts")\nreadDetection("Parts", 0, "P")\n';
    const id = await program(
      "t-changeover",
      `${look}#t.first = #VisionItems.P.Label\nselectProduct("CODE-B")\n${look}#t.second = #VisionItems.P.Label\n`,
    );
    const other = await program("t-other", "delay(10)\n");
    const product = (name: string, code: string, programs: string[], job: string) => ({
      id: "",
      name,
      code,
      programs,
      jobs: [{ role: "Parts camera", job }],
    });
    const base = await api.operatorSetup();
    try {
      // Every product names a job for each role.
      const missing = await rejection(
        api.setOperatorSetup({ ...base, products: [product("A", "", [id], first.id), { ...product("B", "", [id], second.id), jobs: [] }] }),
      );
      expect(missing.message).toContain("Parts camera");
      await api.setOperatorSetup({
        ...base,
        products: [product("A", "", [id], first.id), product("B", "CODE-B", [id], second.id), product("C", "", [other], first.id)],
        product: null,
      });
      await api.operatorRun();
      const report = await eventually(async () => {
        const r = await all();
        return r.runs.length === 2 && r.runs.every((run) => run.end) ? r : null;
      });
      const runs = [...report.runs].sort((a, b) => a.id - b.id).map((r) => [r.name, r.end]);
      expect(runs).toEqual([
        ["A", "changeover"],
        ["B", "finished"],
      ]);
      const label = (name: string) => db.vars.get(name)?.value;
      expect(label("t.first")).toEqual({ type: "text", value: practice.parts[0].name });
      expect(label("t.second")).toEqual({ type: "text", value: practice.parts[1].name });
      expect((await api.operatorSetup()).product).toBe("product-2");
    } finally {
      await api.setOperatorSetup({ ...base, revision: (await api.operatorSetup()).revision });
      await api.visionDeleteJob(first.id);
      await api.visionDeleteJob(second.id);
      db.vars.delete("t.first");
      db.vars.delete("t.second");
    }
  });
});
