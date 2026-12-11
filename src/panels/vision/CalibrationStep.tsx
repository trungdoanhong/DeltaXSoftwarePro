// Step 2 — Calibration: pairs of "this pixel is this robot position". The user moves the
// robot themselves (jog, or by hand); this step only reads where it is. The calibration
// belongs to the camera and is kept in pixels of the raw picture. With a printed
// chessboard, one picture maps the camera onto the table (tilt and lens included) and two
// marks are enough to place the table in robot coordinates. A camera the robot cannot reach
// (upstream of it, over a belt) is calibrated with marks that ride the belt: clicked on one
// picture, carried to the robot, touched, and one touched again further along; or, on a belt
// that stands still while calibrating, with a straight tool laid along it (ToolCard). Every
// robot keeps its own calibration with the camera. OWNER: ui-vision.
import { IconTrash } from "@tabler/icons-react";
import { useEffect, useState } from "react";
import { api } from "../../api";
import { toApiError } from "../../api/errors";
import type {
  ApiError,
  BoardSpec,
  Calibration,
  CalibrationPoint,
  CameraInfo,
  DeviceInfo,
  VisionFrame,
  VisionJob,
} from "../../api/types";
import { ErrorNote } from "../../components/ErrorNote";
import { Segmented } from "../../components/Segmented";
import { formatCoord } from "../../components/format";
import { NumberField } from "../../components/NumberField";
import { useT } from "../../i18n";
import { CommitNumber } from "./fields";
import { beltMoves, emptyCalibration, fitPointCount, fitQuality, pointsNeeded, toolPointsDown, waitingMark } from "./model";
import { ToolCard } from "./ToolCard";

interface Props {
  job: VisionJob;
  /** The calibration of the chosen robot with the job's camera. */
  calibration: Calibration | undefined;
  /** The camera's calibrations for the other robots. */
  others: Calibration[];
  /** Connected robots, and the one chosen. */
  robots: DeviceInfo[];
  robot: DeviceInfo | undefined;
  setRobot: (id: string) => void;
  camera: CameraInfo | undefined;
  /** The practice cameras show the chessboard instead of parts. */
  practiceBoard: boolean;
  setPracticeBoard: (on: boolean) => void;
  frame: VisionFrame | null;
  /** The spot clicked on the picture, frame pixels. */
  pending: [number, number] | null;
  setPending: (point: [number, number] | null) => void;
  save: (calibration: Calibration) => void;
}

const QUALITY = { good: "ok", fair: "warn", poor: "bad" } as const;
const round2 = (value: number) => Math.round(value * 100) / 100;
const mm = (value: number) => `${value.toFixed(2)} mm`;

/** The board of the practice cameras; a fine first guess for a printed one too. */
const DEFAULT_BOARD: BoardSpec = { cols: 9, rows: 6, squareMm: 15 };

