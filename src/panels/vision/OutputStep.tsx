// Step 4 — Output: the list a program reads, its order and length, and a test that shows
// exactly what a program would get. OWNER: ui-vision.
import { useEffect, useRef, useState } from "react";
import { api } from "../../api";
import { toApiError } from "../../api/errors";
import type { ApiError, Belt, BeltSensor, Detection, FoundPart, PickOrder, PictureTrigger, VisionJob } from "../../api/types";
import { ErrorNote } from "../../components/ErrorNote";
import { formatCoord, errorText } from "../../components/format";
import { useT } from "../../i18n";
import { knownSignals } from "../../features/line/signals";
import { taskReporter } from "../../workspace/tasks";
import { useApp, useDevices } from "../../store/app";
import { drawnWith, END_LIMIT, SHIFT_LIMIT, SHORTEST } from "../../features/cellmap/beltDrawing";
import { hasChecks } from "./checks";
import { CommitNumber } from "../../components/NumberField";
import { CommitText } from "./fields";
import { addRound, averageVelocity, type MeasureTotal, NO_TOTAL, roundRange, STILL_MM_S, uneven } from "./beltMeasure";
import { beltMoves, hasTriggerLine, LIST_NAME, otherBelt } from "./model";

const ORDERS: PickOrder[] = ["nearestRobot", "byX", "byY", "largest"];
/** A new belt: the user gives its speed. */
const STILL_BELT: Belt = { velocity: [0, 0], encoder: null, encoderScale: 1 };

interface Props {
  job: VisionJob;
  /** Every job of the project: another one may watch the same belt. */
  jobs?: VisionJob[];
  /** Changes when the job or its calibration was saved: an old test says nothing then. */
  revision: string;
  /** The belt's way the calibration measured (robot coordinates), when it did. */
  beltWay?: [number, number] | null;
  saveJob: (job: VisionJob) => void;
  /** The parts just listed, to number them on the picture; null when the list is gone. */
  onListed: (parts: FoundPart[] | null) => void;
}

