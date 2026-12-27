import { afterEach, beforeEach, describe, expect, it } from "vitest";
import type { ApiError, CoreEvent, WorkerInfo } from "../types";
import { devicesMock } from "./devices";
import { programsMock as api } from "./programs";
import { db, subscribe } from "./state";

let events: CoreEvent[] = [];
let unsubscribe = () => {};

const sleep = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));
const ofKind = <K extends CoreEvent["kind"]>(kind: K) =>
  events.filter((e): e is Extract<CoreEvent, { kind: K }> => e.kind === kind);

async function rejection(promise: Promise<unknown>): Promise<ApiError> {
  try {
    await promise;
  } catch (e) {
    return e as ApiError;
  }
  throw new Error("expected the call to be rejected");
}

/** Wait until the worker of a program reaches a final state. */
async function finished(id: string, timeoutMs = 4000): Promise<WorkerInfo> {
  const started = Date.now();
  for (;;) {
    const worker = db.workers.get(id);
    if (worker && ["completed", "failed", "faulted", "idle"].includes(worker.state)) return worker;
    if (Date.now() - started > timeoutMs) throw new Error(`worker ${id} did not finish: ${worker?.state}`);
    await sleep(10);
  }
}

beforeEach(() => {
  events = [];
  unsubscribe = subscribe((batch) => events.push(...batch));
});

afterEach(async () => {
  await api.stopAllPrograms();
  unsubscribe();
  for (const meta of await api.listPrograms()) {
    if (meta.id.startsWith("t-")) await api.deleteProgram(meta.id);
  }
  db.cell = { mode: "ready", fault: null, quarantined: [], running: [] };
});

