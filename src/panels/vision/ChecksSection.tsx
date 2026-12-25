// The checks of one part: drawn on its good sample (a part found by its shape) or its size
// (a part found by colour or brightness), each with its limits and what the picture measured.
// OWNER: ui-vision.
import { IconTrash } from "@tabler/icons-react";
import { useRef, useState, type PointerEvent } from "react";
import type { CheckKind, FoundPart, PartCheck, VisionPart } from "../../api/types";
import { Collapsible } from "../../components/Collapsible";
import { useT } from "../../i18n";
import {
  LOOK_TOOLS,
  SHAPE_TOOLS,
  UNIT_LABEL,
  checkKey,
  drawnAs,
  kindFor,
  latestResult,
  newCheck,
  partsLearned,
  passCount,
  pngSize,
  showValue,
  toSamplePoint,
  unitOf,
  type CheckTool,
} from "./checks";
import { CommitNumber } from "../../components/NumberField";
import { CommitText } from "./fields";

type Xy = [number, number];

interface Props {
  jobId: string;
  part: VisionPart;
  /** The job's list, for the program's names of each value. */
  list: string;
  /** The parts found on the picture shown. */
  found: readonly FoundPart[];
  /** The camera is calibrated: lengths are mm. */
  calibrated: boolean;
  /** The check learned from good parts waiting for a good part clicked on the picture. */
  learning: number | null;
  /** Learn good parts into a check: every part on the picture, or the next one clicked. */
  learn: (check: number, every: boolean) => void;
  onChange: (checks: PartCheck[]) => void;
}

/** Width of the sample on screen, CSS pixels at most. */
const SAMPLE_WIDTH = 300;

export function ChecksSection({ jobId, part, list, found, calibrated, learning, learn, onChange }: Props) {
  const t = useT();
  const checks = part.checks ?? [];
  const byShape = part.finder.kind === "shape" && Boolean(part.model);
  const tools = byShape ? SHAPE_TOOLS : LOOK_TOOLS;
  const [tool, setTool] = useState<CheckTool | null>(null);
  const counts = passCount(found, part.id);
  const add = (kind: CheckKind) => {
    onChange([...checks, newCheck(part, kind, calibrated)]);
    setTool(null);
  };
  const change = (id: number, patch: Partial<PartCheck>) => onChange(checks.map((c) => (c.id === id ? { ...c, ...patch } : c)));
  const title = checks.length ? t("vision.checks.titleCount", { n: checks.length }) : t("vision.checks.title");

  return (
    <Collapsible id={`vision.checks.${jobId}.${part.id}`} title={title}>
      <div className="vis-checks-part">
        <p className="vis-note">{t(byShape ? "vision.checks.introShape" : "vision.checks.introLook")}</p>
        {checks.length && (counts.passed || counts.failed) ? (
          <div className="row">
            <span className="chip ok">{t("vision.checks.passed", { n: counts.passed })}</span>
            <span className={counts.failed ? "chip bad" : "chip"}>{t("vision.checks.failed", { n: counts.failed })}</span>
          </div>
        ) : null}
        {byShape && part.model ? <Sample part={part} tool={tool} onDrawn={(kind) => add(kind)} /> : null}
        <div className="row vis-wrap" role="group" aria-label={t("vision.checks.add")}>
          {tools.map((each) => {
            const drawn = drawnAs(each);
            return (
              <button
                key={each}
                type="button"
                className="btn sm"
                aria-pressed={tool === each}
                title={t(`vision.checks.tool.${each}.hint`)}
                onClick={() => {
                  if (!drawn) {
                    const kind = kindFor(each, null);
                    if (kind) add(kind);
                    return;
                  }
                  setTool(tool === each ? null : each);
                }}
              >
                {t(`vision.checks.tool.${each}`)}
              </button>
            );
          })}
        </div>
        {tool ? <p className="vis-note">{t(drawnAs(tool) === "line" ? "vision.checks.drawLine" : "vision.checks.drawBox")}</p> : null}
        {checks.length === 0 ? <p className="vis-note">{t("vision.checks.none")}</p> : null}
        <ul className="vis-check-list">
          {checks.map((check) => (
            <CheckRow
              key={check.id}
              check={check}
              list={list}
              calibrated={calibrated}
              result={latestResult(found, part.id, check.id)}
              names={checks.filter((c) => c.id !== check.id).map((c) => c.name.toLowerCase())}
              learning={learning === check.id}
              learn={(every) => learn(check.id, every)}
              onChange={(patch) => change(check.id, patch)}
              onDelete={() => onChange(checks.filter((c) => c.id !== check.id))}
            />
          ))}
        </ul>
      </div>
    </Collapsible>
  );
}

