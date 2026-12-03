// Step 4 — Output: the list a program reads, its order and length, and a test that shows
// exactly what a program would get. OWNER: ui-vision.
import { useEffect, useState } from "react";
import { api } from "../../api";
import { toApiError } from "../../api/errors";
import type { ApiError, Detection, PickOrder, VisionJob } from "../../api/types";
import { ErrorNote } from "../../components/ErrorNote";
import { formatCoord } from "../../components/format";
import { useT } from "../../i18n";
import { CommitNumber, CommitText } from "./fields";
import { beltMoves, LIST_NAME } from "./model";

const ORDERS: PickOrder[] = ["nearestRobot", "byX", "byY", "largest"];
/** A new belt: the user gives its speed. */
const STILL_BELT = { velocity: [0, 0] as [number, number] };

interface Props {
  job: VisionJob;
  /** Changes when the job or its calibration was saved: an old test says nothing then. */
  revision: number;
  saveJob: (job: VisionJob) => void;
}

export function OutputStep({ job, revision, saveJob }: Props) {
  const t = useT();
  const output = job.output;
  const [busy, setBusy] = useState(false);
  const [result, setResult] = useState<Detection | null>(null);
  const [error, setError] = useState<ApiError | null>(null);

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
                      saveJob({ ...job, belt: { velocity } });
                    }}
                  />
                </span>
              ))}
            </div>
            <p className={beltMoves(job.belt) ? "vis-note" : "vis-note warn"}>
              {beltMoves(job.belt) ? t("vision.output.belt.hint") : t("vision.output.belt.still")}
            </p>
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
