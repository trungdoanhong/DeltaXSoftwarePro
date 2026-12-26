// The Vision panel's link to the core: the jobs and calibrations of the open project, and
// the picture of one job, taken again and again while "Live" is on. OWNER: ui-vision.
import { useCallback, useEffect, useMemo, useRef, useState, type RefObject } from "react";
import { api } from "../../api";
import { toApiError } from "../../api/errors";
import type { ApiError, Calibration, CameraSettings, ExternalState, VisionFrame, VisionJob, VisionState } from "../../api/types";
import { t } from "../../i18n";
import { useApp } from "../../store/app";
import { ui } from "../../store/ui";
import { patchVision, refreshVision, takeVision, withJob } from "../../store/vision";
import { replaceSetup } from "./model";

/** Width the core scales pictures down to before sending them to the panel. */
const PICTURE_WIDTH = 960;
/** Pause between two live pictures, ms. */
const LIVE_PAUSE = 120;
/** How often the state of the external detectors is asked for, ms. */
const DETECTOR_PAUSE = 1000;

export interface Vision {
  state: VisionState | null;
  error: ApiError | null;
  /** What was done here that shows in the pictures and is no job, calibration or setting: another picture of a folder, an address given. */
  turns: number;
  reload: () => Promise<void>;
  /** Save a job (create it when its id is empty). Resolves with the saved job, or null. */
  saveJob: (job: VisionJob) => Promise<VisionJob | null>;
  /** Learn good parts into a check learned from good parts: the part found nearest `at` (frame pixels), or every part shown. */
  learnCheck: (job: string, part: number, check: number, at: [number, number] | null) => Promise<VisionJob | null>;
  /** Name the part found at `at` (frame pixels) an example of `kind`. */
  addKindExample: (job: string, part: number, kind: string, at: [number, number]) => Promise<VisionJob | null>;
  /** Train a part's kinds on their examples. */
  trainKinds: (job: string, part: number) => Promise<VisionJob | null>;
  deleteJob: (id: string) => Promise<void>;
  setCalibration: (camera: string, calibration: Calibration) => Promise<void>;
  /** Make a ready-made practice job: on the table, on the belt, checking plates, reading codes, shiny parts, a bin, reading text, a camera on the arm and two cameras, or look-alike kinds. */
  practice: (belt?: boolean, checks?: boolean, codes?: boolean, shiny?: boolean, bin?: boolean, text?: boolean, wide?: boolean, kinds?: boolean) => Promise<VisionJob | null>;
  /** Show the chessboard on the practice cameras (or the parts again). */
  practiceBoard: (on: boolean) => Promise<void>;
  /** True while industrial cameras are being searched for. */
  searching: boolean;
  /** Search for cameras again, industrial ones included. */
  findCameras: () => Promise<void>;
  /** Exposure and gain of an industrial camera. */
  setCameraSettings: (settings: CameraSettings) => Promise<void>;
  /** Give a GigE camera outside the computer's network an address in it. */
  takeAddress: (camera: string) => Promise<void>;
  /** Show the picture of a folder camera `by` places on (back when negative). */
  stepFolder: (camera: string, by: number) => Promise<void>;
  /** Take over a state the core answered with elsewhere (practice parts added or removed). */
  takeState: (state: VisionState) => void;
}

/** The revision a save sends when it was made over `revision`: the newest that came of it by this panel's own saves. */
export function follow(own: ReadonlyMap<string, number>, id: string, revision: number): number {
  for (;;) {
    const next = own.get(`${id}@${revision}`);
    if (next === undefined) return revision;
    revision = next;
  }
}

/** Everything the picture of `job` depends on: it changes when a new picture has to be taken. */
export function pictureKey(job: VisionJob | null, state: VisionState | null, turns: number): string {
  if (!job || !state) return "";
  const cameras = [job.camera, ...(job.moreCameras ?? [])];
  return JSON.stringify([
    job.revision ?? 0,
    state.setups.filter((s) => cameras.includes(s.camera)).map((s) => s.calibration.revision ?? 0),
    state.cameraSettings.filter((s) => cameras.includes(s.camera)),
    state.practiceBoard ?? false,
    turns,
  ]);
}