function CheckRow(props: {
  check: PartCheck;
  list: string;
  calibrated: boolean;
  result: ReturnType<typeof latestResult>;
  /** The names the part's other checks use, lowercase. */
  names: string[];
  learning: boolean;
  learn: (every: boolean) => void;
  onChange: (patch: Partial<PartCheck>) => void;
  onDelete: () => void;
}) {
  const t = useT();
  const { check, list, calibrated, result, names, learning, learn, onChange, onDelete } = props;
  const unit = result?.unit ?? unitOf(check.kind, calibrated);
  const label = UNIT_LABEL[unit];
  const state = !result ? "" : result.fail ? "bad" : "ok";
  const kind = check.kind;
  return (
    <li className="vis-check" data-off={!check.enabled}>
      <div className="row">
        <input
          type="checkbox"
          checked={check.enabled}
          title={t("vision.checks.on")}
          aria-label={t("vision.checks.on")}
          onChange={(e) => onChange({ enabled: e.target.checked })}
        />
        <CommitText
          className="input grow"
          value={check.name}
          label={t("vision.checks.name")}
          valid={(name) => !names.includes(name.toLowerCase())}
          onCommit={(name) => onChange({ name })}
        />
        <span className="chip">{t(`vision.checks.kind.${kind.type}`)}</span>
        <button type="button" className="btn icon ghost" title={t("vision.checks.delete")} aria-label={t("vision.checks.delete")} onClick={onDelete}>
          <IconTrash size={15} aria-hidden />
        </button>
      </div>
      <div className="vis-tune">
        <span className="label">{t("vision.checks.min")}</span>
        <CommitNumber value={check.min} optional unit={label} width="104px" label={t("vision.checks.min")} onCommit={(min) => onChange({ min })} />
        <span className="label">{t("vision.checks.max")}</span>
        <CommitNumber value={check.max} optional unit={label} width="104px" label={t("vision.checks.max")} onCommit={(max) => onChange({ max })} />
        {kind.type === "circle" ? (
          <>
            <span className="label">{t("vision.checks.maxOffset")}</span>
            <CommitNumber
              value={kind.maxOffset}
              optional
              min={0}
              unit={calibrated ? "mm" : "px"}
              width="104px"
              label={t("vision.checks.maxOffset")}
              onCommit={(maxOffset) => onChange({ kind: { ...kind, maxOffset } })}
            />
          </>
        ) : null}
        {kind.type === "compare" ? (
          <>
            <span className="label" title={t("vision.checks.threshold.hint")}>
              {t("vision.checks.threshold")}
            </span>
            <CommitNumber
              value={kind.threshold}
              min={1}
              max={255}
              width="104px"
              label={t("vision.checks.threshold")}
              onCommit={(threshold) => threshold !== null && onChange({ kind: { ...kind, threshold } })}
            />
          </>
        ) : null}
        {kind.type === "learned" ? (
          <>
            <span className="label" title={t("vision.checks.tolerance.hint")}>
              {t("vision.checks.tolerance")}
            </span>
            <CommitNumber
              value={kind.tolerance}
              min={1}
              max={20}
              width="104px"
              label={t("vision.checks.tolerance")}
              onCommit={(tolerance) => tolerance !== null && onChange({ kind: { ...kind, tolerance } })}
            />
          </>
        ) : null}
      </div>
      {kind.type === "learned" ? (
        <>
          <div className="row vis-wrap">
            <span className={partsLearned(kind) >= 2 ? "chip ok" : "chip warn"}>
              {partsLearned(kind) ? t("vision.checks.learned.count", { n: partsLearned(kind) }) : t("vision.checks.learned.none")}
            </span>
            <button type="button" className="btn sm" aria-pressed={learning} title={t("vision.checks.learned.pickHint")} onClick={() => learn(false)}>
              {t("vision.checks.learned.pick")}
            </button>
            <button type="button" className="btn sm" title={t("vision.checks.learned.allHint")} onClick={() => learn(true)}>
              {t("vision.checks.learned.all")}
            </button>
            {kind.look ? (
              <button type="button" className="btn sm ghost" onClick={() => onChange({ kind: { ...kind, look: null } })}>
                {t("vision.checks.learned.forget")}
              </button>
            ) : null}
          </div>
          {learning ? <p className="vis-note">{t("vision.checks.learned.click")}</p> : null}
        </>
      ) : null}
      <div className="row vis-check-now">
        <span className="small muted">{t("vision.checks.now")}</span>
        <span className={`chip ${state}`}>{result ? showValue(result.value, unit) : t("vision.checks.notSeen")}</span>
        {result?.fail ? <span className="small vis-check-why">{t(`vision.checks.fail.${result.fail}`)}</span> : null}
        <code className="small muted grow vis-check-var" title={t("vision.checks.var")}>
          {`#VisionLists.${list}.0.Checks.${checkKey(check.name)}`}
        </code>
      </div>
    </li>
  );
}

