import { describe, expect, it } from "vitest";
import type { ApiError, Diagnostic, ProgramMeta } from "../../api/types";
import { DocSession, hasErrors, sortDiagnostics, type SessionDeps } from "./docSession";

interface Deferred {
  promise: Promise<void>;
  open(): void;
}

function deferred(): Deferred {
  let open = () => {};
  const promise = new Promise<void>((resolve) => {
    open = resolve;
  });
  return { promise, open };
}

/** Let every promise that is already resolvable settle. */
async function settle() {
  for (let i = 0; i < 20; i++) await Promise.resolve();
}

const diagnostic = (patch: Partial<Diagnostic> = {}): Diagnostic => ({
  code: "GS1004",
  severity: "error",
  line: 1,
  column: 1,
  endColumn: 4,
  message: "Not known.",
  ...patch,
});

function setup(initial = "G28\n") {
  const timers: { id: number; fn: () => void; ms: number }[] = [];
  let nextTimer = 1;
  const server = { source: initial, revision: 1 };
  const saves: { source: string; expected: number | undefined }[] = [];
  /** The program id of every load and save, in order. */
  const asked: string[] = [];
  const checks: string[] = [];
  const control = {
    /** Fail the next save with this error. */
    failSave: null as ApiError | null,
    /** Fail the next load with this error. */
    failLoad: null as ApiError | null,
    /** Saves wait here before they answer. */
    holdSave: null as Deferred | null,
    /** Checks wait here before they answer. */
    holdCheck: null as Deferred | null,
    /** Loads wait here before they answer. */
    holdLoad: null as Deferred | null,
  };
  const meta = (): ProgramMeta => ({ id: "p1", name: "A", file: "a.gscript", defaultDevice: null, revision: server.revision, updatedAt: 0 });

  const deps: SessionDeps = {
    load: async (id) => {
      asked.push(`load ${id}`);
      if (control.failLoad) {
        const error = control.failLoad;
        control.failLoad = null;
        throw error;
      }
      const doc = { meta: meta(), source: server.source };
      if (control.holdLoad) await control.holdLoad.promise;
      return doc;
    },
    save: async (id, source, expected) => {
      asked.push(`save ${id}`);
      saves.push({ source, expected });
      if (control.holdSave) await control.holdSave.promise;
      if (control.failSave) {
        const error = control.failSave;
        control.failSave = null;
        throw error;
      }
      if (expected !== undefined && expected !== server.revision) {
        throw { code: "conflict", message: "Changed elsewhere." } satisfies ApiError;
      }
      server.source = source;
      server.revision++;
      return meta();
    },
    validate: async (source) => {
      checks.push(source);
      if (control.holdCheck) await control.holdCheck.promise;
      const diagnostics = source.includes("BAD") ? [diagnostic()] : [];
      return { ok: diagnostics.length === 0, diagnostics };
    },
    toError: (e) => e as ApiError,
    setTimer: (fn, ms) => {
      const id = nextTimer++;
      timers.push({ id, fn, ms });
      return id;
    },
    clearTimer: (handle) => {
      const index = timers.findIndex((timer) => timer.id === handle);
      if (index >= 0) timers.splice(index, 1);
    },
  };

  const session = new DocSession("p1", deps);
  /** Fire the timers that wait for `ms` (all of them when left out). */
  const fire = (ms?: number) => {
    const due = timers.filter((timer) => ms === undefined || timer.ms === ms);
    for (const timer of due) {
      timers.splice(timers.indexOf(timer), 1);
      timer.fn();
    }
    return due.length;
  };
  /** Someone else stores a new text. */
  const elsewhere = (source: string) => {
    server.source = source;
    server.revision++;
    return server.revision;
  };
  return { session, server, saves, asked, checks, control, timers, fire, elsewhere };
}

async function loaded(initial?: string) {
  const s = setup(initial);
  await s.session.load();
  await settle();
  return s;
}

describe("loading", () => {
  it("starts loading and ends saved, checked", async () => {
    const { session, checks } = setup("G28\n");
    expect(session.getSnapshot().status).toBe("loading");
    await session.load();
    await settle();
    const snap = session.getSnapshot();
    expect(snap).toMatchObject({ status: "saved", source: "G28\n", revision: 1, origin: "load", checking: false });
    expect(snap.checkedVersion).toBe(snap.sourceVersion);
    expect(checks).toEqual(["G28\n"]);
  });

  it("reports a failed load and can try again", async () => {
    const { session, control } = setup();
    control.failLoad = { code: "notFound", message: "Gone." };
    await session.load();
    expect(session.getSnapshot()).toMatchObject({ status: "failed", error: { code: "notFound" } });
    await session.load();
    expect(session.getSnapshot()).toMatchObject({ status: "saved", error: null });
  });

  it("ignores edits before the text is there", () => {
    const { session, timers } = setup();
    session.edit("typed too early", "editor");
    expect(session.getSnapshot().source).toBe("");
    expect(timers).toHaveLength(0);
  });
});

