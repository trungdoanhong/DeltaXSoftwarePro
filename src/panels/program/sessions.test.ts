import { afterEach, describe, expect, it } from "vitest";
import { api } from "../../api";
import { dispatchCoreEvents } from "../../store/events";
import { dropSession, holdSession, peekSession, releaseSession, sessionFor } from "./sessions";

const made: string[] = [];

async function program(name: string, source = "G28\n") {
  const meta = await api.createProgram(name, source);
  made.push(meta.id);
  return meta;
}

afterEach(async () => {
  for (const id of made.splice(0)) {
    dropSession(id);
    await api.deleteProgram(id).catch(() => undefined);
  }
});

describe("open programs", () => {
  it("shares one session per program and loads it", async () => {
    const meta = await program("t sessions shared");
    const session = sessionFor(meta.id);
    expect(sessionFor(meta.id)).toBe(session);
    await session.load();
    expect(session.getSnapshot()).toMatchObject({ status: "saved", source: "G28\n", revision: 1 });
  });

  it("lets go of a program that was removed", async () => {
    const meta = await program("t sessions removed");
    sessionFor(meta.id);
    dispatchCoreEvents([{ kind: "programRemoved", id: meta.id }]);
    expect(peekSession(meta.id)).toBeUndefined();
  });

  it("follows a renamed program to its new id, whatever arrives first", async () => {
    const meta = await program("t sessions before");
    const session = sessionFor(meta.id);
    await session.load();
    session.edit("G28\nG04 P1\n", "editor");

    holdSession(meta.id);
    expect(await session.flush()).toBe(true);
    const renamed = await api.renameProgram(meta.id, "T sessions after");
    made.push(renamed.id);
    expect(renamed.id).not.toBe(meta.id);
    // The core's events can be here before the answer of the call.
    dispatchCoreEvents([
      { kind: "programRemoved", id: meta.id },
      { kind: "program", program: renamed },
    ]);
    expect(peekSession(meta.id)).toBe(session);

    releaseSession(meta.id, renamed.id);
    expect(peekSession(meta.id)).toBeUndefined();
    expect(sessionFor(renamed.id)).toBe(session);
    expect(session.getSnapshot()).toMatchObject({ status: "saved", source: "G28\nG04 P1\n" });

    session.edit("G28\nG04 P2\n", "editor");
    expect(await session.flush()).toBe(true);
    expect((await api.getProgram(renamed.id)).source).toBe("G28\nG04 P2\n");
  });

  it("drops the session when a rename failed and the program is gone", async () => {
    const meta = await program("t sessions gone");
    const session = sessionFor(meta.id);
    await session.load();
    holdSession(meta.id);
    dispatchCoreEvents([{ kind: "programRemoved", id: meta.id }]);
    expect(peekSession(meta.id)).toBe(session);
    releaseSession(meta.id);
    expect(peekSession(meta.id)).toBeUndefined();
  });

  it("keeps the session when a rename failed and the program is still there", async () => {
    const meta = await program("t sessions kept");
    const session = sessionFor(meta.id);
    holdSession(meta.id);
    releaseSession(meta.id);
    expect(peekSession(meta.id)).toBe(session);
  });
});
