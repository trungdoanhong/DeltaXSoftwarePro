// Step 4 — Output: the list a program reads, its order and length, and a test that shows
// exactly what a program would get. OWNER: ui-vision.
import { useEffect, useState } from "react";
import { api } from "../../api";
import { toApiError } from "../../api/errors";
import type { ApiError, Belt, BeltMeasurement, Detection, PickOrder, VisionJob } from "../../api/types";
import { ErrorNote } from "../../components/ErrorNote";
import { formatCoord } from "../../components/format";
import { useT } from "../../i18n";
import { useDevices } from "../../store/app";
import { CommitNumber, CommitText } from "./fields";
import { beltMoves, LIST_NAME } from "./model";

const ORDERS: PickOrder[] = ["nearestRobot", "byX", "byY", "largest"];
/** A new belt: the user gives its speed. */
const STILL_BELT: Belt = { velocity: [0, 0], encoder: null, encoderScale: 1 };

interface Props {
  job: VisionJob;
  /** Changes when the job or its calibration was saved: an old test says nothing then. */
  revision: number;
  /** The belt's way the calibration measured (robot coordinates), when it did. */
  beltWay?: [number, number] | null;
  saveJob: (job: VisionJob) => void;
}

export function OutputStep({ job, revision, saveJob, beltWay = null }: Props) {
  const t = useT();
  const output = job.output;
  const [busy, setBusy] = useState(false);
  const [result, setResult] = useState<Detection | null>(null);
  const [error, setError] = useState<ApiError | null>(null);
  // Devices that report an encoder position: an X Encoder, or an X Conveyor's own input.
  const devices = useDevices();
  const encoders = devices.filter((d) => d.state.encoder || d.config.kind === "encoder");
  // Conveyors the app runs: without an encoder, the belt is followed from the speeds it gives.
  const conveyors = devices.filter((d) => d.config.kind === "conveyor");
  const saveBelt = (belt: Belt) => saveJob({ ...job, belt });
  // The calibration gives the direction: only the speed is typed.
  const wayLength = beltWay ? Math.hypot(beltWay[0], beltWay[1]) : 0;
  const way = beltWay && wayLength > 1e-9 ? ([beltWay[0] / wayLength, beltWay[1] / wayLength] as const) : null;

  useEffect(() => {
    setResult(null);
    setError(null);
  }, [job.id, revision]);

  const test = async () => {
    setBusy(true);
    try {
      setResult(await api.visionDetect(job.id));
      setError(null);
    } catch (e) {
      setResult(null);
      setError(toApiError(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="vis-step">
      <div className="field">
        <label>{t("vision.output.list")}</label>
        <CommitText
          className="input mono"
          value={output.list}
          label={t("vision.output.list")}
          valid={(text) => LIST_NAME.test(text)}
          onCommit={(list) => saveJob({ ...job, output: { ...output, list } })}
        />
        <span className="small faint">{t("vision.output.list.hint", { list: output.list })}</span>
      </div>
      <div className="field">
        <label className="row">
          <input
            type="checkbox"
            checked={job.belt !== null}
            onChange={(e) =>
              saveJob(
                e.target.checked
                  ? { ...job, belt: job.belt ?? STILL_BELT, output: { ...output, order: "firstToLeave" } }
                  : { ...job, belt: null, output: { ...output, order: output.order === "firstToLeave" ? "nearestRobot" : output.order } },
              )
            }
          />
          {t("vision.output.belt")}
        </label>
        {job.belt ? (
          <>
            {way ? (
              <div className="row vis-wrap">
                <span className="row small">
                  <span>{t("vision.output.belt.speedOnly")}</span>
                  <CommitNumber
                    value={round2(Math.hypot(job.belt.velocity[0], job.belt.velocity[1]))}
                    min={0}
                    max={2000}
                    unit="mm/s"
                    width="120px"
                    label={t("vision.output.belt.speedOnly")}
                    onCommit={(v) => saveBelt({ ...job.belt!, velocity: [round2((v ?? 0) * way[0]), round2((v ?? 0) * way[1])] })}
                  />
                </span>
                <span className="small muted">
                  {t("vision.output.belt.fromCalib", { deg: ((Math.atan2(way[1], way[0]) * 180) / Math.PI).toFixed(1) })}
                </span>
              </div>
            ) : (
            <div className="row vis-wrap">
              {(["X", "Y"] as const).map((axis, i) => (
                <span key={axis} className="row small">
                  <span className="mono">{axis}</span>
                  <CommitNumber
                    value={job.belt!.velocity[i]}
                    min={-2000}
                    max={2000}
                    unit="mm/s"
                    width="120px"
                    label={t("vision.output.belt.speed", { axis })}
                    onCommit={(v) => {
                      const velocity: [number, number] = [...job.belt!.velocity];
                      velocity[i] = v ?? 0;
                      saveBelt({ ...job.belt!, velocity });
                    }}
                  />
                </span>
              ))}
            </div>
            )}
            <p className={beltMoves(job.belt) ? "vis-note" : "vis-note warn"}>
              {beltMoves(job.belt) ? t("vision.output.belt.hint") : t("vision.output.belt.still")}
            </p>
            <MeasureBelt job={job} way={way} onUse={(velocity) => saveBelt({ ...job.belt!, velocity })} />
            <div className="row vis-wrap">
              <label className="small" htmlFor="vis-encoder">
                {t("vision.output.encoder")}
              </label>
              <select
                id="vis-encoder"
                className="select"
                value={job.belt.encoder ? `enc:${job.belt.encoder}` : job.belt.conveyor ? `conv:${job.belt.conveyor}` : ""}
                onChange={(e) => {
                  const [kind, id] = [e.target.value.split(":")[0], e.target.value.slice(e.target.value.indexOf(":") + 1)];
                  saveBelt({
                    ...job.belt!,
                    encoder: kind === "enc" ? id : null,
                    conveyor: kind === "conv" ? id : null,
                  });
                }}
              >
                <option value="">{t("vision.output.encoder.none")}</option>
                {encoders.map((d) => (
                  <option key={`enc:${d.config.id}`} value={`enc:${d.config.id}`}>
                    {d.config.name}
                  </option>
                ))}
                {job.belt.encoder && !encoders.some((d) => d.config.id === job.belt!.encoder) ? (
                  <option value={`enc:${job.belt.encoder}`}>{job.belt.encoder}</option>
                ) : null}
                {conveyors.map((d) => (
                  <option key={`conv:${d.config.id}`} value={`conv:${d.config.id}`}>
                    {t("vision.output.encoder.conveyor", { name: d.config.name })}
                  </option>
                ))}
                {job.belt.conveyor && !conveyors.some((d) => d.config.id === job.belt!.conveyor) ? (
                  <option value={`conv:${job.belt.conveyor}`}>{t("vision.output.encoder.conveyor", { name: job.belt.conveyor })}</option>
                ) : null}
              </select>
              {job.belt.encoder || job.belt.conveyor ? (
                <span className="row small">
                  <span>{t("vision.output.encoder.scale")}</span>
                  <CommitNumber
                    value={job.belt.encoderScale}
                    min={-1000}
                    max={1000}
                    unit={t("vision.output.encoder.scale.unit")}
                    width="120px"
                    label={t("vision.output.encoder.scale")}
                    onCommit={(v) => saveBelt({ ...job.belt!, encoderScale: v === null || v === 0 ? 1 : v })}
                  />
                </span>
              ) : null}
            </div>
            <p className="vis-note">
              {job.belt.encoder
                ? t("vision.output.encoder.hint")
                : job.belt.conveyor
                  ? t("vision.output.encoder.conveyorHint")
                  : t("vision.output.encoder.noneHint")}
            </p>
            <div className="row vis-wrap">
              <span className="row small" title={t("vision.output.belt.delayHint")}>
                <span>{t("vision.output.belt.delay")}</span>
                <CommitNumber
                  value={job.belt.pictureDelayMs ?? 0}
                  min={0}
                  max={2000}
                  unit="ms"
                  width="104px"
                  label={t("vision.output.belt.delay")}
                  onCommit={(v) => saveBelt({ ...job.belt!, pictureDelayMs: Math.max(0, v ?? 0) })}
                />
              </span>
            </div>
            <p className="small muted">{t("vision.output.belt.delayHint")}</p>
          </>
        ) : null}
      </div>
      <div className="field">
        <label htmlFor="vis-order">{t("vision.output.order")}</label>
        <select
          id="vis-order"
          className="select"
          value={output.order}
          onChange={(e) => saveJob({ ...job, output: { ...output, order: e.target.value as PickOrder } })}
        >
          {(job.belt ? [...ORDERS, "firstToLeave" as const] : ORDERS).map((order) => (
            <option key={order} value={order}>
              {t(`vision.output.order.${order}`)}
            </option>
          ))}
        </select>
      </div>
      <div className="field">
        <label>{t("vision.output.max")}</label>
        <CommitNumber
          value={output.maxParts}
          optional
          min={1}
          max={999}
          unit={t("vision.output.max.unit")}
          placeholder={t("vision.output.max.all")}
          width="128px"
          label={t("vision.output.max")}
          onCommit={(v) => saveJob({ ...job, output: { ...output, maxParts: v === null ? null : Math.round(v) } })}
        />
      </div>

      <div className="row">
        <button type="button" className="btn sm" disabled={busy} onClick={() => void test()}>
          {t("vision.output.test")}
        </button>
      </div>
      {error ? <ErrorNote error={error} /> : null}
      {result ? (
        <>
          <span className="small muted">{t("vision.output.result", { n: result.parts.length, unclear: result.unclear })}</span>
          {result.parts.length === 0 ? (
            <p className="vis-note">{t("vision.output.empty")}</p>
          ) : (
            <div className="vis-table-wrap">
              <table className="vis-table selectable">
                <thead>
                  <tr>
                    <th>#</th>
                    <th>{t("vision.output.col.type")}</th>
                    <th>X</th>
                    <th>Y</th>
                    <th>{t("vision.output.col.angle")}</th>
                    <th>{t("vision.output.col.size")}</th>
                  </tr>
                </thead>
                <tbody>
                  {result.parts.map((part, i) => (
                    <tr key={i}>
                      <td>{i}</td>
                      <td className="vis-table-name">{part.name}</td>
                      <td>{part.x === null ? "—" : formatCoord(part.x)}</td>
                      <td>{part.y === null ? "—" : formatCoord(part.y)}</td>
                      <td>{part.angleRobot === null ? "—" : `${part.angleRobot.toFixed(1)}°`}</td>
                      <td>
                        {part.widthMm === null || part.lengthMm === null ? "—" : `${part.widthMm.toFixed(1)} × ${part.lengthMm.toFixed(1)}`}
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}
        </>
      ) : null}
    </div>
  );
}

/** How long the camera watches the belt, s. */
const MEASURE_S = 3;
const round2 = (v: number) => Math.round(v * 100) / 100;

/** Measure the belt velocity with the camera, then take it with one click. With the belt's
 * way from the calibration only the speed along it is taken: the calibration knows the way
 * better than a few seconds of pictures. */
function MeasureBelt({
  job,
  way,
  onUse,
}: {
  job: VisionJob;
  way: readonly [number, number] | null;
  onUse: (velocity: [number, number]) => void;
}) {
  const t = useT();
  const [busy, setBusy] = useState(false);
  const [measured, setMeasured] = useState<BeltMeasurement | null>(null);
  const [error, setError] = useState<ApiError | null>(null);
  useEffect(() => {
    setMeasured(null);
    setError(null);
  }, [job.id]);

  const measure = async () => {
    setBusy(true);
    setError(null);
    try {
      setMeasured(await api.visionMeasureBelt(job.id, MEASURE_S));
    } catch (e) {
      setMeasured(null);
      setError(toApiError(e));
    } finally {
      setBusy(false);
    }
  };

  const still = measured !== null && measured.speed < 0.5;
  const uneven = measured !== null && !still && measured.spread > Math.max(0.3, measured.speed * 0.02);
  const along = measured && way ? measured.velocity[0] * way[0] + measured.velocity[1] * way[1] : null;
  const velocity: [number, number] | null = measured
    ? along !== null && way
      ? [round2(along * way[0]), round2(along * way[1])]
      : [round2(measured.velocity[0]), round2(measured.velocity[1])]
    : null;
  const same = velocity !== null && job.belt !== null && velocity[0] === job.belt.velocity[0] && velocity[1] === job.belt.velocity[1];

  return (
    <div className="card vis-measure">
      <div className="row vis-wrap">
        <button type="button" className="btn sm" disabled={busy} onClick={() => void measure()}>
          {busy ? t("vision.output.measure.busy", { s: MEASURE_S }) : t("vision.output.measure", { s: MEASURE_S })}
        </button>
        {velocity && !still ? (
          <button type="button" className="btn primary sm" disabled={same} onClick={() => onUse(velocity)}>
            {same ? t("vision.output.measure.used") : t("vision.output.measure.use")}
          </button>
        ) : null}
      </div>
      {!measured && !error ? <span className="small muted">{t("vision.output.measure.hint")}</span> : null}
      {error ? <ErrorNote error={error} /> : null}
      {measured && velocity ? (
        <>
          <span className="mono small selectable">
            {t("vision.output.measure.result", {
              x: velocity[0].toFixed(2),
              y: velocity[1].toFixed(2),
              speed: (along !== null ? Math.abs(along) : measured.speed).toFixed(2),
            })}
          </span>
          <span className="small muted">
            {t("vision.output.measure.facts", {
              n: measured.tracks,
              spread: measured.spread.toFixed(2),
              pictures: measured.pictures,
              s: measured.seconds.toFixed(1),
            })}
          </span>
          {still ? <p className="vis-note warn">{t("vision.output.measure.still")}</p> : null}
          {uneven ? <p className="vis-note warn">{t("vision.output.measure.uneven")}</p> : null}
        </>
      ) : null}
    </div>
  );
}