export function OutputStep({ job, jobs = [], revision, saveJob, beltWay = null, onListed }: Props) {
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
  const other = otherBelt(job, jobs);
  const rides = (belt: Belt) => {
    const id = belt.encoder || belt.conveyor;
    if (id) return devices.find((d) => d.config.id === id)?.config.name ?? id;
    return `${round2(Math.hypot(belt.velocity[0], belt.velocity[1]))} mm/s`;
  };
  const saveBelt = (belt: Belt) => saveJob({ ...job, belt });
  // The calibration gives the direction: only the speed is typed.
  const wayLength = beltWay ? Math.hypot(beltWay[0], beltWay[1]) : 0;
  const way = beltWay && wayLength > 1e-9 ? ([beltWay[0] / wayLength, beltWay[1] / wayLength] as const) : null;

  useEffect(() => {
    setResult(null);
    setError(null);
  }, [job.id, revision]);
  const listed = useRef(onListed);
  listed.current = onListed;
  useEffect(() => {
    listed.current(result?.parts ?? null);
    return () => listed.current(null);
  }, [result]);

  const test = async () => {
    setBusy(true);
    try {
      const report = taskReporter();
      const found = await api.visionDetect(job.id);
      setResult(found);
      if (job.camera === "sim" && job.name === "Practice") {
        const bars = found.parts.filter(p => p.name === "Blue bar" && !p.unclear && p.angleRobot != null &&
          p.x != null && p.y != null && Math.abs(p.x) <= 85 && Math.abs(p.y) <= 50);
        report("detected", String(bars.length));
      }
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
            disabled={job.bin != null}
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
            {other?.belt ? (
              <p className="vis-note">{t("vision.output.belt.other", { name: other.name, value: rides(other.belt) })}</p>
            ) : null}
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
              <span className="row small">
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
            <div className="row vis-wrap">
              <span className="row small">
                <span>{t("vision.output.belt.width")}</span>
                <CommitNumber
                  value={job.belt.width ?? null}
                  optional
                  min={10}
                  max={3000}
                  unit="mm"
                  width="104px"
                  placeholder={t("vision.output.belt.widthNone")}
                  label={t("vision.output.belt.width")}
                  onCommit={(v) => saveBelt({ ...job.belt!, width: v })}
                />
              </span>
            </div>
            <p className="small muted">{t("vision.output.belt.widthHint")}</p>
            <div className="row vis-wrap">
              <span className="row small">
                <span>{t("vision.output.belt.shift")}</span>
                <CommitNumber
                  value={job.belt.drawn?.shift ?? 0}
                  min={-SHIFT_LIMIT}
                  max={SHIFT_LIMIT}
                  unit="mm"
                  width="104px"
                  label={t("vision.output.belt.shift")}
                  onCommit={(v) => saveBelt({ ...job.belt!, drawn: drawnWith(job.belt!.drawn, { shift: v ?? 0 }) })}
                />
              </span>
              {(["from", "to"] as const).map((end) => (
                <span key={end} className="row small">
                  <span>{t(`vision.output.belt.${end}`)}</span>
                  <CommitNumber
                    value={job.belt!.drawn?.[end] ?? null}
                    optional
                    min={end === "to" && job.belt!.drawn?.from != null ? job.belt!.drawn.from + SHORTEST : -END_LIMIT}
                    max={end === "from" && job.belt!.drawn?.to != null ? job.belt!.drawn.to - SHORTEST : END_LIMIT}
                    unit="mm"
                    width="120px"
                    placeholder={t("vision.output.belt.auto")}
                    label={t(`vision.output.belt.${end}`)}
                    onCommit={(v) => saveBelt({ ...job.belt!, drawn: drawnWith(job.belt!.drawn, { [end]: v }) })}
                  />
                </span>
              ))}
            </div>
            <p className="small muted">{t("vision.output.belt.drawnHint")}</p>
            <Pictures
              pictures={job.belt.pictures ?? { kind: "asked" }}
              line={hasTriggerLine(job.camera)}
              onChange={(pictures) => saveBelt({ ...job.belt!, pictures })}
            />
            <SensorField
              sensor={job.belt.sensor ?? null}
              list={output.list}
              onChange={(sensor) => saveBelt({ ...job.belt!, sensor })}
            />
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
          {(job.bin ? ["highest" as const, ...ORDERS] : job.belt ? [...ORDERS, "firstToLeave" as const] : ORDERS).map((order) => (
            <option key={order} value={order}>
              {t(`vision.output.order.${order}`)}
            </option>
          ))}
        </select>
      </div>
      {hasChecks(job.parts) ? (
        <label className="row small" title={t("vision.output.keepFailed.hint")}>
          <input type="checkbox" checked={output.keepFailed ?? false} onChange={(e) => saveJob({ ...job, output: { ...output, keepFailed: e.target.checked } })} />
          {t("vision.output.keepFailed")}
        </label>
      ) : null}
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
        <button type="button" className="btn sm" data-task="detect" disabled={busy} onClick={() => void test()}>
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
            <>
            <p className="vis-note">{t(beltMoves(job.belt) ? "vision.output.numbersBelt" : "vision.output.numbers")}</p>
            <div className="vis-table-wrap">
              <table className="vis-table selectable">
                <thead>
                  <tr>
                    <th>#</th>
                    <th>
                      {t("vision.output.col.type")}
                      <span className="vis-table-size">{t("vision.output.col.size")}</span>
                    </th>
                    <th>X</th>
                    <th>Y</th>
                    <th>{t("vision.output.col.angle")}</th>
                  </tr>
                </thead>
                <tbody>
                  {result.parts.map((part, i) => (
                    <tr key={i}>
                      <td>{i}</td>
                      <td className="vis-table-name">
                        {part.name}
                        <span className="vis-table-size">
                          {part.widthMm === null || part.lengthMm === null ? "—" : `${part.widthMm.toFixed(1)} × ${part.lengthMm.toFixed(1)}`}
                        </span>
                      </td>
                      <td>{part.x === null ? "—" : formatCoord(part.x)}</td>
                      <td>{part.y === null ? "—" : formatCoord(part.y)}</td>
                      <td>{part.angleRobot === null ? "—" : `${part.angleRobot.toFixed(1)}°`}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
            </>
          )}
        </>
      ) : null}
    </div>
  );
}

