// A bin job: the parts lie in a bin, seen by a depth camera. Step Parts gives the bin, the
// tool and the size of a part's top (nothing to teach: the parts on top of the pile are found
// by the size of their top); step Calibration places the depth camera on the robot from points
// touched with the tool. OWNER: ui-vision.
import { IconTrash } from "@tabler/icons-react";
import { useEffect, useState } from "react";
import { cameraOf } from "../../api/cameras";
import { api } from "../../api";
import { toApiError } from "../../api/errors";
import type { ApiError, BinPick, DepthLens, DepthPoint, DeviceInfo, VisionFrame, VisionJob, VisionPart } from "../../api/types";
import { ErrorNote } from "../../components/ErrorNote";
import { formatCoord } from "../../components/format";
import { CommitNumber, NumberField } from "../../components/NumberField";
import { useT } from "../../i18n";
import { CommitText } from "./fields";
import { topPart } from "./model";

const round2 = (value: number) => Math.round(value * 100) / 100;

interface SectionProps {
  job: VisionJob;
  bin: BinPick;
  saveJob: (job: VisionJob) => void;
  /** Parts on top of the pile in the last picture, by part id. */
  counts: Map<number, number>;
}

/** Step Parts of a bin job: the bin, the tool, the size of a part's top. */
export function BinSection({ job, bin, saveJob, counts }: SectionProps) {
  const t = useT();
  const setBin = (patch: Partial<BinPick>) => saveJob({ ...job, bin: { ...bin, ...patch } });
  const setPart = (id: number, patch: Partial<VisionPart>) =>
    saveJob({ ...job, parts: job.parts.map((p) => (p.id === id ? { ...p, ...patch } : p)) });
  const num = (key: keyof BinPick, label: string, min?: number) => (
    <label className="vis-bin-field">
      <span className="small">{label}</span>
      <CommitNumber
        value={bin[key] as number}
        min={min}
        unit={key === "angle" ? "°" : "mm"}
        width="100px"
        label={label}
        onCommit={(v) => v !== null && setBin({ [key]: v } as Partial<BinPick>)}
      />
    </label>
  );
  const file = cameraOf(job.camera ?? "").kind === "file";
  const lens: DepthLens = bin.lens ?? { fx: 580, fy: 580, cx: 320, cy: 240, mmPerUnit: 1 };
  const setLens = (patch: Partial<DepthLens>) => setBin({ lens: { ...lens, ...patch } });
  const nextId = Math.max(0, ...job.parts.map((p) => p.id)) + 1;
  return (
    <div className="vis-step">
      <p className="vis-note">{t("vision.bin.intro")}</p>

      <div className="field">
        <span className="label">{t("vision.bin.box")}</span>
        <div className="vis-bin-grid">
          {num("x", "X")}
          {num("y", "Y")}
          {num("width", t("vision.bin.width"), 1)}
          {num("length", t("vision.bin.length"), 1)}
          {num("angle", t("vision.bin.angle"))}
          {num("floorZ", t("vision.bin.floor"))}
          {num("topZ", t("vision.bin.top"))}
        </div>
        <p className="vis-note">{t("vision.bin.box.hint")}</p>
      </div>

      <div className="field">
        <span className="label">{t("vision.bin.tool")}</span>
        <div className="vis-bin-grid">
          {num("toolRadius", t("vision.bin.toolRadius"), 0)}
          {num("clearance", t("vision.bin.clearance"), 0)}
          {num("step", t("vision.bin.step"), 0.5)}
          <label className="vis-bin-field">
            <span className="small">{t("vision.bin.maxTilt")}</span>
            <CommitNumber
              value={bin.maxTilt ?? null}
              optional
              min={0}
              max={89}
              unit="°"
              width="100px"
              label={t("vision.bin.maxTilt")}
              onCommit={(maxTilt) => setBin({ maxTilt })}
            />
          </label>
        </div>
        <p className="vis-note">{t("vision.bin.tool.hint")}</p>
      </div>

      {file ? (
        <div className="field">
          <span className="label">{t("vision.bin.lens")}</span>
          <div className="vis-bin-grid">
            {(["fx", "fy", "cx", "cy"] as const).map((key) => (
              <label key={key} className="vis-bin-field">
                <span className="small">{key}</span>
                <CommitNumber value={bin.lens?.[key] ?? null} unit="px" width="100px" label={key} onCommit={(v) => v !== null && setLens({ [key]: v })} />
              </label>
            ))}
            <label className="vis-bin-field">
              <span className="small">{t("vision.bin.unit")}</span>
              <CommitNumber
                value={bin.lens?.mmPerUnit ?? null}
                min={0.0001}
                unit="mm"
                width="100px"
                label={t("vision.bin.unit")}
                onCommit={(v) => v !== null && setLens({ mmPerUnit: v })}
              />
            </label>
          </div>
          <p className="vis-note">{t("vision.bin.lens.hint")}</p>
        </div>
      ) : null}

      <div className="field">
        <span className="label">{t("vision.bin.parts")}</span>
        {job.parts.map((part) => (
          <div key={part.id} className="card vis-bin-part">
            <div className="row">
              <span className="vis-swatch" style={{ background: part.color }} aria-hidden />
              <CommitText
                className="input grow"
                value={part.name}
                label={t("vision.parts.name")}
                onCommit={(name) => setPart(part.id, { name })}
              />
              <span className="chip">{t("vision.bin.onTop", { n: counts.get(part.id) ?? 0 })}</span>
              <button
                type="button"
                className="btn icon ghost"
                title={t("vision.bin.removePart")}
                aria-label={t("vision.bin.removePart")}
                onClick={() => saveJob({ ...job, parts: job.parts.filter((p) => p.id !== part.id) })}
              >
                <IconTrash size={15} aria-hidden />
              </button>
            </div>
            <div className="vis-bin-grid">
              <label className="vis-bin-field">
                <span className="small">{t("vision.bin.partWidth")}</span>
                <CommitNumber
                  value={part.sizeMm?.[0] ?? null}
                  min={1}
                  unit="mm"
                  width="100px"
                  label={t("vision.bin.partWidth")}
                  onCommit={(v) => v !== null && setPart(part.id, { sizeMm: [v, part.sizeMm?.[1] ?? v] })}
                />
              </label>
              <label className="vis-bin-field">
                <span className="small">{t("vision.bin.partLength")}</span>
                <CommitNumber
                  value={part.sizeMm?.[1] ?? null}
                  min={1}
                  unit="mm"
                  width="100px"
                  label={t("vision.bin.partLength")}
                  onCommit={(v) => v !== null && setPart(part.id, { sizeMm: [part.sizeMm?.[0] ?? v, v] })}
                />
              </label>
              <label className="vis-bin-field">
                <span className="small">{t("vision.bin.tolerance")}</span>
                <CommitNumber
                  value={Math.round(part.tolerance * 100)}
                  min={2}
                  max={95}
                  unit="%"
                  width="100px"
                  label={t("vision.bin.tolerance")}
                  onCommit={(v) => v !== null && setPart(part.id, { tolerance: v / 100 })}
                />
              </label>
            </div>
          </div>
        ))}
        <div className="row">
          <button
            type="button"
            className="btn sm"
            onClick={() => saveJob({ ...job, parts: [...job.parts, topPart(nextId, t("vision.bin.newPart", { n: nextId }), "#f59e0b")] })}
          >
            {t("vision.bin.addPart")}
          </button>
        </div>
        <p className="vis-note">{t("vision.bin.parts.hint")}</p>
      </div>
    </div>
  );
}