/** The part's good sample, its checks drawn on it; while a tool is chosen, a drag draws a new one. */
function Sample({ part, tool, onDrawn }: { part: VisionPart; tool: CheckTool | null; onDrawn: (kind: CheckKind) => void }) {
  const t = useT();
  const model = part.model!;
  const size = pngSize(model.sample) ?? { width: Math.max(1, model.area.x * 2 + model.area.width), height: Math.max(1, model.area.y * 2 + model.area.height) };
  const svg = useRef<SVGSVGElement>(null);
  const [drag, setDrag] = useState<{ from: Xy; to: Xy } | null>(null);
  const drawing = tool ? drawnAs(tool) : null;
  // A small sample is shown up to twice its size, a large one shrunk to fit.
  const width = Math.round(Math.min(SAMPLE_WIDTH, size.width * 2));
  const height = Math.round((width / size.width) * size.height);
  // Sample pixels per screen pixel, to draw marks at a steady size.
  const zoom = size.width / width;
  const at = (e: PointerEvent): Xy => toSamplePoint(e.clientX, e.clientY, svg.current!.getBoundingClientRect(), size);
  const down = (e: PointerEvent<SVGSVGElement>) => {
    if (!drawing || e.button !== 0) return;
    e.currentTarget.setPointerCapture(e.pointerId);
    const p = at(e);
    setDrag({ from: p, to: p });
  };
  const up = (e: PointerEvent<SVGSVGElement>) => {
    if (!drag || !tool) return;
    const drawn = { from: drag.from, to: at(e) };
    setDrag(null);
    const kind = kindFor(tool, drawn);
    if (kind) onDrawn(kind);
  };
  const draft = drag && drawing === "box" ? box(drag.from, drag.to) : null;
  return (
    <div className="vis-sample" style={{ width, height }} data-drawing={drawing ?? undefined}>
      {model.sample ? <img src={`data:image/png;base64,${model.sample}`} alt={t("vision.checks.sample")} draggable={false} /> : null}
      <svg
        ref={svg}
        viewBox={`0 0 ${size.width} ${size.height}`}
        preserveAspectRatio="none"
        onPointerDown={down}
        onPointerMove={(e) => drag && setDrag({ from: drag.from, to: at(e) })}
        onPointerUp={up}
        onPointerCancel={() => setDrag(null)}
      >
        {(part.checks ?? []).map((check) => (
          <g key={check.id} className="vis-check-mark" data-off={!check.enabled}>
            <Mark kind={check.kind} zoom={zoom} />
            <title>{check.name}</title>
          </g>
        ))}
        {drag && drawing === "line" ? <line className="vis-draft" x1={drag.from[0]} y1={drag.from[1]} x2={drag.to[0]} y2={drag.to[1]} /> : null}
        {draft ? <rect className="vis-draft" x={draft.x} y={draft.y} width={draft.width} height={draft.height} /> : null}
      </svg>
    </div>
  );
}

/** A check as drawn on the sample. */
function Mark({ kind, zoom }: { kind: CheckKind; zoom: number }) {
  switch (kind.type) {
    case "distance":
      return (
        <>
          <line x1={kind.from[0]} y1={kind.from[1]} x2={kind.to[0]} y2={kind.to[1]} />
          <circle cx={kind.from[0]} cy={kind.from[1]} r={2.5 * zoom} />
          <circle cx={kind.to[0]} cy={kind.to[1]} r={2.5 * zoom} />
        </>
      );
    case "circle": {
      const a = kind.area;
      return (
        <>
          <rect className="faint" x={a.x} y={a.y} width={a.width} height={a.height} />
          <circle cx={a.x + a.width / 2} cy={a.y + a.height / 2} r={Math.min(a.width, a.height) / 2} />
        </>
      );
    }
    case "present":
    case "compare":
    case "learned": {
      const a = kind.area;
      return a ? <rect x={a.x} y={a.y} width={a.width} height={a.height} strokeDasharray={kind.type === "present" ? undefined : `${4 * zoom} ${3 * zoom}`} /> : null;
    }
    default:
      return null;
  }
}

function box(a: Xy, b: Xy) {
  return { x: Math.min(a[0], b[0]), y: Math.min(a[1], b[1]), width: Math.abs(b[0] - a[0]), height: Math.abs(b[1] - a[1]) };
}