export function useVision(): Vision {
  const project = useApp((s) => s.project?.path ?? null);
  const stored = useApp((s) => s.vision);
  const error = useApp((s) => s.visionError);
  const [turns, setTurns] = useState(0);
  // Edits the core has not answered yet, by job: shown over what is stored.
  const [drafts, setDrafts] = useState<Record<string, VisionJob>>({});
  // Saves go to the core one after the other; a job's newest answer is taken over.
  const queue = useRef<Promise<unknown>>(Promise.resolve());
  const newest = useRef(new Map<string, number>());
  const own = useRef(new Map<string, number>());

  useEffect(() => {
    setDrafts({});
    newest.current.clear();
    own.current.clear();
  }, [project]);

  const state = useMemo(
    () => (stored ? { ...stored, jobs: stored.jobs.map((j) => drafts[j.id] ?? j) } : null),
    [stored, drafts],
  );
  const drop = useCallback(
    (id: string) =>
      setDrafts((all) => {
        if (!(id in all)) return all;
        const { [id]: _, ...rest } = all;
        return rest;
      }),
    [],
  );
  const inTurn = useCallback(<T,>(call: () => Promise<T>): Promise<T> => {
    const done = queue.current.then(call);
    queue.current = done.catch(() => {});
    return done;
  }, []);

  const saveJob = useCallback(
    (job: VisionJob) => {
      const { id } = job;
      const turn = (newest.current.get(id) ?? 0) + 1;
      newest.current.set(id, turn);
      // Show the change at once; the core's answer follows.
      if (id) setDrafts((all) => ({ ...all, [id]: job }));
      return inTurn(async () => {
        const last = () => newest.current.get(id) === turn;
        const from = job.revision ?? 0;
        const sent = follow(own.current, id, from);
        try {
          const saved = await api.visionSaveJob({ ...job, revision: sent });
          const now = saved.revision ?? 0;
          if (id && now !== sent) own.current.set(`${id}@${sent}`, now);
          patchVision((v) => ({ ...v, jobs: withJob(v.jobs, saved) }));
          if (last()) drop(id);
          // A picture file or folder the list does not name yet: the core lists it now.
          if (saved.camera && !(useApp.getState().vision?.cameras ?? []).some((c) => c.id === saved.camera)) await refreshVision();
          return saved;
        } catch (e) {
          await refreshVision();
          drop(id);
          const now = useApp.getState().vision?.jobs.find((j) => j.id === id)?.revision;
          if (toApiError(e).code === "conflict" && now !== undefined && now !== sent) ui.toast("warning", t("vision.conflict", { name: job.name }));
          else ui.toastError(e);
          return null;
        }
      });
    },
    [drop, inTurn],
  );

  // A call that saves the job in the core: in turn with the saves, the job shown replaced.
  const jobCall = useCallback(
    (call: () => Promise<VisionJob>) =>
      inTurn(async () => {
        try {
          const saved = await call();
          patchVision((v) => ({ ...v, jobs: withJob(v.jobs, saved) }));
          return saved;
        } catch (e) {
          ui.toastError(e);
          return null;
        }
      }),
    [inTurn],
  );
  const addKindExample = useCallback(
    (job: string, part: number, kind: string, at: [number, number]) => jobCall(() => api.visionAddKindExample(job, part, kind, at)),
    [jobCall],
  );
  const trainKinds = useCallback((job: string, part: number) => jobCall(() => api.visionTrainKinds(job, part)), [jobCall]);

  // Good parts learned into a check; the job comes back saved with what was learned.
  const learnCheck = useCallback(
    (job: string, part: number, check: number, at: [number, number] | null) => jobCall(() => api.visionLearnCheck(job, part, check, at)),
    [jobCall],
  );

  const deleteJob = useCallback(async (id: string) => {
    try {
      await api.visionDeleteJob(id);
    } catch (e) {
      ui.toastError(e);
    }
    await refreshVision();
  }, []);

  const setCalibration = useCallback(
    (camera: string, calibration: Calibration) =>
      inTurn(async () => {
        try {
          const saved = await api.visionSetCalibration(camera, calibration);
          patchVision((v) => ({ ...v, setups: replaceSetup(v.setups, camera, saved) }));
        } catch (e) {
          if (toApiError(e).code === "conflict") {
            const name = useApp.getState().vision?.cameras.find((c) => c.id === camera)?.name ?? camera;
            ui.toast("warning", t("vision.conflict", { name }));
          } else ui.toastError(e);
          await refreshVision();
        }
      }),
    [inTurn],
  );

  const practice = useCallback(async (belt?: boolean, checks?: boolean, codes?: boolean, shiny?: boolean, bin?: boolean, text?: boolean, wide?: boolean, kinds?: boolean) => {
    try {
      const job = await api.visionPractice(belt, checks, codes, shiny, bin, text, wide, kinds);
      await refreshVision();
      return job;
    } catch (e) {
      ui.toastError(e);
      return null;
    }
  }, []);

  /** Take over the state a call answers with. */
  const stateCall = useCallback(async (call: () => Promise<VisionState>, turned = false) => {
    try {
      takeVision(await call());
      if (turned) setTurns((n) => n + 1);
    } catch (e) {
      ui.toastError(e);
    }
  }, []);
  const practiceBoard = useCallback((on: boolean) => stateCall(() => api.visionPracticeBoard(on)), [stateCall]);

  const [searching, setSearching] = useState(false);
  const findCameras = useCallback(async () => {
    setSearching(true);
    await stateCall(() => api.visionFindCameras());
    setSearching(false);
  }, [stateCall]);
  const takeAddress = useCallback(
    async (camera: string) => {
      setSearching(true);
      await stateCall(() => api.visionCameraTakeAddress(camera), true);
      setSearching(false);
    },
    [stateCall],
  );
  const setCameraSettings = useCallback(
    (settings: CameraSettings) => stateCall(() => api.visionSetCameraSettings(settings)),
    [stateCall],
  );
  const stepFolder = useCallback((camera: string, by: number) => stateCall(() => api.visionStepFolder(camera, by), true), [stateCall]);
  const takeState = useCallback((next: VisionState) => {
    takeVision(next);
    setTurns((n) => n + 1);
  }, []);

  return {
    state,
    error,
    turns,
    reload: refreshVision,
    takeState,
    saveJob,
    learnCheck,
    addKindExample,
    trainKinds,
    deleteJob,
    setCalibration,
    practice,
    practiceBoard,
    searching,
    findCameras,
    setCameraSettings,
    takeAddress,
    stepFolder,
  };
}

