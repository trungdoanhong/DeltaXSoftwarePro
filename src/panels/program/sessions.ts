// The open programs of this window: one DocSession per program, shared by every Program
// panel, kept current from the core's events.
// OWNER: ui-program.
import { api, toApiError } from "../../api";
import type { ProgramId } from "../../api/types";
import { useApp } from "../../store/app";
import { onCoreEvent } from "../../store/events";
import { DocSession } from "./docSession";

const sessions = new Map<ProgramId, DocSession>();
/** Programs being renamed: their session outlives the `programRemoved` of the old id. */
const held = new Map<ProgramId, { removed: boolean }>();
/** The project the sessions belong to. */
let projectPath: string | null = null;
let wired = false;

function wire() {
  if (wired) return;
  wired = true;
  onCoreEvent("program", (e) => sessions.get(e.program.id)?.remoteRevision(e.program.revision));
  onCoreEvent("programRemoved", (e) => {
    const hold = held.get(e.id);
    if (hold) hold.removed = true;
    else dropSession(e.id);
  });
  onCoreEvent("project", (e) => {
    // Another project has other programs under the same ids: start again.
    if (projectPath !== null && projectPath !== e.project.path) {
      for (const id of [...sessions.keys()]) dropSession(id);
    }
    projectPath = e.project.path;
  });
  if (typeof window !== "undefined") {
    // Leaving the window: do not sit on unsaved text.
    window.addEventListener("blur", () => void flushAllSessions());
    window.addEventListener("pagehide", () => void flushAllSessions());
  }
}

/** The session of a program, created and loading on first use. */
export function sessionFor(id: ProgramId): DocSession {
  wire();
  projectPath ??= useApp.getState().project?.path ?? null;
  let session = sessions.get(id);
  if (!session) {
    session = new DocSession(id, {
      load: (program) => api.getProgram(program),
      save: (program, source, expectedRevision) => api.saveProgram(program, source, expectedRevision),
      validate: (source) => api.gscriptValidate(source),
      toError: toApiError,
    });
    sessions.set(id, session);
    void session.load();
  }
  return session;
}

export function peekSession(id: ProgramId): DocSession | undefined {
  return sessions.get(id);
}

export function dropSession(id: ProgramId) {
  sessions.get(id)?.dispose();
  sessions.delete(id);
}

/**
 * A rename of `id` is starting. A rename can give the program another id: the core then
 * announces the old id as removed. Until `releaseSession`, that does not drop the session.
 */
export function holdSession(id: ProgramId) {
  held.set(id, { removed: false });
}

/**
 * The rename ended. `movedTo` is the id the program has now: when it changed, the session
 * (text, unsaved edits, undo history of its editor) moves with it.
 */
export function releaseSession(id: ProgramId, movedTo?: ProgramId) {
  const hold = held.get(id);
  held.delete(id);
  const session = sessions.get(id);
  if (movedTo === undefined || movedTo === id) {
    // Not renamed after all; if the program really went away meanwhile, let go of it.
    if (hold?.removed) dropSession(id);
    return;
  }
  if (!session) return;
  sessions.delete(id);
  session.rekey(movedTo);
  if (sessions.has(movedTo)) {
    // A panel already opened the new id: keep that session, but do not lose text typed here.
    void session.flush().finally(() => session.dispose());
  } else {
    sessions.set(movedTo, session);
  }
}

/** Store every pending edit (the window is closing or hiding). */
export function flushAllSessions(): Promise<boolean[]> {
  return Promise.all([...sessions.values()].map((session) => session.flush()));
}