describe("mock programs slice", () => {
  it("starts with two example programs and variables of every type", async () => {
    const programs = await api.listPrograms();
    expect(programs.map((p) => [p.id, p.name, p.file])).toEqual([
      ["pick-and-place", "Pick and place", "pick-and-place.gscript"],
      ["counting-loop", "Counting loop", "counting-loop.gscript"],
    ]);
    for (const meta of programs) {
      const doc = await api.getProgram(meta.id);
      expect((await api.gscriptValidate(doc.source)).ok).toBe(true);
    }
    const vars = await api.listVars();
    expect(vars.length).toBeGreaterThanOrEqual(12);
    expect(new Set(vars.map((v) => v.value.type))).toEqual(
      new Set(["null", "number", "text", "bool", "point2", "point3", "matrix", "list", "map"]),
    );
    expect((await api.listVars("Cycle.")).map((v) => v.name)).toEqual(["Cycle.Count", "Cycle.Done", "Cycle.Target"]);
  });

  it("creates, saves with revisions and reports conflicts", async () => {
    const meta = await api.createProgram("t-save", "G28\n");
    expect(meta).toMatchObject({ id: "t-save", name: "t-save", file: "t-save.gscript", revision: 1, defaultDevice: null });
    const saved = await api.saveProgram(meta.id, "G28\nG01 X1\n", 1);
    expect(saved.revision).toBe(2);
    // Unchanged text keeps the revision.
    expect((await api.saveProgram(meta.id, "G28\nG01 X1\n", 2)).revision).toBe(2);
    // A stale revision is a conflict and changes nothing.
    expect(await rejection(api.saveProgram(meta.id, "mine", 1))).toMatchObject({ code: "conflict" });
    expect((await api.getProgram(meta.id)).source).toBe("G28\nG01 X1\n");
    // Without an expected revision the save overwrites ("keep mine").
    expect((await api.saveProgram(meta.id, "mine")).revision).toBe(3);
    await sleep(30);
    expect(ofKind("program").filter((e) => e.program.id === meta.id).map((e) => e.program.revision)).toEqual([1, 2, 3]);
  });

  it("keeps the name as typed and makes a file-safe id from it", async () => {
    const meta = await api.createProgram("  T: Gắp   thả #2 ");
    expect(meta).toMatchObject({ id: "t-gap-tha-2", name: "T: Gắp thả #2", file: "t-gap-tha-2.gscript" });
    // Another name with the same slug gets its own id.
    const twin = await api.createProgram("T - gap tha (2)");
    expect(twin).toMatchObject({ id: "t-gap-tha-2-2", name: "T - gap tha (2)" });
    expect(await rejection(api.createProgram("   "))).toMatchObject({ code: "invalidArgument" });
  });

  it("renames: the id follows the name, the old id goes away", async () => {
    const a = await api.createProgram("t-a", "G28\n");
    await api.saveProgram(a.id, "G28\nG04 P10\n", 1);
    await api.createProgram("t-b");
    expect(await rejection(api.createProgram("T-A"))).toMatchObject({ code: "invalidArgument" });
    expect(await rejection(api.renameProgram(a.id, "t-b"))).toMatchObject({ code: "invalidArgument" });
    await sleep(30);
    events = [];

    const renamed = await api.renameProgram(a.id, "T first");
    expect(renamed).toMatchObject({ id: "t-first", name: "T first", file: "t-first.gscript", revision: 2 });
    expect(await rejection(api.getProgram(a.id))).toMatchObject({ code: "notFound" });
    expect((await api.getProgram("t-first")).source).toBe("G28\nG04 P10\n");
    await sleep(30);
    expect(events.map((e) => (e.kind === "programRemoved" ? `removed ${e.id}` : e.kind === "program" ? `program ${e.program.id}` : e.kind))).toEqual([
      "removed t-a",
      "program t-first",
    ]);

    // A new name with the same slug keeps the id.
    const same = await api.renameProgram("t-first", "T: First!");
    expect(same).toMatchObject({ id: "t-first", name: "T: First!", file: "t-first.gscript" });
    // The same name again changes nothing.
    expect(await api.renameProgram("t-first", "T: First!")).toEqual(same);
  });

  it("does not rename a running program to another id", async () => {
    const meta = await api.createProgram("t-busy", "delay(400)\n");
    await api.runProgram(meta.id);
    expect(await rejection(api.renameProgram(meta.id, "t-other"))).toMatchObject({ code: "busy" });
    await api.stopProgram(meta.id);
    expect((await api.renameProgram(meta.id, "t-other")).id).toBe("t-other");
  });

  it("deletes, and imports under the file's name", async () => {
    const a = await api.createProgram("t-gone");
    await api.deleteProgram(a.id);
    expect(await rejection(api.getProgram(a.id))).toMatchObject({ code: "notFound" });
    await sleep(30);
    expect(ofKind("programRemoved").map((e) => e.id)).toContain(a.id);
    const imported = await api.importProgram("/home/me/gcode/T-Import.GCODE");
    expect(imported).toMatchObject({ id: "t-import", name: "T-Import", file: "t-import.gcode" });
    const again = await api.importProgram("C:\\jobs\\T-Import.gcode");
    expect(again).toMatchObject({ id: "t-import-2", name: "T-Import 2", file: "t-import-2.gcode" });
  });

  it("runs a program: worker lines, output, variables and the cell mode", async () => {
    const meta = await api.createProgram("t-run", '#T.Count = 0\nFOR #T.i = 1 TO 3\n#T.Count = #T.Count + #T.i\nENDFOR\nlogMessage(#T.Count)\n');
    const worker = await api.runProgram(meta.id);
    expect(worker).toMatchObject({ program: meta.id, state: "running", revision: 1, error: null });
    expect(db.cell).toMatchObject({ mode: "autoRunning", running: [meta.id] });
    expect(await rejection(api.runProgram(meta.id))).toMatchObject({ code: "busy" });
    const done = await finished(meta.id);
    expect(done).toMatchObject({ state: "completed", line: null, error: null });
    expect(done.finishedAt).not.toBeNull();
    await sleep(60);
    expect(db.cell).toMatchObject({ mode: "ready", running: [] });
    expect(ofKind("cell").map((e) => e.cell.mode)).toEqual(["autoRunning", "ready"]);
    const lines = ofKind("worker").map((e) => e.worker.line).filter((l) => l !== null);
    expect(lines).toContain(1);
    expect(lines).toContain(5);
    expect(ofKind("workerOutput").map((e) => [e.output.level, e.output.text])).toEqual([
      ["info", "Started"],
      ["print", "6"],
      ["info", expect.stringMatching(/^Finished in /)],
    ]);
    expect(db.vars.get("T.Count")).toMatchObject({ value: { type: "number", value: 6 }, persistent: false });
    expect(ofKind("vars").flatMap((e) => e.changed.map((v) => v.name))).toContain("T.Count");
    await api.deleteVar("T.Count");
    await api.deleteVar("T.i");
  });

  it("ends a program in a delay without running the next line", async () => {
    const meta = await api.createProgram("t-end", "delay(30000)\n#T.AfterEnd = 1\n");
    await api.runProgram(meta.id);
    await api.finishProgram(meta.id);
    expect(await finished(meta.id)).toMatchObject({ state: "idle", error: null });
    expect(db.vars.has("T.AfterEnd")).toBe(false);
    expect(db.cell.mode).toBe("ready");
  });

  it("refuses to run a program with errors and stops a running one", async () => {
    const bad = await api.createProgram("t-bad", "IF #a > 1\nG28\n");
    expect(await rejection(api.runProgram(bad.id))).toMatchObject({ code: "scriptInvalid" });
    expect(db.cell.mode).toBe("ready");

    const loop = await api.createProgram("t-loop", "#T.n = 0\nWHILE 1\n#T.n = #T.n + 1\ndelay(20)\nENDWHILE\n");
    await api.runProgram(loop.id);
    await sleep(200);
    const stopped = await api.stopProgram(loop.id);
    expect(stopped).toMatchObject({ state: "idle", error: null });
    expect(db.cell).toMatchObject({ mode: "ready", running: [] });
    await sleep(30);
    expect(ofKind("worker").map((e) => e.worker.state)).toContain("stopping");
    await api.deleteVar("T.n");
  });

  it("fails with a clear message when a device line has no device", async () => {
    const meta = await api.createProgram("t-nodevice", "#T.z = -300\nG01 Z[#T.z]\n");
    await api.runProgram(meta.id);
    const done = await finished(meta.id);
    expect(done).toMatchObject({ state: "failed", line: 2, error: { code: "GSR1501", line: 2, severity: "error" } });
    expect(await rejection(api.setProgramDevice(meta.id, "robot99"))).toMatchObject({ code: "notFound" });
    await api.deleteVar("T.z");
  });

  it("refuses to run while the cell is faulted", async () => {
    const meta = await api.createProgram("t-fault", "#T.a = 1\n");
    db.cell = { ...db.cell, mode: "faulted" };
    expect(await rejection(api.runProgram(meta.id))).toMatchObject({ code: "cellFaulted" });
  });

  it("sets and deletes variables with events", async () => {
    await api.setVar("T.Speed", { type: "number", value: 120 }, true);
    expect(db.vars.get("T.Speed")).toMatchObject({ value: { type: "number", value: 120 }, persistent: true });
    expect(await rejection(api.setVar("1bad name", { type: "null" }, false))).toMatchObject({ code: "invalidArgument" });
    await expect.poll(() => ofKind("vars").flatMap((e) => e.changed.map((v) => v.name))).toContain("T.Speed");
    await api.deleteVar("T.Speed");
    expect(await rejection(api.deleteVar("T.Speed"))).toMatchObject({ code: "notFound" });
    await expect.poll(() => ofKind("vars").flatMap((e) => e.removed)).toContain("T.Speed");
  });

  it("lists reference items for the language and the device kind", async () => {
    const items = await api.gscriptReference();
    const names = (category: string) => items.filter((i) => i.category === category).map((i) => i.name);
    expect(names("keyword")).toEqual(expect.arrayContaining(["IF", "ENDFOR", "SWITCH", "FUNCTION", "JUMP"]));
    expect(names("primitive")).toEqual(expect.arrayContaining(["send", "assert", "waitUntil", "delay", "logMessage"]));
    expect(names("function")).toHaveLength(16);
    expect(names("deviceCommand")).toEqual(expect.arrayContaining(["G01", "G28", "M03"]));
    expect(items.every((i) => i.signature && i.summary)).toBe(true);
  });
});

