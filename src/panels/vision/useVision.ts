// The Vision panel's link to the core: the jobs and calibrations of the open project, and
// the picture of one job, taken again and again while "Live" is on. OWNER: ui-vision.
import { useCallback, useEffect, useRef, useState, type RefObject } from "react";
import { api } from "../../api";
import { toApiError } from "../../api/errors";
import type { ApiError, Calibration, CameraSettings, ExternalState, VisionFrame, VisionJob, VisionState } from "../../api/types";
import { cellUi } from "../../features/cellmap/cellStore";
import { useApp } from "../../store/app";
import { ui } from "../../store/ui";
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
  /** Bumped whenever something the picture depends on was saved. */
  revision: number;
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

export function useVision(): Vision {
  const project = useApp((s) => s.project?.path ?? null);
  const [state, setState] = useState<VisionState | null>(null);
  const [error, setError] = useState<ApiError | null>(null);
  const [revision, setRevision] = useState(0);
  // Saves go to the core one after the other; only the newest answer is taken over.
  const queue = useRef<Promise<unknown>>(Promise.resolve());
  const newest = useRef(0);

  const reload = useCallback(async () => {
    try {
      setState(await api.visionState());
      setError(null);
    } catch (e) {
      setError(toApiError(e));
    }
  }, []);

  useEffect(() => {
    setState(null);
    void reload();
  }, [project, reload]);

  // The workspace view draws what the jobs and calibrations say: tell it when they change.
  const [jobs, setups] = [state?.jobs, state?.setups];
  useEffect(() => {
    if (jobs) cellUi.visionChanged();
  }, [jobs, setups]);

  // The newest state, for a save that has to know which cameras are listed.
  const latest = useRef(state);
  latest.current = state;

  const saveJob = useCallback(
    (job: VisionJob) => {
      const turn = ++newest.current;
      // Show the change at once; the core's answer follows.
      if (job.id) setState((s) => (s ? { ...s, jobs: s.jobs.map((j) => (j.id === job.id ? job : j)) } : s));
      const done = queue.current.then(async () => {
        try {
          const saved = await api.visionSaveJob(job);
          if (turn === newest.current || !job.id) {
            setState((s) => {
              if (!s) return s;
              const known = s.jobs.some((j) => j.id === saved.id);
              return { ...s, jobs: known ? s.jobs.map((j) => (j.id === saved.id ? saved : j)) : [...s.jobs, saved] };
            });
          }
          setRevision((n) => n + 1);
          // A picture file or folder the list does not name yet: the core lists it now.
          const camera = saved.camera;
          if (camera && !(latest.current?.cameras ?? []).some((c) => c.id === camera)) await reload();
          return saved;
        } catch (e) {
          ui.toastError(e);
          await reload();
          return null;
        }
      });
      queue.current = done;
      return done;
    },
    [reload],
  );

  // A call that saves the job in the core: in turn with the saves, the job shown replaced.
  const jobCall = useCallback((call: () => Promise<VisionJob>) => {
    // An older save answering later must not put back the job without what this call changed.
    ++newest.current;
    const done = queue.current.then(async () => {
      try {
        const saved = await call();
        setState((s) => (s ? { ...s, jobs: s.jobs.map((j) => (j.id === saved.id ? saved : j)) } : s));
        setRevision((n) => n + 1);
        return saved;
      } catch (e) {
        ui.toastError(e);
        return null;
      }
    });
    queue.current = done;
    return done;
  }, []);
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

  const deleteJob = useCallback(
    async (id: string) => {
      try {
        await api.visionDeleteJob(id);
      } catch (e) {
        ui.toastError(e);
      }
      await reload();
    },
    [reload],
  );

  const setCalibration = useCallback(
    async (camera: string, calibration: Calibration) => {
      try {
        const saved = await api.visionSetCalibration(camera, calibration);
        setState((s) => {
          if (!s) return s;
          return { ...s, setups: replaceSetup(s.setups, camera, saved) };
        });
        setRevision((n) => n + 1);
      } catch (e) {
        ui.toastError(e);
        await reload();
      }
    },
    [reload],
  );

  const practice = useCallback(async (belt?: boolean, checks?: boolean, codes?: boolean, shiny?: boolean, bin?: boolean, text?: boolean, wide?: boolean, kinds?: boolean) => {
    try {
      const job = await api.visionPractice(belt, checks, codes, shiny, bin, text, wide, kinds);
      await reload();
      setRevision((n) => n + 1);
      return job;
    } catch (e) {
      ui.toastError(e);
      return null;
    }
  }, [reload]);

  /** Show the chessboard on the practice cameras (or the parts again). */
  const practiceBoard = useCallback(async (on: boolean) => {
    try {
      const next = await api.visionPracticeBoard(on);
      setState(next);
      setRevision((n) => n + 1);
    } catch (e) {
      ui.toastError(e);
    }
  }, []);

  const [searching, setSearching] = useState(false);
  const findCameras = useCallback(async () => {
    setSearching(true);
    try {
      setState(await api.visionFindCameras());
    } catch (e) {
      ui.toastError(e);
    } finally {
      setSearching(false);
    }
  }, []);

  const setCameraSettings = useCallback(async (settings: CameraSettings) => {
    try {
      setState(await api.visionSetCameraSettings(settings));
      setRevision((n) => n + 1);
    } catch (e) {
      ui.toastError(e);
    }
  }, []);

  const takeAddress = useCallback(async (camera: string) => {
    setSearching(true);
    try {
      setState(await api.visionCameraTakeAddress(camera));
      setRevision((n) => n + 1);
    } catch (e) {
      ui.toastError(e);
    } finally {
      setSearching(false);
    }
  }, []);

  const stepFolder = useCallback(async (camera: string, by: number) => {
    try {
      setState(await api.visionStepFolder(camera, by));
      setRevision((n) => n + 1);
    } catch (e) {
      ui.toastError(e);
    }
  }, []);

  const takeState = useCallback((next: VisionState) => {
    setState(next);
    setRevision((n) => n + 1);
  }, []);

  return {
    state,
    error,
    revision,
    reload,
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
 * on screen. Not live: one picture whenever `revision` changes or `shoot` is called.
 */
export function usePicture(
  job: VisionJob | null,
  live: boolean,
  revision: number,
  root: RefObject<HTMLElement | null>,
): Picture {
  const [frame, setFrame] = useState<VisionFrame | null>(null);
  const [error, setError] = useState<ApiError | null>(null);
  const [waiting, setWaiting] = useState(false);
  const [nonce, setNonce] = useState(0);
  const visible = useRef(true);
  const id = job?.id ?? null;
  const camera = job?.camera ?? null;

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
        const next = await api.visionFrame(id, { maxWidth: PICTURE_WIDTH });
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
  }, [id, camera, live, revision, nonce]);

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
