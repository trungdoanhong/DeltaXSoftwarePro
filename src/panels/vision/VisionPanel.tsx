// Vision: let a camera find parts and hand their robot positions to a program. One job is
// set up in five steps — Image, Calibration, Parts, Output, Run — next to the live picture.
// The panel never moves a robot: for calibration the user brings the tool to a mark
// themselves and the panel only reads where it is. OWNER: ui-vision.
import { IconAlertTriangle, IconCamera, IconCheck, IconPlus } from "@tabler/icons-react";
import { robotInUse } from "../../store/inUse";
import { useEffect, useRef, useState } from "react";
import { api } from "../../api";
import { cameraOf } from "../../api/cameras";
import type { FoundPart, TeachBox, TeachBy, TeachProposal, TextReads, VisionJob, VisionRegion } from "../../api/types";
import { ErrorNote } from "../../components/ErrorNote";
import { formatCoord } from "../../components/format";
import { Segmented } from "../../components/Segmented";
import { Spinner } from "../../components/Spinner";
import { useT } from "../../i18n";
import { useApp, useDevices } from "../../store/app";
import { ui, useUi } from "../../store/ui";
import type { PanelProps } from "../../workspace/panels";
import { BinCalibration, BinSection } from "./BinStep";
import { CalibrationStep } from "./CalibrationStep";
import { CommitText, DeleteButton } from "./fields";
import { FolderPager } from "./FolderPager";
import { ImageStep } from "./ImageStep";
import {
  anyPartAt,
  beltMoves,
  calibrationFor,
  camerasOf,
  countFound,
  emptyJob,
  firstOpenStep,
  freeJobName,
  jobScale,
  listNumbers,
  middleOf,
  partAt,
  pickOnFrame,
  pickOnSample,
  setupOf,
  turnOf,
  STEPS,
  stepStates,
  uncalibrated,
  type StepId,
} from "./model";
import { cameraName, jobLabel, type Translate } from "./names";
import { OutputStep } from "./OutputStep";
import { PartsStep } from "./PartsStep";
import { Picture, type Marker } from "./Picture";
import { PracticeStart, type PracticeKind } from "./PracticeStart";
import { RunStep } from "./RunStep";
import { isTypingTarget } from "../control/jog";
import { taskReporter, useTask } from "../../workspace/tasks";
import { pictureKey, useDetectors, usePicture, useVision } from "./useVision";
import "./VisionPanel.css";

/** From this width on the picture and the step stand side by side. */
const WIDE = 720;

/** What `vision.practice` takes for each ready-made practice job. */
const PRACTICE_ARGS: Record<PracticeKind, [boolean?, boolean?, boolean?, boolean?, boolean?, boolean?, boolean?, boolean?]> = {
  table: [],
  belt: [true],
  checks: [false, true],
  codes: [false, false, true],
  shiny: [false, false, false, true],
  bin: [false, false, false, false, true],
  text: [false, false, false, false, false, true],
  wide: [false, false, false, false, false, false, true],
  kinds: [false, false, false, false, false, false, false, true],
};