it("keeps an intentional STOP during an Elbot command out of the worker's errors", async () => {
  const arm = await devicesMock.startDemo("elbot");
  const id = arm.config.id;
  try {
    const program = await api.createProgram("t-stop-elbot", "G28\ndelay(2000)\n");
    await api.runProgram(program.id);
    await expect.poll(() => !!db.devices.get(id)?.queue.inFlight).toBe(true);
    await devicesMock.stopAll();
    expect(await finished(program.id)).toMatchObject({ state: "idle", error: null });
    expect(db.cell.mode).toBe("ready");
    expect(db.devices.get(id)?.state.robot?.stopped).toBe(true);
  } finally {
    await devicesMock.disconnectDevice(id);
    await devicesMock.removeDevice(id);
  }

});

it("stops the belt a program started when the program ends early, not when it finishes", async () => {
  const { config } = await devicesMock.startDemo("x-conveyor");
  const running = () => db.devices.get(config.id)?.state.conveyor?.running;
  for (const [end, state, left] of [
    ["#Bad = 1 / 0", "failed", false],
    ["#Good = 1", "completed", true],
  ] as const) {
    const meta = await api.createProgram(`T belt ${state}`, `${config.id} M310 2\n${config.id} M311 50\n${end}\n`);
    await api.runProgram(meta.id);
    await expect.poll(running).toBe(true);
    expect((await finished(meta.id)).state).toBe(state);
    await sleep(50);
    expect(running()).toBe(left);
  }
  await devicesMock.removeDevice(config.id);
});

it("renames a point in saved code without changing similar names or quoted text", async () => {
  const point = { x: 1, y: 2, z: 3, w: 4, u: 5, v: 6 };
  await api.setVar("T.D1", { type: "point3", value: point }, true);
  const stamp = db.vars.get("T.D1")!.updatedAt;
  const doc = await api.createProgram("Rename test", "MOVE #T.D1\nG01 Z[#T.D1.Z+50] ; #T.D1\nprint('#T.D1')\nMOVE #T.D10");
  try {
    expect(await rejection(api.renamePoint("T.D1", "T.Bin", stamp + 1, point))).toMatchObject({ code: "conflict" });
    expect(await api.renamePoint("T.D1", "T.Bin", stamp, point)).toBe(1);
    expect((await api.getProgram(doc.id)).source).toBe("MOVE #T.Bin\nG01 Z[#T.Bin.Z+50] ; #T.D1\nprint('#T.D1')\nMOVE #T.D10");
    expect(db.vars.has("T.D1")).toBe(false);
    expect(db.vars.get("T.Bin")?.value).toEqual({ type: "point3", value: point });
  } finally {
    await api.deleteProgram(doc.id);
    db.vars.delete("T.D1");
    db.vars.delete("T.Bin");
  }
});