export function CalibrationStep(props: Props) {
  const { job, calibration, others, robots, robot, setRobot, camera, practiceBoard, setPracticeBoard, frame, pending, setPending } = props;
  const t = useT();
  const cal = calibration ?? { ...emptyCalibration(), robot: robot?.config.id ?? null };
  // Every save is this robot's calibration.
  const save = (next: Calibration) => props.save({ ...next, robot: robot?.config.id ?? next.robot });
  const [method, setMethod] = useState<"points" | "board">(cal.board ? "board" : "points");
  useEffect(() => {
    if (cal.board) setMethod("board");
  }, [cal.board]);
  // With the board: placed by marks touched, or by a tool laid along the belt.
  const [place, setPlace] = useState<"points" | "tool">(cal.tool ? "tool" : "points");
  useEffect(() => {
    if (cal.tool) setPlace("tool");
  }, [cal.tool]);
  const byTool = method === "board" && place === "tool";
  // Marks that ride the belt: for a camera the robot cannot reach.
  const hasBeltMarks = cal.points.some((p) => p.beltImage != null);
  const [beltMarks, setBeltMarks] = useState(hasBeltMarks);
  useEffect(() => {
    if (hasBeltMarks) setBeltMarks(true);
  }, [hasBeltMarks]);
  const onBelt = beltMoves(job.belt) && beltMarks;
  const position = robot?.state.robot?.position ?? null;
  const trusted = robot?.state.robot?.positionTrusted ?? false;

  const [x, setX] = useState<number | null>(null);
  const [y, setY] = useState<number | null>(null);
  const takeRobot = () => {
    setX(position ? round2(position.x) : null);
    setY(position ? round2(position.y) : null);
  };
  // A new spot on the picture starts with where the robot is right now.
  useEffect(() => {
    if (pending) takeRobot();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [pending?.[0], pending?.[1]]);

  const [sure, setSure] = useState(false);
  const change = (points: CalibrationPoint[], patch: Partial<Calibration> = {}) => save({ ...cal, ...patch, points });
  const edit = (index: number, patch: Partial<CalibrationPoint>) =>
    change(cal.points.map((p, i) => (i === index ? { ...p, ...patch } : p)));

  const add = () => {
    if (!pending || !frame) return;
    if (!onBelt && (x === null || y === null)) return;
    if (onBelt && frame.belt == null) return;
    // Points live in pixels of the picture the first point was taken on.
    const k = cal.imageSize ? cal.imageSize[0] / frame.width : 1;
    const image: [number, number] = [pending[0] * k, pending[1] * k];
    // On the belt the robot touches the mark later, once the belt has carried it over.
    const point: CalibrationPoint = onBelt
      ? { image, robot: [0, 0], check: false, beltImage: frame.belt, beltRobot: null }
      : { image, robot: [x ?? 0, y ?? 0], check: false };
    change([...cal.points, point], { imageSize: cal.imageSize ?? [frame.width, frame.height] });
    setPending(null);
  };

  // Where the belt is now, for a touch; an error says why it is not known.
  const [touchError, setTouchError] = useState<ApiError | null>(null);
  const beltNow = async (): Promise<number | null> => {
    setTouchError(null);
    try {
      const belt = await api.visionBeltPosition(job.id);
      if (belt === null) setTouchError({ code: "invalidArgument", message: t("vision.calib.belt.unknown") });
      return belt;
    } catch (e) {
      setTouchError(toApiError(e));
      return null;
    }
  };
  const touch = async (index: number) => {
    if (!position) return;
    const belt = await beltNow();
    if (belt === null) return;
    edit(index, { robot: [round2(position.x), round2(position.y)], beltRobot: belt });
  };
  const touchAgain = async (index: number) => {
    if (!position) return;
    const belt = await beltNow();
    if (belt === null) return;
    change(cal.points, { again: { point: index, robot: [round2(position.x), round2(position.y)], belt } });
  };
  /** Another robot's marks, to be touched again by this one (the same picture). */
  const copyMarks = (from: Calibration) =>
    change(
      from.points.map((p) => ({ image: p.image, check: p.check, robot: [0, 0] as [number, number], beltImage: p.beltImage ?? null, beltRobot: null })),
      { imageSize: from.imageSize, again: null, board: null },
    );
  const touched = cal.points.map((p, i) => ({ p, i })).filter(({ p }) => p.beltRobot != null);
  const [againAt, setAgainAt] = useState<number | null>(null);
  const againMark = touched.find(({ i }) => i === againAt)?.i ?? touched[0]?.i ?? null;
  const sources = others.filter((o) => o.points.some((p) => p.beltImage != null));

  const fit = cal.fit;
  const needed = pointsNeeded(cal);
  const quality = fit ? fitQuality(fit) : null;
  const resized = Boolean(frame && cal.imageSize && cal.imageSize[0] !== frame.width);

  return (
    <div className="vis-step">
      <Segmented
        label={t("vision.calib.method")}
        value={method}
        options={[
          { value: "points", label: t("vision.calib.method.points") },
          { value: "board", label: t("vision.calib.method.board"), title: t("vision.calib.method.board.hint") },
        ]}
        onChange={(next) => {
          setMethod(next);
          // Back to points alone: the board stops counting (find it again to bring it back),
          // and the tool with it.
          if (next === "points" && (cal.board || cal.tool)) save({ ...cal, board: null, tool: null });
        }}
      />

      {method === "board" ? (
        <BoardCard
          cal={cal}
          camera={camera}
          practiceBoard={practiceBoard}
          setPracticeBoard={setPracticeBoard}
          save={(board) =>
            save({ ...cal, board, imageSize: cal.points.length && cal.imageSize ? cal.imageSize : board?.imageSize ?? cal.imageSize })
          }
        />
      ) : null}

      {method === "board" ? (
        <Segmented
          label={t("vision.calib.place")}
          value={place}
          options={[
            { value: "points", label: t("vision.calib.place.points") },
            { value: "tool", label: t("vision.calib.place.tool"), title: t("vision.calib.place.tool.hint") },
          ]}
          onChange={(next) => {
            setPlace(next);
            // Back to marks: the tool stops counting.
            if (next === "points" && cal.tool) save({ ...cal, tool: null });
          }}
        />
      ) : null}

      {beltMoves(job.belt) && !byTool ? (
        <label className="row small" title={t("vision.calib.belt.hint")}>
          <input
            type="checkbox"
            checked={beltMarks}
            disabled={hasBeltMarks}
            onChange={(e) => setBeltMarks(e.target.checked)}
          />
          {t("vision.calib.belt")}
        </label>
      ) : null}

      {byTool ? null : (
        <p className="vis-note lead">
          {t(onBelt ? "vision.calib.belt.intro" : method === "board" ? "vision.calib.board.marks" : "vision.calib.intro")}
        </p>
      )}

      {robots.length === 0 ? (
        <p className="vis-note">{t("vision.calib.noRobot")}</p>
      ) : (
        <div className="field">
          <label htmlFor="vis-robot">{t("vision.calib.robot")}</label>
          <select id="vis-robot" className="select" value={robot?.config.id ?? ""} onChange={(e) => setRobot(e.target.value)}>
            {robots.map((d) => (
              <option key={d.config.id} value={d.config.id}>
                {d.config.name}
              </option>
            ))}
          </select>
          {position ? (
            <span className="mono small selectable">
              {t("vision.calib.position", { x: formatCoord(position.x), y: formatCoord(position.y) })}
            </span>
          ) : null}
          {robot && !trusted ? <p className="vis-note warn">{t("vision.calib.untrusted")}</p> : null}
          {!toolPointsDown(position, robot?.state.robot?.joints != null) ? <p className="vis-note warn">{t("vision.calib.toolTilted")}</p> : null}
          {robots.length > 1 ? <p className="small muted">{t("vision.calib.perRobot")}</p> : null}
        </div>
      )}

      {byTool ? (
        <ToolCard cal={cal} frame={frame} pending={pending} setPending={setPending} position={position} save={save} />
      ) : null}

      {onBelt && !byTool && cal.points.length === 0
        ? sources.map((from) => (
            <button key={from.robot ?? ""} type="button" className="btn sm" onClick={() => copyMarks(from)}>
              {t("vision.calib.belt.copy", { robot: robots.find((d) => d.config.id === from.robot)?.config.name ?? from.robot ?? "?" })}
            </button>
          ))
        : null}

      {byTool ? null : pending ? (
        <form
          className="card vis-proposal"
          onSubmit={(e) => {
            e.preventDefault();
            add();
          }}
        >
          <strong>{t("vision.calib.pending", { u: Math.round(pending[0]), v: Math.round(pending[1]) })}</strong>
          {onBelt ? (
            frame?.belt == null ? <p className="vis-note warn">{t("vision.calib.belt.unknown")}</p> : null
          ) : (
            <div className="row">
              <span className="label">X</span>
              <NumberField value={x} onChange={setX} unit="mm" width="104px" label="X" />
              <span className="label">Y</span>
              <NumberField value={y} onChange={setY} unit="mm" width="104px" label="Y" />
            </div>
          )}
          <div className="row">
            <button
              type="submit"
              className="btn primary sm"
              disabled={onBelt ? frame?.belt == null : x === null || y === null}
            >
              {t(onBelt ? "vision.calib.belt.addMark" : "vision.calib.addPoint")}
            </button>
            {position && !onBelt ? (
              <button type="button" className="btn sm" onClick={takeRobot}>
                {t("vision.calib.useRobot")}
              </button>
            ) : null}
            <button type="button" className="btn ghost sm" onClick={() => setPending(null)}>
              {t("common.cancel")}
            </button>
          </div>
        </form>
      ) : (
        <p className="vis-note">{t("vision.calib.click")}</p>
      )}

      {cal.points.length > 0 ? (
        <ul className="vis-list">
          {cal.points.map((point, i) => {
            const error = fit?.residualsMm[i];
            return (
              <li key={i} className="vis-point">
                <span className={point.check ? "vis-badge check" : "vis-badge"} title={t("vision.calib.point", { n: i + 1 })}>
                  {i + 1}
                </span>
                {waitingMark(point) ? (
                  <>
                    <span className="small muted">{t("vision.calib.belt.waiting")}</span>
                    <button type="button" className="btn sm primary" disabled={!position} onClick={() => void touch(i)}>
                      {t("vision.calib.belt.touch")}
                    </button>
                  </>
                ) : (
                  <>
                    <CommitNumber value={round2(point.robot[0])} unit="X" width="84px" label={`X ${i + 1}`} onCommit={(v) => v !== null && edit(i, { robot: [v, point.robot[1]] })} />
                    <CommitNumber value={round2(point.robot[1])} unit="Y" width="84px" label={`Y ${i + 1}`} onCommit={(v) => v !== null && edit(i, { robot: [point.robot[0], v] })} />
                    <span className="mono small vis-error" title={t("vision.calib.error")}>
                      {error === undefined ? "" : mm(error)}
                    </span>
                  </>
                )}
                <label className="row small" title={t("vision.calib.check.hint")}>
                  <input type="checkbox" checked={point.check} onChange={(e) => edit(i, { check: e.target.checked })} />
                  {t("vision.calib.check")}
                </label>
                <button
                  type="button"
                  className="btn icon ghost"
                  title={t("vision.calib.delete")}
                  aria-label={t("vision.calib.delete")}
                  onClick={() => change(cal.points.filter((_, k) => k !== i))}
                >
                  <IconTrash size={15} aria-hidden />
                </button>
              </li>
            );
          })}
        </ul>
      ) : null}

      {touchError ? <ErrorNote error={touchError} /> : null}

      {onBelt && !byTool && touched.length > 0 ? (
        <div className="card vis-board">
          <strong>{t("vision.calib.belt.again")}</strong>
          <p className="vis-note">{t("vision.calib.belt.againHint")}</p>
          <div className="row vis-wrap">
            <select
              className="select"
              aria-label={t("vision.calib.belt.againMark")}
              value={againMark ?? ""}
              onChange={(e) => setAgainAt(Number(e.target.value))}
            >
              {touched.map(({ i }) => (
                <option key={i} value={i}>
                  {t("vision.calib.point", { n: i + 1 })}
                </option>
              ))}
            </select>
            <button
              type="button"
              className="btn sm primary"
              disabled={!position || againMark === null}
              onClick={() => againMark !== null && void touchAgain(againMark)}
            >
              {t("vision.calib.belt.touchAgain")}
            </button>
          </div>
          {cal.again ? (
            <p className="small mono">
              {t("vision.calib.belt.againDone", {
                n: cal.again.point + 1,
                mm: Math.abs(cal.again.belt - (cal.points[cal.again.point]?.beltRobot ?? cal.again.belt)).toFixed(1),
              })}
            </p>
          ) : null}
          {fit?.belt ? (
            <p className="small mono">
              {t("vision.calib.belt.way", {
                deg: ((Math.atan2(fit.belt[1], fit.belt[0]) * 180) / Math.PI).toFixed(1),
                k: Math.hypot(fit.belt[0], fit.belt[1]).toFixed(4),
              })}
            </p>
          ) : cal.again ? (
            <p className="vis-note warn">{t("vision.calib.belt.noWay")}</p>
          ) : touched.length >= 2 ? (
            <p className="vis-note warn">{t("vision.calib.belt.needAgain")}</p>
          ) : null}
        </div>
      ) : null}

      {fitPointCount(cal) === 2 && !byTool ? (
        <label className="row small">
          <input type="checkbox" checked={cal.mirrored} onChange={(e) => change(cal.points, { mirrored: e.target.checked })} />
          {t("vision.calib.mirrored")}
        </label>
      ) : null}

      {needed > 0 && !byTool ? <p className="vis-note">{t("vision.calib.need", { n: needed })}</p> : null}

      {!job.belt && !job.bin ? (
        <ArmCard
          onArm={cal.onArm ?? null}
          here={position && trusted ? [round2(position.x), round2(position.y), round2(position.z)] : null}
          set={(onArm) => change(cal.points, { onArm })}
        />
      ) : null}

      {fit && quality ? (
        <div className="card vis-fit">
          <div className="row">
            <strong>{t("vision.calib.fit")}</strong>
            <span className={`chip ${QUALITY[quality]}`}>{t(`vision.calib.quality.${quality}`)}</span>
          </div>
          <span className="small muted">{t(`vision.calib.fit.${fit.kind}`)}</span>
          <dl className="vis-facts">
            <dt>{t("vision.calib.fit.rms")}</dt>
            <dd className="mono">{mm(fit.rmsMm)}</dd>
            <dt>{t("vision.calib.fit.max")}</dt>
            <dd className="mono">{mm(fit.maxMm)}</dd>
            <dt>{t("vision.calib.fit.check")}</dt>
            <dd className="mono">{fit.checkMaxMm === null ? "—" : mm(fit.checkMaxMm)}</dd>
            <dt>{t("vision.calib.fit.scale")}</dt>
            <dd className="mono">{fit.mmPerPx.toFixed(4)} mm/px</dd>
            {fit.boardScale !== null ? (
              <>
                <dt title={t("vision.calib.fit.boardScale.hint")}>{t("vision.calib.fit.boardScale")}</dt>
                <dd className="mono">{fit.boardScale.toFixed(4)}</dd>
              </>
            ) : null}
          </dl>
          {fit.boardScale !== null && Math.abs(fit.boardScale - 1) > 0.02 ? (
            <p className="vis-note warn">{t("vision.calib.fit.boardScale.off", { pct: (Math.abs(fit.boardScale - 1) * 100).toFixed(1) })}</p>
          ) : null}
          {fit.checkMaxMm === null ? <p className="vis-note">{t("vision.calib.fit.noCheck")}</p> : null}
          {quality === "poor" ? <p className="vis-note warn">{t("vision.calib.poorHint")}</p> : null}
        </div>
      ) : null}

      {resized && cal.imageSize ? (
        <p className="vis-note">{t("vision.calib.sizeChanged", { w: cal.imageSize[0], h: cal.imageSize[1] })}</p>
      ) : null}
      <p className="vis-note">{t(robots.length > 1 ? "vision.calib.sharedPerRobot" : "vision.calib.shared")}</p>

      {cal.points.length > 0 || cal.board || cal.tool ? (
        <div className="row">
          <button
            type="button"
            className={sure ? "btn sm danger" : "btn sm ghost"}
            onBlur={() => setSure(false)}
            onClick={() => {
              if (!sure) return setSure(true);
              setSure(false);
              change([], { mirrored: false, board: null, again: null, tool: null });
            }}
          >
            {sure ? t("vision.calib.clearSure") : t(cal.board ? "vision.calib.clearAll" : "vision.calib.clear")}
          </button>
        </div>
      ) : null}
    </div>
  );
}

/**
 * A camera that rides on the robot: where the robot stood for the calibration's picture. Its
 * pictures are then taken at that height, and the parts move with the robot.
 */
function ArmCard(props: {
  onArm: [number, number, number] | null;
  /** Where the robot is now, when it knows. */
  here: [number, number, number] | null;
  set: (onArm: [number, number, number] | null) => void;
}) {
  const { onArm, here, set } = props;
  const t = useT();
  const axis = (k: 0 | 1 | 2, name: string) => (
    <label className="row small">
      <span>{name}</span>
      <CommitNumber
        value={onArm ? onArm[k] : null}
        unit="mm"
        width="96px"
        label={t("vision.calib.arm.axis", { axis: name })}
        onCommit={(v) => {
          if (!onArm || v === null) return;
          const next: [number, number, number] = [...onArm];
          next[k] = v;
          set(next);
        }}
      />
    </label>
  );
  return (
    <div className="card vis-arm">
      <label className="row small">
        <input type="checkbox" checked={onArm !== null} onChange={(e) => set(e.target.checked ? (here ?? [0, 0, 0]) : null)} />
        <strong>{t("vision.calib.arm")}</strong>
      </label>
      {onArm ? (
        <>
          <span className="small muted">{t("vision.calib.arm.where")}</span>
          <div className="row vis-wrap">
            {axis(0, "X")}
            {axis(1, "Y")}
            {axis(2, "Z")}
            <button type="button" className="btn sm" disabled={!here} onClick={() => here && set(here)}>
              {t("vision.calib.arm.here")}
            </button>
          </div>
          <p className="vis-note">{t("vision.calib.arm.hint")}</p>
        </>
      ) : null}
    </div>
  );
}

/** The chessboard: its size, finding it in the picture, what it measured. */
function BoardCard(props: {
  cal: Calibration;
  camera: CameraInfo | undefined;
  practiceBoard: boolean;
  setPracticeBoard: (on: boolean) => void;
  save: (board: Calibration["board"]) => void;
}) {
  const { cal, camera, practiceBoard, setPracticeBoard, save } = props;
  const t = useT();
  const board = cal.board;
  const [spec, setSpec] = useState<BoardSpec>(board?.spec ?? DEFAULT_BOARD);
  // The app counts the board's corners itself unless the user would rather give them.
  const [count, setCount] = useState(true);
  const [finding, setFinding] = useState(false);
  const [error, setError] = useState<ApiError | null>(null);
  const practice = camera?.kind === "simulated";

  const find = async () => {
    if (!camera) return;
    setFinding(true);
    setError(null);
    try {
      const found = await api.visionFindBoard(camera.id, count ? { ...spec, cols: 0, rows: 0 } : spec);
      // The board found says how many corners it has (counted, or told by a Delta X sheet).
      setSpec(found.spec);
      save(found);
    } catch (e) {
      setError(toApiError(e));
    } finally {
      setFinding(false);
    }
  };

  return (
    <div className="card vis-board">
      <p className="vis-note">{t("vision.calib.board.intro")}</p>
      <div className="row">
        <span className="label">{t("vision.calib.board.square")}</span>
        <CommitNumber value={spec.squareMm} unit="mm" width="96px" label={t("vision.calib.board.square")} onCommit={(v) => v !== null && setSpec({ ...spec, squareMm: v })} />
      </div>
      <label className="row small">
        <input type="checkbox" checked={count} onChange={(e) => setCount(e.target.checked)} />
        {t("vision.calib.board.count")}
      </label>
      {count ? null : (
        <div className="row vis-wrap">
          <span className="label">{t("vision.calib.board.corners")}</span>
          <CommitNumber value={spec.cols} width="64px" label={t("vision.calib.board.cols")} onCommit={(v) => v !== null && setSpec({ ...spec, cols: Math.round(v) })} />
          <span aria-hidden>×</span>
          <CommitNumber value={spec.rows} width="64px" label={t("vision.calib.board.rows")} onCommit={(v) => v !== null && setSpec({ ...spec, rows: Math.round(v) })} />
        </div>
      )}
      <p className="small muted">{t(count ? "vision.calib.board.countHint" : "vision.calib.board.cornersHint")}</p>
      {practice ? (
        <label className="row small">
          <input type="checkbox" checked={practiceBoard} onChange={(e) => setPracticeBoard(e.target.checked)} />
          {t("vision.calib.board.practice")}
        </label>
      ) : null}
      <div className="row">
        <button type="button" className="btn primary sm" disabled={!camera || finding} onClick={() => void find()}>
          {finding ? t("vision.calib.board.finding") : t(board ? "vision.calib.board.again" : "vision.calib.board.find")}
        </button>
        {board ? (
          <button type="button" className="btn ghost sm" onClick={() => save(null)}>
            {t("vision.calib.board.remove")}
          </button>
        ) : null}
      </div>
      {error ? (
        error.code === "notFound" ? (
          <div className="vis-note warn" role="alert">
            <strong>{t("vision.calib.board.notFound")}</strong>
            <span className="small selectable"> {error.message}</span>
          </div>
        ) : (
          <ErrorNote error={error} />
        )
      ) : null}
      {board ? (
        <>
          <dl className="vis-facts">
            <dt>{t("vision.calib.board.found")}</dt>
            <dd className="mono">
              {board.spec.cols} × {board.spec.rows} · {board.spec.squareMm} mm
              {board.markers ? ` · ${t("vision.calib.board.sheet", { n: board.markers })}` : ""}
            </dd>
            <dt>{t("vision.calib.board.rms")}</dt>
            <dd className="mono">{mm(board.rmsMm)}</dd>
            <dt title={t("vision.calib.board.lens.hint")}>{t("vision.calib.board.lens")}</dt>
            <dd className="mono">
              k1 {board.lens[0].toFixed(4)} · k2 {board.lens[1].toFixed(4)}
            </dd>
            <dt>{t("vision.calib.board.coverage")}</dt>
            <dd className="mono">{Math.round(board.coverage * 100)}%</dd>
            <dt>{t("vision.calib.fit.scale")}</dt>
            <dd className="mono">{board.mmPerPx.toFixed(4)} mm/px</dd>
          </dl>
          {board.coverage < 0.35 ? <p className="vis-note warn">{t("vision.calib.board.small")}</p> : null}
          {board.rmsMm > 0.3 ? <p className="vis-note warn">{t("vision.calib.board.rough")}</p> : null}
        </>
      ) : null}
    </div>
  );
}