export function VisionPanel(_props: PanelProps) {
  const t = useT();
  const root = useRef<HTMLDivElement>(null);
  const view = useRef<HTMLDivElement>(null);
  const vision = useVision();
  const [selected, setSelected] = useState<string | null>(null);
  const [step, setStep] = useState<StepId>("image");
  const [live, setLive] = useState(true);
  const [drawing, setDrawing] = useState(false);
  const [proposal, setProposal] = useState<TeachProposal | null>(null);
  const [teaching, setTeaching] = useState(false);
  // The sample of the proposal shown, as it was taught: teaching it again starts from it.
  const [sample, setSample] = useState<TeachBox | null>(null);
  const [leavingOut, setLeavingOut] = useState(false);
  // Reading text: the next box drawn is a line of text, for a new part or more characters for one.
  const [textFor, setTextFor] = useState<number | "new" | null>(null);
  // A check learned from good parts waiting for a good part to be clicked on the picture.
  const [learning, setLearning] = useState<{ part: number; check: number } | null>(null);
  // The kind whose examples the next clicks on the picture name.
  const [naming, setNaming] = useState<{ part: number; kind: string } | null>(null);
  const [textBox, setTextBox] = useState<TeachBox | null>(null);
  // The part whose pick point the next click on the picture sets: one of the job's, or the proposal ("new").
  const [placing, setPlacing] = useState<number | "new" | null>(null);
  const [pending, setPending] = useState<[number, number] | null>(null);
  // "+": the start page again, with the practice scenes, while the project has jobs.
  const [starting, setStarting] = useState(false);
  // Which of the job's cameras is looked at; null: its first one.
  const [seenCamera, setSeenCamera] = useState<string | null>(null);
  // The spot of the found part clicked: followed from picture to picture.
  const [pickedAt, setPickedAt] = useState<[number, number] | null>(null);
  const [listed, setListed] = useState<FoundPart[] | null>(null);
  const [busy, setBusy] = useState(false);
  const [wide, setWide] = useState(false);
  const [room, setRoom] = useState({ width: 0, height: 0 });

  const jobs = vision.state?.jobs ?? [];
  const job = jobs.find((j) => j.id === selected) ?? jobs[0] ?? null;
  const jobId = job?.id ?? null;
  const setups = vision.state?.setups ?? [];
  const cameras = job ? camerasOf(job) : [];
  const seen = seenCamera && cameras.includes(seenCamera) ? seenCamera : (job?.camera ?? null);
  // Parts are taught and the search area is drawn on the first camera's picture.
  const other = seen !== (job?.camera ?? null);
  const missing = job ? uncalibrated(job, setups) : [];
  const setup = other ? setups.find((s) => s.camera === seen) : setupOf(job, setups);
  // Calibration: each robot keeps its own with the camera; the step shows the chosen one's.
  const robots = useDevices().filter((d) => d.config.kind === "robot" && d.connection === "connected");
  const active = useUi((s) => s.activeDevice);
  const [calRobot, setCalRobot] = useState<string | null>(null);
  const calDevice =
    robots.find((d) => d.config.id === calRobot) ??
    robots.find((d) => d.config.id === setup?.calibration.robot) ??
    robotInUse(robots, active);
  // A proposal talks about the picture it was taught on: hold that picture.
  const picture = usePicture(starting ? null : job, live && !proposal, pictureKey(job, vision.state, vision.turns), root, seen);
  const running = useApp((s) => s.cell.running.map((id) => s.programs[id]?.name || id).join(", "));
  const frame = picture.frame;
  const attempt = useTask(s => s.observer?.attempt);
  useEffect(() => {
    if (!attempt) return;
    const report = taskReporter();
    if (job?.camera !== "sim" || job.name !== "Practice") return report("visionStep", "other");
    report("drawing", drawing ? "yes" : "no");
    report("proposal", proposal ? "yes" : "no");
    if (!frame || frame.job !== job.id) return;
    report("visionStep", step);
    if (step === "image" || step === "parts") {
      report("barsVisible", frame.found.some(part => part.name === "Blue bar" && !part.unclear) ? "yes" : "no");
    }
    if (step === "image") {
      report("image");
      report("region", job.region ? JSON.stringify(job.region) : "");
    }
    if (step === "calibration" && setup?.calibration.fit) report("calibration", String(setup.calibration.fit.mmPerPx));
    if (step === "parts" && job.parts.some(part => part.name === "Blue bar")) report("parts");
    if (step === "output") report("output");
  }, [frame, job, step, setup, attempt, drawing, proposal]);
  const [external, setExternal] = useDetectors(Boolean(job?.detector));

  useEffect(() => {
    const el = root.current;
    if (!el) return;
    const observer = new ResizeObserver(([entry]) => setWide(entry.contentRect.width >= WIDE));
    observer.observe(el);
    return () => observer.disconnect();
  }, []);

  // A folder of pictures as the camera: ← and → show the picture before and after, while
  // focus is in the panel and not in a field.
  const folderCamera = job?.camera && cameraOf(job.camera).kind === "folder" ? job.camera : null;
  const keys = useRef({ folderCamera, step: vision.stepFolder });
  keys.current = { folderCamera, step: vision.stepFolder };
  const shown = vision.state !== null && job !== null;
  useEffect(() => {
    const el = root.current;
    if (!el) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.defaultPrevented || e.altKey || e.ctrlKey || e.metaKey || e.shiftKey || isTypingTarget(e.target)) return;
      const by = e.key === "ArrowLeft" ? -1 : e.key === "ArrowRight" ? 1 : 0;
      const { folderCamera: camera, step } = keys.current;
      if (!by || !camera) return;
      e.preventDefault();
      void step(camera, by);
    };
    el.addEventListener("keydown", onKeyDown);
    return () => el.removeEventListener("keydown", onKeyDown);
  }, [shown]);
  useEffect(() => {
    const el = view.current;
    if (!el) return;
    const observer = new ResizeObserver(([entry]) =>
      setRoom({ width: Math.floor(entry.contentRect.width), height: Math.floor(entry.contentRect.height) }),
    );
    observer.observe(el);
    return () => observer.disconnect();
  }, [jobId, starting]);

  // Another job: open it at the first step that still needs work.
  useEffect(() => {
    setDrawing(false);
    setProposal(null);
    setSample(null);
    setLeavingOut(false);
    setPlacing(null);
    setTextFor(null);
    setTextBox(null);
    setLearning(null);
    setNaming(null);
    setPending(null);
    setPickedAt(null);
    setListed(null);
    const current = vision.state?.jobs.find((j) => j.id === jobId);
    if (!current) return;
    const first = firstOpenStep(stepStates(current, setups, false));
    setStep(first);
    setSeenCamera(first === "calibration" ? (uncalibrated(current, setups)[0] ?? null) : null);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [jobId]);

  // The part clicked, wherever the newest picture has it: it is followed as it moves.
  const picked = pickedAt && frame ? anyPartAt(frame.found, pickedAt) : null;
  useEffect(() => {
    if (!pickedAt || !frame) return;
    const now = anyPartAt(frame.found, pickedAt);
    if (!now) return setPickedAt(null);
    const [u, v] = middleOf(now);
    if (u !== pickedAt[0] || v !== pickedAt[1]) setPickedAt([u, v]);
  }, [frame, pickedAt]);

  const lookAt = (camera: string) => {
    setSeenCamera(camera);
    setPending(null);
    setPickedAt(null);
  };
  const goTo = (next: StepId) => {
    setStep(next);
    setPickedAt(null);
    // Calibration opens on a camera that still needs it, the other steps on the first one.
    if (next !== "calibration") setSeenCamera(null);
    else if (missing.length && !missing.includes(seen ?? "")) setSeenCamera(missing[0]);
    setDrawing(false);
    setPlacing(null);
    setTextFor(null);
    setTextBox(null);
    setLearning(null);
    setNaming(null);
    setPending(null);
  };

  const create = async () => {
    setBusy(true);
    const saved = await vision.saveJob(emptyJob(freeJobName(t("vision.job.default"), jobs)));
    setBusy(false);
    if (!saved) return;
    setSelected(saved.id);
    setStarting(false);
  };
  const practice = async (belt?: boolean, checks?: boolean, codes?: boolean, shiny?: boolean, bin?: boolean, text?: boolean, wide?: boolean, kinds?: boolean) => {
    setBusy(true);
    const made = await vision.practice(belt, checks, codes, shiny, bin, text, wide, kinds);
    setBusy(false);
    if (!made) return;
    setSelected(made.id);
    setStarting(false);
  };

  if (!vision.state) {
    return (
      <div className="vis vis-empty" ref={root}>
        {vision.error ? <ErrorNote error={vision.error} actions={<Retry onClick={() => void vision.reload()} />} /> : <Spinner size={18} />}
      </div>
    );
  }

  if (!job || starting) {
    return (
      <div className="vis" ref={root}>
        <PracticeStart busy={busy} onBack={job ? () => setStarting(false) : undefined} onNew={() => void create()} onPractice={(kind) => void practice(...PRACTICE_ARGS[kind])} />
      </div>
    );
  }

  const saveJob = (next: VisionJob) => void vision.saveJob(next);
  const states = stepStates(job, setups, picture.error !== null);
  const allCalibrations = seen ? setups.filter((s) => s.camera === seen).map((s) => s.calibration) : [];
  const calibration = step === "calibration" && seen ? calibrationFor(setups, seen, calDevice?.config.id ?? null) : setup?.calibration;
  // While a sample is taught, the picture held shows what is like it, in its colour.
  const teachingLook = step === "parts" && proposal && proposal.part.finder.kind !== "text" ? proposal : null;
  const shownFound = teachingLook ? (teachingLook.like ?? []) : (frame?.found ?? []);
  const shownParts = teachingLook ? [...job.parts.filter((p) => p.id !== teachingLook.part.id), teachingLook.part] : job.parts;
  const found = frame && step !== "calibration" ? shownFound : [];
  const ignored = frame && step !== "calibration" && !teachingLook ? (frame.ignored ?? []) : [];
  const counts = countFound(frame?.found ?? []);
  const shownCounts = countFound(shownFound);
  const cameraOfId = (id: string) => vision.state?.cameras.find((c) => c.id === id) ?? { id, name: cameraOf(id).rest };
  // Numbered as listed, where the parts lie still since.
  const numbers = step === "output" && listed && !beltMoves(job.belt) ? listNumbers(found, listed) : undefined;

  // The job and the calibration keep pixels of the picture they were made on.
  const jobZoom = frame && job.imageSize ? frame.width / job.imageSize[0] : 1;
  const calZoom = frame && calibration?.imageSize ? frame.width / calibration.imageSize[0] : 1;
  const region: VisionRegion | null = job.region && !other
    ? { x: job.region.x * jobZoom, y: job.region.y * jobZoom, width: job.region.width * jobZoom, height: job.region.height * jobZoom }
    : null;
  const bin = job.bin ?? null;
  const markers: Marker[] =
    step === "calibration" && bin
      ? bin.points.map((p, n) => ({ image: p.pixel, robot: [p.robot[0], p.robot[1]] as [number, number], check: false, label: `${n + 1}` }))
      : step === "calibration"
      ? [
          ...(calibration?.points ?? []).map((p) => ({ ...p, image: [p.image[0] * calZoom, p.image[1] * calZoom] as [number, number] })),
          // The tool's P1 and P2, labelled with their placement.
          ...(calibration?.tool?.placements ?? []).flatMap((p, n) =>
            p.image.map((image, k) => ({
              image: [image[0] * calZoom, image[1] * calZoom] as [number, number],
              robot: [0, 0] as [number, number],
              check: p.check,
              label: `${n + 1}·P${k + 1}`,
            })),
          ),
        ]
      : [];
  const board = step === "calibration" ? calibration?.board : null;
  const boardZoom = frame && board ? frame.width / board.imageSize[0] : 1;
  const corners: [number, number][] = board ? board.corners.map(([u, v]) => [u * boardZoom, v * boardZoom]) : [];
  const placingPick = step === "parts" && placing !== null;
  const learningAt = step === "parts" && learning !== null;
  const namingAt = step === "parts" && naming !== null;
  const mode =
    other && step !== "calibration"
      ? "none"
      : placingPick || learningAt || namingAt || step === "calibration"
      ? "point"
      : (step === "parts" && !job.detector && !bin) || (step === "image" && drawing)
        ? "box"
        : "none";

  const onBox = async (box: TeachBox) => {
    if (step === "image") {
      setDrawing(false);
      saveJob({
        ...job,
        region: { x: box.x / jobZoom, y: box.y / jobZoom, width: box.width / jobZoom, height: box.height / jobZoom },
      });
      return;
    }
    // A line of text: taught once what it says is typed.
    if (textFor !== null) {
      setProposal(null);
      setTextBox(box);
      return;
    }
    // A box drawn while leaving out: an area of the sample whose edges are not the part.
    if (leavingOut && sample && proposal) {
      setLeavingOut(false);
      await teach({ ...sample, ignore: [...(sample.ignore ?? []), box] });
      return;
    }
    await teach(box);
  };
  const teach = async (box: TeachBox): Promise<boolean> => {
    setTeaching(true);
    try {
      const report = taskReporter();
      setProposal(await api.visionTeach(job.id, box));
      if (job.camera === "sim" && job.name === "Practice") report("sample", "pending");
      setSample(box);
      return true;
    } catch (e) {
      ui.toastError(e);
      return false;
    } finally {
      setTeaching(false);
    }
  };
  // The line in the box taught with what it says; a wrong box or text is said, and the box stays.
  const teachText = async (text: string, reads: TextReads) => {
    if (!textBox || textFor === null) return;
    if (await teach({ ...textBox, by: "text", text, reads, part: textFor === "new" ? null : textFor })) {
      setTextBox(null);
      setTextFor(null);
    }
  };
  const readText = (target: number | "new" | null) => {
    setProposal(null);
    setTextBox(null);
    setTextFor(target);
    setLeavingOut(false);
    setPlacing(null);
    setLearning(null);
  };
  // Good parts learned into a check: every part on the picture, or the next one clicked.
  const learn = (part: number, check: number, every: boolean) => {
    if (every) {
      setLearning(null);
      void vision.learnCheck(job.id, part, check, null);
      return;
    }
    setPlacing(null);
    setLeavingOut(false);
    setTextFor(null);
    setTextBox(null);
    setNaming(null);
    setLearning(learning?.part === part && learning.check === check ? null : { part, check });
  };
  // Examples of a kind named on the picture: each click names the part there; naming goes on.
  const name = (next: { part: number; kind: string } | null) => {
    setPlacing(null);
    setLeavingOut(false);
    setTextFor(null);
    setTextBox(null);
    setLearning(null);
    setNaming(next);
  };
  const nameAt = (at: [number, number]) => {
    if (naming) void vision.addKindExample(job.id, naming.part, naming.kind, at);
  };
  const layOut =
    job.camera === "sim:kinds"
      ? () =>
          void api
            .visionPracticeLayout()
            .then(() => picture.shoot())
            .catch((e: unknown) => ui.toastError(e))
      : null;
  const learnAt = (at: [number, number]) => {
    if (!learning) return;
    setLearning(null);
    void vision.learnCheck(job.id, learning.part, learning.check, at);
  };
  // The sample taught again by its look or by its shape; its left-out areas only count by shape.
  const teachBy = (by: TeachBy) => {
    if (sample) void teach({ ...sample, by, ignore: by === "shape" ? sample.ignore : [] });
  };
  const changeProposal = (next: TeachProposal | null) => {
    setProposal(next);
    if (!next) {
      setSample(null);
      setLeavingOut(false);
    }
    if (placing === "new") setPlacing(null);
  };
  // The pick point clicked on the sample taught, or on a part of its kind in the picture.
  const placePick = (click: [number, number]) => {
    if (placing === "new") {
      const model = proposal?.part.model;
      const at = proposal?.part.taughtAt;
      if (!proposal || !model || !at) return setPlacing(null);
      // The sample lies as it was taught: not turned.
      const pick = pickOnSample(model, click, [at.u * jobZoom, at.v * jobZoom], 0, jobZoom);
      if (!pick) return void ui.toast("warning", t("vision.parts.pick.outside"));
      setProposal({ ...proposal, part: { ...proposal.part, model: { ...model, pick } } });
      setPlacing(null);
      return;
    }
    const part = job.parts.find((p) => p.id === placing);
    const model = part?.model;
    if (!part || !model) return setPlacing(null);
    const on = partAt(frame?.found ?? [], part.id, click);
    if (!on) return void ui.toast("warning", t("vision.parts.pick.noPart", { name: part.name }));
    const pick = pickOnSample(model, click, middleOf(on), turnOf(model, on), jobZoom);
    if (!pick) return void ui.toast("warning", t("vision.parts.pick.outside"));
    saveJob({ ...job, parts: job.parts.map((p) => (p.id === part.id ? { ...p, model: { ...model, pick } } : p)) });
    setPlacing(null);
  };
  const proposalModel = proposal?.part.model;
  const proposalAt = proposal?.part.taughtAt;
  const proposalPick =
    step === "parts" && proposalModel && proposalAt ? pickOnFrame(proposalModel, [proposalAt.u * jobZoom, proposalAt.v * jobZoom], 0, jobZoom) : null;

  // The picture file or folder is gone: say so, not only "Not found".
  const kind = seen ? cameraOf(seen).kind : null;
  const lost = picture.error?.code === "notFound" && (kind === "file" || kind === "folder") ? kind : null;

  // In the empty picture's place, or under the last one there is.
  const failure = picture.error ? (
    <div className="vis-failure">
      <ErrorNote
        error={picture.error}
        text={lost ? t(lost === "folder" ? "vision.picture.folderLost" : "vision.picture.fileLost", { name: cameraOf(seen!).rest }) : undefined}
        actions={
          <>
            {lost && step !== "image" ? (
              <button type="button" className="btn sm" onClick={() => goTo("image")}>
                {t("vision.picture.choose")}
              </button>
            ) : null}
            <Retry onClick={picture.shoot} />
          </>
        }
      />
      {picture.error.code === "systemDenied" ? <p className="vis-note warn">{t("vision.picture.permission")}</p> : null}
    </div>
  ) : null;

  // As large as the room allows; in the narrow layout the width alone decides.
  const size = (() => {
    if (!frame || room.width <= 0) return { width: 0, height: 0 };
    const ratio = frame.height / frame.width;
    let width = room.width;
    if (wide && room.height > 0) width = Math.min(width, room.height / ratio);
    else width = Math.min(width, (window.innerHeight * 0.55) / ratio);
    return { width: Math.floor(width), height: Math.floor(width * ratio) };
  })();

  return (
    // Focusable, so a click on the picture keeps the keys (← → of a folder) in the panel.
    <div className="vis" ref={root} data-wide={wide} tabIndex={-1}>
      <header className="vis-bar">
        {jobs.length > 1 ? (
          <select data-task="visionJob" className="select" aria-label={t("vision.job")} value={job.id} onChange={(e) => setSelected(e.target.value)}>
            {jobs.map((j) => (
              <option key={j.id} value={j.id}>
                {jobLabel(j.name, t)}
              </option>
            ))}
          </select>
        ) : null}
        <CommitText
          key={job.id}
          className="input vis-name"
          value={job.name}
          label={t("vision.job.name")}
          valid={(name) => !jobs.some((j) => j.id !== job.id && j.name.toLowerCase() === name.toLowerCase())}
          onCommit={(name) => saveJob({ ...job, name })}
        />
        {/* One job has no list to say it in. */}
        {jobs.length === 1 && jobLabel(job.name, t) !== job.name ? <span className="small muted">{jobLabel(job.name, t).slice(job.name.length + 1)}</span> : null}
        <button type="button" className="btn icon" title={t("vision.empty.new")} aria-label={t("vision.empty.new")} disabled={busy} onClick={() => setStarting(true)}>
          <IconPlus size={16} aria-hidden />
        </button>
        <DeleteButton
          key={`delete-${job.id}`}
          label={t("vision.job.delete")}
          title={t("vision.job.delete.title", { name: job.name })}
          body={t("vision.job.delete.body")}
          onDelete={() => void vision.deleteJob(job.id)}
        />
        <span className="grow" />
        <label className="row small" title={t("vision.live.hint")}>
          <input type="checkbox" checked={live} onChange={(e) => setLive(e.target.checked)} />
          {t("vision.live")}
        </label>
        {live ? null : (
          <button type="button" className="btn sm" disabled={!job.camera} onClick={picture.shoot}>
            <IconCamera size={15} aria-hidden />
            {t("vision.shot")}
          </button>
        )}
      </header>

      {running && (
        <p className="vis-note warn vis-running" role="status">
          {t("vision.running", { programs: running })}
        </p>
      )}

      <nav className="vis-steps" role="tablist" aria-label={t("panel.vision.title")}>
        {STEPS.map((id, index) => (
          <button
            key={id}
            type="button"
            role="tab"
            aria-selected={step === id}
            data-task={id}
            data-state={states[id]}
            title={t(`vision.state.${states[id]}`)}
            onClick={() => goTo(id)}
          >
            <span className="vis-step-mark" aria-hidden>
              {states[id] === "done" ? <IconCheck size={12} stroke={3} /> : states[id] === "warn" ? <IconAlertTriangle size={12} /> : index + 1}
            </span>
            {t(`vision.step.${id}`)}
          </button>
        ))}
      </nav>

      <div className="vis-body">
        <section className="vis-view">
          {cameras.length > 1 && seen ? (
            <div className="row vis-wrap">
              <Segmented
                label={t("vision.picture.camera")}
                value={seen}
                options={cameras.map((id, n) => ({
                  value: id,
                  label: t(missing.includes(id) ? "vision.picture.cameraOpen" : "vision.picture.cameraN", { n: n + 1 }),
                  title: cameraName(cameraOfId(id), t),
                }))}
                onChange={lookAt}
              />
              <span className="small muted">{cameraName(cameraOfId(seen), t)}</span>
            </div>
          ) : null}
          {frame || folderCamera ? (
            <div className="row vis-wrap vis-status">
              {folderCamera ? (
                <FolderPager
                  place={vision.state.cameras.find((c) => c.id === folderCamera)?.folder ?? null}
                  step={(by) => void vision.stepFolder(folderCamera, by)}
                />
              ) : null}
              {frame ? (
                <>
                  <span className={shownCounts.clear ? "chip ok" : "chip"}>
                    {t(teachingLook ? "vision.picture.like" : cameras.length > 1 ? "vision.picture.foundHere" : "vision.picture.found", { n: shownCounts.clear })}
                  </span>
                  {shownCounts.passed + shownCounts.failed ? (
                    <>
                      <span className={shownCounts.passed ? "chip ok" : "chip"}>{t("vision.picture.passed", { n: shownCounts.passed })}</span>
                      <span className={shownCounts.failed ? "chip bad" : "chip"}>{t("vision.picture.failed", { n: shownCounts.failed })}</span>
                    </>
                  ) : null}
                  {shownCounts.unclear ? (
                    <span className="chip warn" title={t("vision.picture.unclear.hint")}>
                      {t("vision.picture.unclear", { n: shownCounts.unclear })}
                    </span>
                  ) : null}
                  {ignored.length ? <span className="chip">{t("vision.picture.ignored", { n: ignored.length })}</span> : null}
                  <span className="small faint mono">{t("vision.picture.took", { ms: Math.round(frame.tookMs) })}</span>
                </>
              ) : null}
            </div>
          ) : null}
          {/* Always as high, so the picture does not jump as parts come and go. */}
          {frame && step !== "calibration" ? (
            <p className="vis-told small" role="status">
              {teachingLook ? "" : picked ? tell(picked, t) : [...counts.why].map(([why, n]) => t("vision.picture.why", { n, why: t(`vision.unclear.${why}`) })).join(" · ") || (counts.clear ? t("vision.picture.click") : "")}
            </p>
          ) : null}
          <div className="vis-room" ref={view}>
            {frame && size.width > 0 ? (
              <Picture
                frame={frame}
                parts={shownParts}
                found={found}
                picked={teachingLook ? null : picked}
                numbers={numbers}
                onPick={step === "calibration" || teachingLook ? undefined : setPickedAt}
                ignored={ignored}
                confidence={Boolean(job.detector)}
                region={region}
                markers={markers}
                corners={corners}
                pending={step === "calibration" ? pending : null}
                mode={mode}
                outline={step === "parts" ? (proposal?.edges ?? []) : []}
                leftOut={step === "parts" && proposal ? (sample?.ignore ?? []) : []}
                leaving={step === "parts" && leavingOut}
                held={step === "parts" ? textBox : null}
                pick={proposalPick}
                size={size}
                onBox={(box) => void onBox(box)}
                onPoint={namingAt ? nameAt : learningAt ? learnAt : placingPick ? placePick : setPending}
              />
            ) : (
              <div className="vis-blank">
                {failure ?? (picture.waiting ? (
                  <>
                    <Spinner size={18} />
                    <span>{t("vision.picture.waiting")}</span>
                  </>
                ) : (
                  <>
                    <span>{t("vision.picture.none")}</span>
                    {step === "image" ? null : (
                      <button type="button" className="btn sm" onClick={() => goTo("image")}>
                        {t("vision.picture.choose")}
                      </button>
                    )}
                  </>
                ))}
              </div>
            )}
          </div>
          {other && (step === "image" || step === "parts") ? <p className="vis-note">{t("vision.picture.firstOnly")}</p> : null}
          {frame?.problem && step !== "parts" ? <p className="vis-note warn">{frame.problem}</p> : null}
          {frame ? failure : null}
        </section>

        <aside className="vis-side" role="tabpanel">
          {step === "calibration" && cameras.length > 1 && missing.length ? (
            <div className="vis-note warn vis-missing">
              <span>{t("vision.calib.missing", { names: missing.map((id) => `${cameras.indexOf(id) + 1} (${cameraName(cameraOfId(id), t)})`).join(", ") })}</span>
              {missing.includes(seen ?? "") ? null : (
                <button type="button" className="btn sm" onClick={() => lookAt(missing[0])}>
                  {t("vision.calib.missing.open", { n: cameras.indexOf(missing[0]) + 1 })}
                </button>
              )}
            </div>
          ) : null}
          {step === "image" ? (
            <ImageStep
              job={job}
              cameras={vision.state.cameras}
              frame={frame}
              drawing={drawing}
              setDrawing={setDrawing}
              saveJob={saveJob}
              refresh={() => void vision.findCameras()}
              searching={vision.searching}
              settings={vision.state.cameraSettings.find((c) => c.camera === job.camera)}
              setSettings={(settings) => void vision.setCameraSettings(settings)}
              takeAddress={(camera) => void vision.takeAddress(camera)}
              practiceParts={vision.state.practiceParts ?? []}
              takeState={vision.takeState}
            />
          ) : step === "parts" && bin ? (
            <BinSection job={job} bin={bin} saveJob={saveJob} counts={counts.byPart} />
          ) : step === "parts" && !job.camera && !job.detector && job.parts.length === 0 ? (
            <p className="vis-note">{t("vision.picture.none")}</p>
          ) : step === "parts" ? (
            <PartsStep
              job={job}
              scale={jobScale(job, calibration)}
              counts={counts.byPart}
              proposal={proposal}
              teaching={teaching}
              setProposal={changeProposal}
              saveJob={saveJob}
              saveJobNow={vision.saveJob}
              external={external}
              setExternal={setExternal}
              frame={frame}
              shoot={picture.shoot}
              canShoot={Boolean(job.camera)}
              teachBy={teachBy}
              leavingOut={leavingOut}
              setLeavingOut={(on) => {
                setPlacing(null);
                setLeavingOut(on);
              }}
              textFor={textFor}
              textBox={textBox}
              readText={readText}
              learning={learning}
              learn={learn}
              naming={naming}
              setNaming={name}
              trainKinds={(part) => void vision.trainKinds(job.id, part)}
              layOut={layOut}
              teachText={(text, reads) => void teachText(text, reads)}
              leftOut={sample?.ignore?.length ?? 0}
              clearLeftOut={() => sample && void teach({ ...sample, ignore: [] })}
              placing={placing}
              setPlacing={(next) => {
                setLeavingOut(false);
                setLearning(null);
                setNaming(null);
                setPlacing(next);
              }}
            />
          ) : step === "calibration" && bin ? (
            <BinCalibration
              job={job}
              bin={bin}
              saveJob={saveJob}
              robots={robots}
              robot={calDevice}
              setRobot={setCalRobot}
              frame={frame}
              pending={pending}
              setPending={setPending}
            />
          ) : step === "calibration" ? (
            seen ? (
              <CalibrationStep
                key={seen}
                job={job}
                calibration={calibration}
                others={allCalibrations.filter((c) => c !== calibration)}
                robots={robots}
                robot={calDevice}
                setRobot={setCalRobot}
                camera={vision.state.cameras.find((c) => c.id === seen)}
                practiceBoard={vision.state?.practiceBoard ?? false}
                setPracticeBoard={(on) => void vision.practiceBoard(on)}
                frame={frame}
                pending={pending}
                setPending={setPending}
                save={(next) => void vision.setCalibration(seen, next)}
              />
            ) : (
              <p className="vis-note">{t("vision.picture.none")}</p>
            )
          ) : step === "output" ? (
            <OutputStep job={job} jobs={jobs} revision={pictureKey(job, vision.state, vision.turns)} saveJob={saveJob} beltWay={calibration?.fit?.belt ?? null} onListed={setListed} />
          ) : (
            <RunStep job={job} states={states} goTo={goTo} />
          )}
        </aside>
      </div>
    </div>
  );
}

/** What a click on a found part tells: why it is unclear, or what it is, where and how large. */
function tell(f: FoundPart, t: Translate): string {
  const name = f.kind ? `${f.name} · ${f.kind}` : f.name;
  if (f.unclear) return `${name}: ${t(`vision.unclear.${f.unclear}`)}`;
  const failed = (f.checks ?? []).filter((c) => c.fail).map((c) => c.name);
  return [
    name,
    f.pass == null ? null : f.pass ? t("vision.checks.pass") : `${t("vision.checks.fail")}: ${failed.join(", ")}`,
    f.text ?? null,
    f.x === null || f.y === null ? null : `X ${formatCoord(f.x)} Y ${formatCoord(f.y)}`,
    f.widthMm === null || f.lengthMm === null ? null : `${f.widthMm.toFixed(1)} × ${f.lengthMm.toFixed(1)} mm`,
  ]
    .filter(Boolean)
    .join(" · ");
}

function Retry({ onClick }: { onClick: () => void }) {
  const t = useT();
  return (
    <button type="button" className="btn sm" onClick={onClick}>
      {t("common.retry")}
    </button>
  );
}