interface CalibrationProps {
  job: VisionJob;
  bin: BinPick;
  saveJob: (job: VisionJob) => void;
  robots: DeviceInfo[];
  robot: DeviceInfo | undefined;
  setRobot: (id: string) => void;
  frame: VisionFrame | null;
  /** The spot clicked on the picture, frame pixels. */
  pending: [number, number] | null;
  setPending: (point: [number, number] | null) => void;
}

/** Step Calibration of a bin job: points seen by the depth camera and touched with the tool. */
export function BinCalibration({ job, bin, saveJob, robots, robot, setRobot, frame, pending, setPending }: CalibrationProps) {
  const t = useT();
  const position = robot?.state.robot?.position ?? null;
  const [seen, setSeen] = useState<[number, number, number] | null>(null);
  const [error, setError] = useState<ApiError | null>(null);
  const [x, setX] = useState<number | null>(null);
  const [y, setY] = useState<number | null>(null);
  const [z, setZ] = useState<number | null>(null);
  const takeRobot = () => {
    setX(position ? round2(position.x) : null);
    setY(position ? round2(position.y) : null);
    setZ(position ? round2(position.z) : null);
  };
  // A spot clicked: where the camera sees it, and the robot's position to start with.
  useEffect(() => {
    setSeen(null);
    if (!pending) return;
    setError(null);
    takeRobot();
    let live = true;
    api
      .visionDepthPoint(job.id, pending)
      .then((point) => live && setSeen(point))
      .catch((e) => {
        if (!live) return;
        setError(toApiError(e));
        setPending(null);
      });
    return () => {
      live = false;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [pending?.[0], pending?.[1], job.id]);

  const add = () => {
    if (!pending || !seen || x === null || y === null || z === null) return;
    const point: DepthPoint = { pixel: pending, camera: seen, robot: [x, y, z] };
    saveJob({ ...job, bin: { ...bin, points: [...bin.points, point] } });
    setPending(null);
  };
  const remove = (index: number) => saveJob({ ...job, bin: { ...bin, points: bin.points.filter((_, i) => i !== index) } });
  const rms = bin.fit?.rmsMm ?? null;

  return (
    <div className="vis-step">
      <p className="vis-note">{t("vision.bin.calib.intro")}</p>
      {robots.length ? (
        <div className="field">
          <label htmlFor="vis-bin-robot">{t("vision.calib.robot")}</label>
          <select id="vis-bin-robot" className="select" value={robot?.config.id ?? ""} onChange={(e) => setRobot(e.target.value)}>
            {robots.map((d) => (
              <option key={d.config.id} value={d.config.id}>
                {d.config.name}
              </option>
            ))}
          </select>
          {position ? (
            <span className="mono small selectable">
              {formatCoord(position.x)}, {formatCoord(position.y)}, {formatCoord(position.z)}
            </span>
          ) : null}
        </div>
      ) : null}

      {pending ? (
        <form
          className="card vis-proposal"
          onSubmit={(e) => {
            e.preventDefault();
            add();
          }}
        >
          <strong>{t("vision.calib.pending", { u: Math.round(pending[0]), v: Math.round(pending[1]) })}</strong>
          <span className="mono small">
            {seen ? t("vision.bin.calib.seen", { x: seen[0].toFixed(1), y: seen[1].toFixed(1), z: seen[2].toFixed(1) }) : "…"}
          </span>
          <div className="row vis-wrap">
            <span className="label">X</span>
            <NumberField value={x} onChange={setX} unit="mm" width="96px" label="X" />
            <span className="label">Y</span>
            <NumberField value={y} onChange={setY} unit="mm" width="96px" label="Y" />
            <span className="label">Z</span>
            <NumberField value={z} onChange={setZ} unit="mm" width="96px" label="Z" />
          </div>
          <div className="row">
            <button type="submit" className="btn primary sm" disabled={!seen || x === null || y === null || z === null}>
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
        <p className="vis-note">{frame ? t("vision.bin.calib.click") : t("vision.picture.none")}</p>
      )}

      {error ? <ErrorNote error={error} /> : null}

      {bin.points.length ? (
        <ul className="vis-list">
          {bin.points.map((p, i) => (
            <li key={i} className="row">
              <span className="mono small grow">
                {i + 1}. ({Math.round(p.pixel[0])}, {Math.round(p.pixel[1])}) → {formatCoord(p.robot[0])}, {formatCoord(p.robot[1])}, {formatCoord(p.robot[2])}
              </span>
              <button type="button" className="btn icon ghost" title={t("vision.calib.delete")} aria-label={t("vision.calib.delete")} onClick={() => remove(i)}>
                <IconTrash size={15} aria-hidden />
              </button>
            </li>
          ))}
        </ul>
      ) : null}

      {rms !== null ? (
        <p className={rms > 2 ? "vis-note warn" : "vis-note"}>{t(rms > 2 ? "vision.bin.calib.poor" : "vision.bin.calib.fit", { mm: rms.toFixed(2) })}</p>
      ) : (
        <p className="vis-note">{t("vision.bin.calib.need", { n: Math.max(0, 3 - bin.points.length) })}</p>
      )}
    </div>
  );
}
