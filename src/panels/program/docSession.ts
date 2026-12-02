// One open program: its text, autosave, conflict handling and checking. Pure logic with
// injected dependencies (no React, no CodeMirror, no API import), so it is unit-tested with
// fake timers. `sessions.ts` wires it to the real API and the core events.
// OWNER: ui-program.
import type { ApiError, Diagnostic, ProgramDoc, ProgramMeta, ValidateResult } from "../../api/types";

export type SaveStatus =
  /** The text is being fetched. */
  | "loading"
  /** The program could not be loaded (see `error`). */
  | "failed"
  /** Everything typed is stored. */
  | "saved"
  /** There are edits waiting for the autosave delay. */
  | "dirty"
  /** A save is on its way. */
  | "saving"
  /** The last save failed; it is retried. */
  | "error"
  /** Someone else changed the program while there were unsaved edits here. */
  | "conflict";

export interface SessionSnapshot {
  status: SaveStatus;
  source: string;
  /** Counts every change of `source`, whoever made it. */
  sourceVersion: number;
  /** Who made the last change: an editor's own token, or "load" / "remote". */
  origin: string;
  revision: number | null;
  diagnostics: readonly Diagnostic[];
  /** The `sourceVersion` the diagnostics were computed for (-1: not checked yet). */
  checkedVersion: number;
  checking: boolean;
  /** Why loading or saving failed. */
  error: ApiError | null;
}

export interface SessionDeps {
  load(id: string): Promise<ProgramDoc>;
  save(id: string, source: string, expectedRevision?: number): Promise<ProgramMeta>;
  validate(source: string): Promise<ValidateResult>;
  toError(e: unknown): ApiError;
  setTimer?(fn: () => void, ms: number): unknown;
  clearTimer?(handle: unknown): void;
  saveDelayMs?: number;
  validateDelayMs?: number;
  retryDelayMs?: number;
}

export const SAVE_DELAY_MS = 600;
export const VALIDATE_DELAY_MS = 350;
export const RETRY_DELAY_MS = 4000;

const NO_DIAGNOSTICS: readonly Diagnostic[] = [];

export class DocSession {
  private programId: string;
  private deps: SessionDeps;
  private listeners = new Set<() => void>();
  private snapshot: SessionSnapshot;

  private source = "";
  private savedSource = "";
  private sourceVersion = 0;
  private origin = "load";
  private revision: number | null = null;
  private loaded = false;
  private loading: Promise<void> | null = null;
  private loadError: ApiError | null = null;
  private saveError: ApiError | null = null;
  private conflict = false;
  /** "Keep mine" was chosen: the next save does not check the revision. */
  private overwrite = false;
  /** Newest revision announced by the core while a save was on its way. */
  private pendingRemote: number | null = null;
  private inFlight: Promise<boolean> | null = null;
  private saveTimer: unknown = null;
  private validateTimer: unknown = null;
  private validateSeq = 0;
  private diagnostics: readonly Diagnostic[] = NO_DIAGNOSTICS;
  private checkedVersion = -1;
  private checking = false;
  private disposed = false;

  constructor(id: string, deps: SessionDeps) {
    this.programId = id;
    this.deps = deps;
    this.snapshot = this.build();
  }

  /** The program this session loads from and saves to. */
  get id(): string {
    return this.programId;
  }

  /**
   * The program was renamed and has another id now. The text, its unsaved edits and the
   * checks stay; loading and saving go to the new id from here on.
   */
  rekey(id: string) {
    this.programId = id;
  }

  // ── subscription (useSyncExternalStore) ──

  subscribe = (listener: () => void) => {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  };

  getSnapshot = (): SessionSnapshot => this.snapshot;

  get isDirty(): boolean {
    return this.loaded && this.source !== this.savedSource;
  }

  private status(): SaveStatus {
    if (!this.loaded) return this.loadError ? "failed" : "loading";
    if (this.conflict) return "conflict";
    if (this.inFlight) return "saving";
    if (this.source === this.savedSource) return "saved";
    return this.saveError ? "error" : "dirty";
  }