describe("autosave", () => {
  it("saves once, after the user stopped typing", async () => {
    const { session, saves, timers, fire, server } = await loaded();
    session.edit("G28\nG", "editor");
    session.edit("G28\nG0", "editor");
    session.edit("G28\nG01", "editor");
    expect(session.getSnapshot()).toMatchObject({ status: "dirty", origin: "editor" });
    expect(session.isDirty).toBe(true);
    expect(timers.filter((timer) => timer.ms === 600)).toHaveLength(1);
    expect(saves).toHaveLength(0);

    fire(600);
    expect(session.getSnapshot().status).toBe("saving");
    await settle();
    expect(saves).toEqual([{ source: "G28\nG01", expected: 1 }]);
    expect(session.getSnapshot()).toMatchObject({ status: "saved", revision: 2 });
    expect(server.source).toBe("G28\nG01");
    expect(session.isDirty).toBe(false);
  });

  it("flush stores at once and cancels the timer", async () => {
    const { session, saves, timers } = await loaded();
    session.edit("G28\nM03", "editor");
    expect(await session.flush()).toBe(true);
    expect(saves).toHaveLength(1);
    expect(timers.filter((timer) => timer.ms === 600)).toHaveLength(0);
    // Nothing to do: no second request.
    expect(await session.flush()).toBe(true);
    expect(saves).toHaveLength(1);
  });

  it("sends text typed during a save in a second round", async () => {
    const { session, saves, control, server } = await loaded();
    control.holdSave = deferred();
    session.edit("one", "editor");
    const flushing = session.flush();
    await settle();
    session.edit("one two", "editor");
    control.holdSave.open();
    control.holdSave = null;
    expect(await flushing).toBe(true);
    expect(saves.map((save) => save.source)).toEqual(["one", "one two"]);
    expect(saves[1].expected).toBe(2);
    expect(server.source).toBe("one two");
    expect(session.getSnapshot().status).toBe("saved");
  });

  it("keeps the text and retries when a save fails", async () => {
    const { session, saves, control, timers, fire } = await loaded();
    control.failSave = { code: "io", message: "Disk full." };
    session.edit("kept", "editor");
    expect(await session.flush()).toBe(false);
    expect(session.getSnapshot()).toMatchObject({ status: "error", source: "kept", error: { code: "io" } });
    expect(timers.filter((timer) => timer.ms === 4000)).toHaveLength(1);

    fire(4000);
    await settle();
    expect(saves).toHaveLength(2);
    expect(session.getSnapshot()).toMatchObject({ status: "saved", error: null });
  });

  it("does not save after it was disposed", async () => {
    const { session, saves, timers } = await loaded();
    session.edit("typed", "editor");
    session.dispose();
    expect(timers).toHaveLength(0);
    expect(await session.flush()).toBe(false);
    expect(saves).toHaveLength(0);
  });
});

describe("changes made elsewhere", () => {
  it("ignores the echo of its own save", async () => {
    const { session, saves } = await loaded();
    session.edit("mine", "editor");
    await session.flush();
    session.remoteRevision(2);
    await settle();
    expect(session.getSnapshot()).toMatchObject({ status: "saved", source: "mine", origin: "editor" });
    expect(saves).toHaveLength(1);
  });

  it("reloads silently when nothing is unsaved here", async () => {
    const { session, elsewhere } = await loaded();
    session.remoteRevision(elsewhere("theirs"));
    await settle();
    expect(session.getSnapshot()).toMatchObject({ status: "saved", source: "theirs", origin: "remote", revision: 2 });
  });

  it("turns into a conflict when there are unsaved edits, and stops saving", async () => {
    const { session, saves, timers, elsewhere } = await loaded();
    session.edit("mine", "editor");
    session.remoteRevision(elsewhere("theirs"));
    expect(session.getSnapshot()).toMatchObject({ status: "conflict", source: "mine" });
    expect(timers.filter((timer) => timer.ms === 600)).toHaveLength(0);
    expect(await session.flush()).toBe(false);
    // Typing on keeps the text but still does not save.
    session.edit("mine, more", "editor");
    expect(timers.filter((timer) => timer.ms === 600)).toHaveLength(0);
    expect(saves).toHaveLength(0);
  });

  it("finds the conflict when the save is refused", async () => {
    const { session, elsewhere, server } = await loaded();
    elsewhere("theirs");
    session.edit("mine", "editor");
    expect(await session.flush()).toBe(false);
    expect(session.getSnapshot()).toMatchObject({ status: "conflict", source: "mine", error: null });
    expect(server.source).toBe("theirs");
  });

  it("Reload theirs takes the stored text", async () => {
    const { session, elsewhere } = await loaded();
    session.edit("mine", "editor");
    session.remoteRevision(elsewhere("theirs"));
    await session.reloadTheirs();
    await settle();
    expect(session.getSnapshot()).toMatchObject({ status: "saved", source: "theirs", origin: "remote", revision: 2 });
    expect(session.isDirty).toBe(false);
  });

  it("Keep mine stores this text over the other change", async () => {
    const { session, saves, elsewhere, server } = await loaded();
    session.edit("mine", "editor");
    session.remoteRevision(elsewhere("theirs"));
    expect(await session.keepMine()).toBe(true);
    expect(saves).toEqual([{ source: "mine", expected: undefined }]);
    expect(server.source).toBe("mine");
    expect(session.getSnapshot()).toMatchObject({ status: "saved", source: "mine", revision: 3 });
    // Back to checked saves afterwards.
    session.edit("mine 2", "editor");
    await session.flush();
    expect(saves[1]).toEqual({ source: "mine 2", expected: 3 });
  });

  it("Keep mine still overwrites after its first try failed for another reason", async () => {
    const { session, saves, control, elsewhere, fire, server } = await loaded();
    session.edit("mine", "editor");
    session.remoteRevision(elsewhere("theirs"));
    control.failSave = { code: "io", message: "Disk full." };
    expect(await session.keepMine()).toBe(false);
    expect(session.getSnapshot().status).toBe("error");
    fire(4000);
    await settle();
    expect(saves.map((save) => save.expected)).toEqual([undefined, undefined]);
    expect(server.source).toBe("mine");
    expect(session.getSnapshot().status).toBe("saved");
  });

  it("handles a change announced while a save is on its way", async () => {
    const { session, control, elsewhere } = await loaded();
    control.holdSave = deferred();
    session.edit("mine", "editor");
    const flushing = session.flush();
    await settle();
    // The other change lands first; our save (expecting revision 1) will be refused.
    session.remoteRevision(elsewhere("theirs"));
    expect(session.getSnapshot().status).toBe("saving");
    control.holdSave.open();
    control.holdSave = null;
    expect(await flushing).toBe(false);
    await settle();
    expect(session.getSnapshot()).toMatchObject({ status: "conflict", source: "mine" });
  });

  it("never drops text typed while the newer text was on its way", async () => {
    const { session, control, elsewhere } = await loaded();
    control.holdLoad = deferred();
    session.remoteRevision(elsewhere("theirs"));
    session.edit("typed meanwhile", "editor");
    control.holdLoad.open();
    await settle();
    expect(session.getSnapshot()).toMatchObject({ status: "conflict", source: "typed meanwhile" });
  });
});

