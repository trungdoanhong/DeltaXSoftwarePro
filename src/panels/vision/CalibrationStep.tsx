// Step 3 — Calibration: pairs of "this pixel is this robot position". The user moves the
// robot themselves (jog, or by hand); this step only reads where it is. The calibration
// belongs to the camera and is kept in pixels of the raw picture. With a printed
// chessboard, one picture maps the camera onto the table (tilt and lens included) and two
// marks are enough to place the table in robot coordinates. OWNER: ui-vision.
import { IconTrash } from "@tabler/icons-react";
import { useEffect, useState } from "react";
import { api } from "../../api";
import { toApiError } from "../../api/errors";
import type { ApiError, BoardSpec, Calibration, CalibrationPoint, CameraInfo, VisionFrame } from "../../api/types";
import { ErrorNote } from "../../components/ErrorNote";
import { Segmented } from "../../components/Segmented";
import { formatCoord } from "../../components/format";
import { NumberField } from "../../components/NumberField";
import { useT } from "../../i18n";
import { useDevices } from "../../store/app";
import { useUi } from "../../store/ui";
import { CommitNumber } from "./fields";
import { emptyCalibration, fitPointCount, fitQuality, pointsNeeded } from "./model";

interface Props {
  calibration: Calibration | undefined;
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
  const { calibration, camera, practiceBoard, setPracticeBoard, frame, pending, setPending, save } = props;
  const t = useT();
  const cal = calibration ?? emptyCalibration();
  const [method, setMethod] = useState<"points" | "board">(cal.board ? "board" : "points");
  useEffect(() => {
    if (cal.board) setMethod("board");
  }, [cal.board]);
  const active = useUi((s) => s.activeDevice);
  const robots = useDevices().filter((d) => d.config.kind === "robot" && d.connection === "connected");
  const [picked, setPicked] = useState<string | null>(null);
  const robot =
    robots.find((d) => d.config.id === picked) ??
    robots.find((d) => d.config.id === cal.robot) ??
    robots.find((d) => d.config.id === active) ??
    robots[0];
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
    if (!pending || !frame || x === null || y === null) return;
    // Points live in pixels of the picture the first point was taken on.
    const k = cal.imageSize ? cal.imageSize[0] / frame.width : 1;
    const point: CalibrationPoint = { image: [pending[0] * k, pending[1] * k], robot: [x, y], check: false };
    change([...cal.points, point], {
      robot: robot?.config.id ?? cal.robot,
      imageSize: cal.imageSize ?? [frame.width, frame.height],
    });
    setPending(null);
  };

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
          // Back to points alone: the board stops counting (find it again to bring it back).
          if (next === "points" && cal.board) save({ ...cal, board: null });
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

      <p className="vis-note lead">{t(method === "board" ? "vision.calib.board.marks" : "vision.calib.intro")}</p>

      {robots.length === 0 ? (
        <p className="vis-note">{t("vision.calib.noRobot")}</p>
      ) : (
        <div className="field">
          <label htmlFor="vis-robot">{t("vision.calib.robot")}</label>
          <select id="vis-robot" className="select" value={robot?.config.id ?? ""} onChange={(e) => setPicked(e.target.value)}>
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
        </div>
      )}

      {pending ? (
        <form
          className="card vis-proposal"
          onSubmit={(e) => {
            e.preventDefault();
            add();
          }}
        >
          <strong>{t("vision.calib.pending", { u: Math.round(pending[0]), v: Math.round(pending[1]) })}</strong>
          <div className="row">
            <span className="label">X</span>
            <NumberField value={x} onChange={setX} unit="mm" width="104px" label="X" />
            <span className="label">Y</span>
            <NumberField value={y} onChange={setY} unit="mm" width="104px" label="Y" />
          </div>
          <div className="row">
            <button type="submit" className="btn primary sm" disabled={x === null || y === null}>
              {t("vision.calib.addPoint")}
            </button>
            {position ? (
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
                <CommitNumber value={round2(point.robot[0])} unit="X" width="84px" label={`X ${i + 1}`} onCommit={(v) => v !== null && edit(i, { robot: [v, point.robot[1]] })} />
                <CommitNumber value={round2(point.robot[1])} unit="Y" width="84px" label={`Y ${i + 1}`} onCommit={(v) => v !== null && edit(i, { robot: [point.robot[0], v] })} />
                <span className="mono small vis-error" title={t("vision.calib.error")}>
                  {error === undefined ? "" : mm(error)}
                </span>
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

      {fitPointCount(cal) === 2 ? (
        <label className="row small">
          <input type="checkbox" checked={cal.mirrored} onChange={(e) => change(cal.points, { mirrored: e.target.checked })} />
          {t("vision.calib.mirrored")}
        </label>
      ) : null}

      {needed > 0 ? <p className="vis-note">{t("vision.calib.need", { n: needed })}</p> : null}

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
      <p className="vis-note">{t("vision.calib.shared")}</p>

      {cal.points.length > 0 || cal.board ? (
        <div className="row">
          <button
            type="button"
            className={sure ? "btn sm danger" : "btn sm ghost"}
            onBlur={() => setSure(false)}
            onClick={() => {
              if (!sure) return setSure(true);
              setSure(false);
              change([], { mirrored: false, board: null });
            }}
          >
            {sure ? t("vision.calib.clearSure") : t(cal.board ? "vision.calib.clearAll" : "vision.calib.clear")}
          </button>
        </div>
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
  const [finding, setFinding] = useState(false);
  const [error, setError] = useState<ApiError | null>(null);
  const practice = camera?.kind === "simulated";

  const find = async () => {
    if (!camera) return;
    setFinding(true);
    setError(null);
    try {
      const found = await api.visionFindBoard(camera.id, spec);
      // A Delta X sheet tells its own size.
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
      <div className="row vis-wrap">
        <span className="label">{t("vision.calib.board.corners")}</span>
        <CommitNumber value={spec.cols} width="64px" label={t("vision.calib.board.cols")} onCommit={(v) => v !== null && setSpec({ ...spec, cols: Math.round(v) })} />
        <span aria-hidden>×</span>
        <CommitNumber value={spec.rows} width="64px" label={t("vision.calib.board.rows")} onCommit={(v) => v !== null && setSpec({ ...spec, rows: Math.round(v) })} />
      </div>
      <div className="row">
        <span className="label">{t("vision.calib.board.square")}</span>
        <CommitNumber value={spec.squareMm} unit="mm" width="96px" label={t("vision.calib.board.square")} onCommit={(v) => v !== null && setSpec({ ...spec, squareMm: v })} />
      </div>
      <p className="small muted">{t("vision.calib.board.cornersHint")}</p>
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