/** How long one round of watching the belt lasts, s. */
const MEASURE_S = 3;
/** After a round that failed (no part in the picture), wait this long before the next, ms. */
const RETRY_MS = 1000;
const round2 = (v: number) => Math.round(v * 100) / 100;

/** Measure the belt velocity with the camera until the user stops, then take the average
 * with one click. With the belt's way from the calibration only the speed along it is taken:
 * the calibration knows the way better than pictures of parts riding past. */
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
  const [running, setRunning] = useState(false);
  const [stopping, setStopping] = useState(false);
  const [total, setTotal] = useState<MeasureTotal>(NO_TOTAL);
  const [lastStill, setLastStill] = useState(false);
  const [error, setError] = useState<ApiError | null>(null);
  const [elapsed, setElapsed] = useState(0);
  const stop = useRef(true);

  // Another job, or the step closed: the measuring stops and starts over.
  useEffect(() => {
    setTotal(NO_TOTAL);
    setError(null);
    setLastStill(false);
    return () => {
      stop.current = true;
    };
  }, [job.id]);

  useEffect(() => {
    if (!running) {
      return;
    }
    const began = Date.now();
    const timer = window.setInterval(() => setElapsed(Math.floor((Date.now() - began) / 1000)), 500);
    return () => window.clearInterval(timer);
  }, [running]);

  const measure = async () => {
    stop.current = false;
    setRunning(true);
    setStopping(false);
    setElapsed(0);
    setTotal(NO_TOTAL);
    setError(null);
    setLastStill(false);
    const id = job.id;
    while (!stop.current) {
      try {
        const round = await api.visionMeasureBelt(id, MEASURE_S);
        if (stop.current) {
          break;
        }
        setTotal((sum) => addRound(sum, round));
        setLastStill(round.speed < STILL_MM_S);
        setError(null);
      } catch (e) {
        if (stop.current) {
          break;
        }
        setError(toApiError(e));
        await new Promise((resolve) => window.setTimeout(resolve, RETRY_MS));
      }
    }
    setRunning(false);
    setStopping(false);
  };

  const average = averageVelocity(total);
  const range = roundRange(total);
  const along = average && way ? average[0] * way[0] + average[1] * way[1] : null;
  const velocity: [number, number] | null = average
    ? along !== null && way
      ? [round2(along * way[0]), round2(along * way[1])]
      : [round2(average[0]), round2(average[1])]
    : null;
  const same = velocity !== null && job.belt !== null && velocity[0] === job.belt.velocity[0] && velocity[1] === job.belt.velocity[1];

  return (
    <div className="card vis-measure">
      <div className="row vis-wrap">
        {running ? (
          <button
            type="button"
            className="btn sm"
            disabled={stopping}
            onClick={() => {
              stop.current = true;
              setStopping(true);
            }}
          >
            {stopping ? t("vision.output.measure.stopping") : t("vision.output.measure.stop", { s: elapsed })}
          </button>
        ) : (
          <button type="button" className="btn sm" onClick={() => void measure()}>
            {t("vision.output.measure")}
          </button>
        )}
        {velocity && !running ? (
          <button type="button" className="btn primary sm" disabled={same} onClick={() => onUse(velocity)}>
            {same ? t("vision.output.measure.used") : t("vision.output.measure.use")}
          </button>
        ) : null}
      </div>
      {!running && !velocity && !error ? <span className="small muted">{t("vision.output.measure.hint")}</span> : null}
      {velocity && range ? (
        <>
          <span className="mono small selectable">
            {t("vision.output.measure.result", {
              x: velocity[0].toFixed(2),
              y: velocity[1].toFixed(2),
              speed: Math.hypot(velocity[0], velocity[1]).toFixed(2),
            })}
          </span>
          <span className="small muted">
            {t("vision.output.measure.facts", {
              n: total.parts,
              s: total.seconds.toFixed(0),
              min: range[0].toFixed(1),
              max: range[1].toFixed(1),
            })}
          </span>
          {uneven(total) ? <p className="vis-note warn">{t("vision.output.measure.uneven")}</p> : null}
        </>
      ) : null}
      {running && error ? (
        <span className="small muted">{t("vision.output.measure.last", { message: errorText(error, t) })}</span>
      ) : null}
      {!running && error && !velocity ? <ErrorNote error={error} /> : null}
      {lastStill ? <p className="vis-note warn">{t("vision.output.measure.still")}</p> : null}
    </div>
  );
}