export interface Picture {
  frame: VisionFrame | null;
  error: ApiError | null;
  /** True until the first picture (or error) of this job arrived. */
  waiting: boolean;
  /** Take one more picture now (also the way to try again after an error). */
  shoot: () => void;
}

/**
 * The picture of a job. Live: one picture after the other, paused while the panel is not
 * on screen. Not live: one picture whenever `key` changes (`pictureKey`) or `shoot` is called.
 * `seen`: which of the job's cameras, when it has several.
 */
export function usePicture(
  job: VisionJob | null,
  live: boolean,
  key: string,
  root: RefObject<HTMLElement | null>,
  seen: string | null = job?.camera ?? null,
): Picture {
  const [frame, setFrame] = useState<VisionFrame | null>(null);
  const [error, setError] = useState<ApiError | null>(null);
  const [waiting, setWaiting] = useState(false);
  const [nonce, setNonce] = useState(0);
  const visible = useRef(true);
  const id = job?.id ?? null;
  const camera = seen;
  const other = camera !== (job?.camera ?? null);

  useEffect(() => {
    const el = root.current;
    if (!el || typeof IntersectionObserver === "undefined") return;
    const observer = new IntersectionObserver(([entry]) => {
      visible.current = entry.isIntersecting;
    });
    observer.observe(el);
    return () => observer.disconnect();
  }, [root]);

  // Another job or camera: the old picture says nothing about it.
  useEffect(() => {
    setFrame(null);
    setError(null);
    setWaiting(Boolean(id && camera));
  }, [id, camera]);

  useEffect(() => {
    if (!id || !camera) return;
    let stopped = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const tick = async () => {
      if (stopped) return;
      if (document.hidden || !visible.current) {
        timer = setTimeout(tick, 400);
        return;
      }
      try {
        const next = await api.visionFrame(id, { maxWidth: PICTURE_WIDTH, ...(other ? { camera } : {}) });
        if (stopped) return;
        setFrame(next);
        setError(null);
        setWaiting(false);
        if (live) timer = setTimeout(tick, LIVE_PAUSE);
      } catch (e) {
        if (stopped) return;
        // No retry on its own: a camera that fails keeps failing until something changes.
        setError(toApiError(e));
        setWaiting(false);
      }
    };
    void tick();
    return () => {
      stopped = true;
      clearTimeout(timer);
    };
  }, [id, camera, other, live, key, nonce]);

  const shoot = useCallback(() => setNonce((n) => n + 1), []);
  return { frame, error, waiting, shoot };
}

/**
 * The external detectors, asked for again and again while `on` (the job uses one). The
 * setter shows an answer the panel already has (after allowing or starting a detector).
 */
export function useDetectors(on: boolean): [ExternalState | null, (state: ExternalState) => void] {
  const [state, setState] = useState<ExternalState | null>(null);
  useEffect(() => {
    if (!on) {
      setState(null);
      return;
    }
    let stopped = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const tick = async () => {
      try {
        const next = await api.visionDetectors();
        if (!stopped) setState(next);
      } catch {
        // The next turn asks again; the last answer stays on screen meanwhile.
      }
      if (!stopped) timer = setTimeout(tick, document.hidden ? DETECTOR_PAUSE * 3 : DETECTOR_PAUSE);
    };
    void tick();
    return () => {
      stopped = true;
      clearTimeout(timer);
    };
  }, [on]);
  return [state, setState];
}