  private build(): SessionSnapshot {
    return {
      status: this.status(),
      source: this.source,
      sourceVersion: this.sourceVersion,
      origin: this.origin,
      revision: this.revision,
      diagnostics: this.diagnostics,
      checkedVersion: this.checkedVersion,
      checking: this.checking,
      error: this.loaded ? this.saveError : this.loadError,
    };
  }

  private emit() {
    this.snapshot = this.build();
    this.listeners.forEach((listener) => listener());
  }

  private timer(fn: () => void, ms: number): unknown {
    return this.deps.setTimer ? this.deps.setTimer(fn, ms) : setTimeout(fn, ms);
  }

  private cancel(handle: unknown) {
    if (handle == null) return;
    if (this.deps.clearTimer) this.deps.clearTimer(handle);
    else clearTimeout(handle as ReturnType<typeof setTimeout>);
  }

  // ── loading ──

  /** Fetch the program. Safe to call again: a load in progress is shared. */
  load(): Promise<void> {
    if (this.loading) return this.loading;
    this.loadError = null;
    this.emit();
    this.loading = this.fetch("load").finally(() => {
      this.loading = null;
    });
    return this.loading;
  }

  private async fetch(origin: string, silent = false): Promise<void> {
    try {
      const doc = await this.deps.load(this.id);
      if (this.disposed) return;
      if (silent && this.loaded && this.source !== this.savedSource) {
        // Something was typed while the newer text was on its way: never drop it silently.
        if (this.revision == null || doc.meta.revision > this.revision) this.markConflict();
        return;
      }
      this.replace(doc, origin);
    } catch (e) {
      if (this.disposed) return;
      if (this.loaded) this.saveError = this.deps.toError(e);
      else this.loadError = this.deps.toError(e);
      this.emit();
    }
  }

  private replace(doc: ProgramDoc, origin: string) {
    const changed = !this.loaded || doc.source !== this.source;
    this.loaded = true;
    this.loadError = null;
    this.saveError = null;
    this.conflict = false;
    this.overwrite = false;
    this.pendingRemote = null;
    this.savedSource = doc.source;
    this.revision = doc.meta.revision;
    this.cancel(this.saveTimer);
    this.saveTimer = null;
    if (changed) {
      this.source = doc.source;
      this.sourceVersion++;
      this.origin = origin;
    }
    this.emit();
    if (changed) void this.validateNow().catch(() => undefined);
  }

  // ── editing and autosave ──

  /** The user changed the text. `origin` names the editor that made the change. */
  edit(source: string, origin: string) {
    if (!this.loaded || this.disposed || source === this.source) return;
    this.source = source;
    this.sourceVersion++;
    this.origin = origin;
    this.saveError = null;
    this.scheduleSave(this.deps.saveDelayMs ?? SAVE_DELAY_MS);
    this.scheduleValidate();
    this.emit();
  }

  private scheduleSave(ms: number) {
    this.cancel(this.saveTimer);
    this.saveTimer = null;
    if (this.conflict || this.disposed) return;
    this.saveTimer = this.timer(() => {
      this.saveTimer = null;
      void this.flush();
    }, ms);
  }

  /**
   * Store pending edits now (leaving the editor, switching tab, before Run).
   * Resolves true when everything typed is stored.
   */
  async flush(): Promise<boolean> {
    this.cancel(this.saveTimer);
    this.saveTimer = null;
    if (this.loading) await this.loading;
    while (this.inFlight) await this.inFlight;
    if (!this.loaded || this.disposed) return false;
    if (this.conflict) return false;
    if (this.source === this.savedSource) return true;
    const stored = await this.send(this.overwrite ? undefined : (this.revision ?? undefined));
    if (!stored) return false;
    // Text typed while the save was on its way goes out in a second round.
    if (this.source !== this.savedSource) return this.flush();
    return true;
  }