describe("a renamed program", () => {
  it("keeps its text and unsaved edits, and saves under the new id", async () => {
    const { session, asked, fire, server } = await loaded();
    session.edit("typed before the rename", "editor");
    session.rekey("p1-renamed");
    expect(session.id).toBe("p1-renamed");
    expect(session.getSnapshot()).toMatchObject({ status: "dirty", source: "typed before the rename" });
    fire(600);
    await settle();
    expect(asked).toEqual(["load p1", "save p1-renamed"]);
    expect(server.source).toBe("typed before the rename");
    expect(session.getSnapshot().status).toBe("saved");
  });
});

describe("checking", () => {
  it("checks after the user stopped typing", async () => {
    const { session, checks, timers, fire } = await loaded();
    session.edit("BAD", "editor");
    session.edit("BAD line", "editor");
    expect(timers.filter((timer) => timer.ms === 350)).toHaveLength(1);
    expect(checks).toHaveLength(1);
    fire(350);
    expect(session.getSnapshot().checking).toBe(true);
    await settle();
    const snap = session.getSnapshot();
    expect(snap.checking).toBe(false);
    expect(snap.diagnostics).toHaveLength(1);
    expect(snap.checkedVersion).toBe(snap.sourceVersion);
    expect(hasErrors(snap.diagnostics)).toBe(true);
  });

  it("drops the answer of an outdated check", async () => {
    const { session, control } = await loaded();
    const slow = deferred();
    control.holdCheck = slow;
    session.edit("BAD", "editor");
    const first = session.validateNow();
    await settle();
    control.holdCheck = null;
    session.edit("G28", "editor");
    const second = await session.validateNow();
    expect(second).toHaveLength(0);
    slow.open();
    expect(await first).toHaveLength(1);
    await settle();
    expect(session.getSnapshot().diagnostics).toHaveLength(0);
    expect(session.getSnapshot().checking).toBe(false);
  });

  it("tells subscribers about every change, and stops after unsubscribe", async () => {
    const { session } = await loaded();
    let calls = 0;
    const off = session.subscribe(() => calls++);
    session.edit("x", "editor");
    expect(calls).toBeGreaterThan(0);
    const before = calls;
    off();
    session.edit("xy", "editor");
    expect(calls).toBe(before);
  });
});

describe("diagnostic helpers", () => {
  it("sorts errors first, then by position", () => {
    const sorted = sortDiagnostics([
      diagnostic({ severity: "warning", line: 1 }),
      diagnostic({ line: 9 }),
      diagnostic({ line: 2, column: 7 }),
      diagnostic({ line: 2, column: 3 }),
      diagnostic({ severity: "info", line: 1 }),
    ]);
    expect(sorted.map((d) => `${d.severity}:${d.line}:${d.column}`)).toEqual(["error:2:3", "error:2:7", "error:9:1", "warning:1:1", "info:1:1"]);
  });

  it("only errors block", () => {
    expect(hasErrors([diagnostic({ severity: "warning" }), diagnostic({ severity: "info" })])).toBe(false);
    expect(hasErrors([])).toBe(false);
  });
});