/** When the camera takes its pictures: when a program asks, every so many mm, or on a sensor. */
function Pictures({
  pictures,
  line,
  onChange,
}: {
  pictures: PictureTrigger;
  /** The camera has an input line. */
  line: boolean;
  onChange: (pictures: PictureTrigger) => void;
}) {
  const t = useT();
  const kinds: PictureTrigger["kind"][] = line || pictures.kind === "line" ? ["asked", "travel", "line"] : ["asked", "travel"];
  const choose = (kind: PictureTrigger["kind"]) =>
    onChange(kind === "travel" ? { kind, mm: 40 } : kind === "line" ? { kind, line: 0, falling: false, strobe: null } : { kind });
  return (
    <div className="field vis-pictures">
      <label htmlFor="vis-pictures">{t("vision.output.pictures")}</label>
      <select
        id="vis-pictures"
        className="select"
        value={pictures.kind}
        onChange={(e) => choose(e.target.value as PictureTrigger["kind"])}
      >
        {kinds.map((kind) => (
          <option key={kind} value={kind}>
            {t(`vision.output.pictures.${kind}`)}
          </option>
        ))}
      </select>
      {pictures.kind === "travel" ? (
        <span className="row small">
          <span>{t("vision.output.pictures.every")}</span>
          <CommitNumber
            value={pictures.mm}
            min={1}
            max={10000}
            unit="mm"
            width="110px"
            label={t("vision.output.pictures.every")}
            onCommit={(v) => onChange({ kind: "travel", mm: v === null ? 40 : Math.max(1, v) })}
          />
        </span>
      ) : null}
      {pictures.kind === "line" ? (
        <div className="row vis-wrap">
          <span className="row small">
            <span>{t("vision.output.pictures.input")}</span>
            <CommitNumber
              value={pictures.line}
              min={0}
              max={15}
              width="80px"
              label={t("vision.output.pictures.input")}
              onCommit={(v) => onChange({ ...pictures, line: Math.round(v ?? 0) })}
            />
          </span>
          <select
            className="select"
            aria-label={t("vision.output.pictures.edge")}
            value={pictures.falling ? "falling" : "rising"}
            onChange={(e) => onChange({ ...pictures, falling: e.target.value === "falling" })}
          >
            <option value="rising">{t("vision.output.pictures.rising")}</option>
            <option value="falling">{t("vision.output.pictures.falling")}</option>
          </select>
          <span className="row small">
            <span>{t("vision.output.pictures.strobe")}</span>
            <CommitNumber
              value={pictures.strobe ?? null}
              optional
              min={0}
              max={15}
              width="80px"
              placeholder={t("vision.output.pictures.noStrobe")}
              label={t("vision.output.pictures.strobe")}
              onCommit={(v) => onChange({ ...pictures, strobe: v === null ? null : Math.round(v) })}
            />
          </span>
        </div>
      ) : null}
      <p className="small muted">{t(`vision.output.pictures.${pictures.kind}.hint`)}</p>
    </div>
  );
}

/**
 * The sensor beside the belt (a light barrier, a proximity switch): the app keeps where the
 * belt was each time it switched, for `waitSensor` and `addCarton`.
 */