  private send(expectedRevision: number | undefined): Promise<boolean> {
    const sent = this.source;
    const work = (async () => {
      try {
        const meta = await this.deps.save(this.id, sent, expectedRevision);
        this.savedSource = sent;
        this.revision = meta.revision;
        this.saveError = null;
        this.conflict = false;
        this.overwrite = false;
        return true;
      } catch (e) {
        const error = this.deps.toError(e);
        if (error.code === "conflict") {
          this.conflict = true;
          this.saveError = null;
        } else {
          this.saveError = error;
        }
        return false;
      }
    })();
    this.inFlight = work;
    this.emit();
    return work.then((stored) => {
      this.inFlight = null;
      if (this.disposed) return stored;
      const remote = this.pendingRemote;
      this.pendingRemote = null;
      if (stored && this.source !== this.savedSource) {
        this.scheduleSave(this.deps.saveDelayMs ?? SAVE_DELAY_MS);
      } else if (!stored && !this.conflict) {
        this.scheduleSave(this.deps.retryDelayMs ?? RETRY_DELAY_MS);
      }
      this.emit();
      if (remote != null) this.remoteRevision(remote);
      return stored;
    });
  }

  // ── changes made elsewhere ──

  /**
   * The core announced this program at `revision` (a `program` event). Our own saves come
   * back this way too and are ignored. A newer revision reloads the text when nothing is
   * unsaved here, and becomes a conflict when there is.
   */
  remoteRevision(revision: number) {
    if (!this.loaded || this.disposed) return;
    if (this.inFlight) {
      this.pendingRemote = Math.max(this.pendingRemote ?? 0, revision);
      return;
    }
    if (this.revision != null && revision <= this.revision) return;
    if (this.source === this.savedSource) {
      void this.fetch("remote", true);
      return;
    }
    this.markConflict();
  }

  private markConflict() {
    this.conflict = true;
    this.cancel(this.saveTimer);
    this.saveTimer = null;
    this.emit();
  }

  /** Conflict: throw away the edits made here and take the stored program. */
  async reloadTheirs(): Promise<void> {
    this.cancel(this.saveTimer);
    this.saveTimer = null;
    while (this.inFlight) await this.inFlight;
    await this.fetch("remote");
  }

  /** Conflict: store the text of this editor over the other change. */
  async keepMine(): Promise<boolean> {
    this.cancel(this.saveTimer);
    this.saveTimer = null;
    while (this.inFlight) await this.inFlight;
    if (!this.loaded || this.disposed) return false;
    this.conflict = false;
    this.overwrite = true;
    return this.flush();
  }

  // ── checking ──

  private scheduleValidate() {
    this.cancel(this.validateTimer);
    this.validateTimer = this.timer(() => {
      this.validateTimer = null;
      void this.validateNow().catch(() => undefined);
    }, this.deps.validateDelayMs ?? VALIDATE_DELAY_MS);
  }

  /** Check the current text now and return its diagnostics. */
  async validateNow(): Promise<readonly Diagnostic[]> {
    this.cancel(this.validateTimer);
    this.validateTimer = null;
    const seq = ++this.validateSeq;
    const version = this.sourceVersion;
    this.checking = true;
    this.emit();
    try {
      const result = await this.deps.validate(this.source);
      if (seq === this.validateSeq && !this.disposed) {
        this.diagnostics = result.diagnostics;
        this.checkedVersion = version;
        this.checking = false;
        this.emit();
      }
      return result.diagnostics;
    } catch (e) {
      if (seq === this.validateSeq && !this.disposed) {
        this.checking = false;
        this.emit();
      }
      throw e;
    }
  }

  /** Stop timers; pending edits are not saved (call `flush` first when they matter). */
  dispose() {
    this.disposed = true;
    this.cancel(this.saveTimer);
    this.cancel(this.validateTimer);
    this.saveTimer = null;
    this.validateTimer = null;
    this.listeners.clear();
  }
}

export function hasErrors(diagnostics: readonly Diagnostic[]): boolean {
  return diagnostics.some((d) => d.severity === "error");
}

/** Errors first, then by position. */
export function sortDiagnostics(diagnostics: readonly Diagnostic[]): Diagnostic[] {
  const rank = { error: 0, warning: 1, info: 2 } as const;
  return [...diagnostics].sort(
    (a, b) => rank[a.severity] - rank[b.severity] || a.line - b.line || a.column - b.column,
  );
}