function SensorField({
  sensor,
  list,
  onChange,
}: {
  sensor: BeltSensor | null;
  /** The job's list, for the example. */
  list: string;
  onChange: (sensor: BeltSensor | null) => void;
}) {
  const t = useT();
  const devices = useDevices();
  const profiles = useApp((s) => s.profiles);
  const known = knownSignals(devices, profiles);
  const signal = sensor?.signal ?? "";
  // What it reads now, from the device's last report.
  const [device, name] = signal.includes(".") ? [signal.slice(0, signal.indexOf(".")), signal.slice(signal.indexOf(".") + 1)] : ["", ""];
  const info = devices.find((d) => d.config.id.toLowerCase() === device.toLowerCase());
  const pin = /^[Ii](\d+)$/.exec(name);
  const value = info?.state.signals
    ? Object.entries(info.state.signals.values).find(([k]) => k.toLowerCase() === name.toLowerCase())?.[1]
    : pin
      ? info?.state.robot?.inputs.find((p) => !p.analog && p.index === Number(pin[1]))?.value ?? undefined
      : undefined;
  const sees = value === undefined ? null : (value !== 0) !== (sensor?.falling ?? false);
  return (
    <div className="field vis-pictures">
      <label htmlFor="vis-sensor">{t("vision.output.sensor")}</label>
      <div className="row vis-wrap">
        <select
          id="vis-sensor"
          className="select mono"
          value={signal}
          onChange={(e) => onChange(e.target.value ? { signal: e.target.value, falling: sensor?.falling ?? false } : null)}
        >
          <option value="">{t("vision.output.sensor.none")}</option>
          {known.map((n) => (
            <option key={n} value={n}>
              {n}
            </option>
          ))}
          {signal && !known.includes(signal) ? <option value={signal}>{t("vision.output.sensor.missing", { name: signal })}</option> : null}
        </select>
        {sensor ? (
          <select
            className="select"
            aria-label={t("vision.output.pictures.edge")}
            value={sensor.falling ? "falling" : "rising"}
            onChange={(e) => onChange({ ...sensor, falling: e.target.value === "falling" })}
          >
            <option value="rising">{t("vision.output.sensor.rising")}</option>
            <option value="falling">{t("vision.output.sensor.falling")}</option>
          </select>
        ) : null}
        {sensor && sees !== null ? (
          <span className="small muted">{t(sees ? "vision.output.sensor.sees" : "vision.output.sensor.clear")}</span>
        ) : null}
      </div>
      <p className="small muted">{sensor ? t("vision.output.sensor.hint", { list: list || "Cartons" }) : t("vision.output.sensor.noneHint")}</p>
      {sensor && info?.config.link.type === "simulated" ? (
        <>
          <label className="row small">
            <input
              type="checkbox"
              checked={!!sensor.practice}
              onChange={(e) =>
                onChange({ ...sensor, practice: e.target.checked ? { everyMm: 300, lengthMm: 200 } : null })
              }
            />
            {t("vision.output.sensor.practice")}
          </label>
          {sensor.practice ? (
            <div className="row vis-wrap">
              <span className="row small">
                <span>{t("vision.output.sensor.practice.every")}</span>
                <CommitNumber
                  value={sensor.practice.everyMm}
                  min={20}
                  max={5000}
                  unit="mm"
                  width="104px"
                  label={t("vision.output.sensor.practice.every")}
                  onCommit={(v) => {
                    const everyMm = Math.max(20, v ?? 300);
                    onChange({
                      ...sensor,
                      practice: { everyMm, lengthMm: Math.min(sensor.practice!.lengthMm, everyMm - 10) },
                    });
                  }}
                />
              </span>
              <span className="row small">
                <span>{t("vision.output.sensor.practice.length")}</span>
                <CommitNumber
                  value={sensor.practice.lengthMm}
                  min={5}
                  max={sensor.practice.everyMm - 10}
                  unit="mm"
                  width="104px"
                  label={t("vision.output.sensor.practice.length")}
                  onCommit={(v) =>
                    onChange({
                      ...sensor,
                      practice: {
                        ...sensor.practice!,
                        lengthMm: Math.min(Math.max(5, v ?? 200), sensor.practice!.everyMm - 10),
                      },
                    })
                  }
                />
              </span>
            </div>
          ) : null}
          <p className="small muted">{t("vision.output.sensor.practice.hint")}</p>
        </>
      ) : null}
      {known.length === 0 ? <p className="small muted">{t("vision.output.sensor.noSignals")}</p> : null}
    </div>
  );
}
