// Step 3 — Parts: teach a part by dragging a box around one sample, then name it and, when
// needed, fine-tune how it is told apart. Or let an external detector find them: each type of
// object it reports becomes a part. OWNER: ui-vision.
import { IconTrash } from "@tabler/icons-react";
import { useState } from "react";
import { taskReporter } from "../../workspace/tasks";
import type { CodeKind, ExternalState, Finder, FoundPart, ShapeModel, TeachBox, TeachBy, TeachProposal, TextReads, VisionFrame, VisionJob, VisionPart } from "../../api/types";
import { Collapsible } from "../../components/Collapsible";
import { Segmented } from "../../components/Segmented";
import { Spinner } from "../../components/Spinner";
import { useT } from "../../i18n";
import { DetectorSamples, DetectorSettings, DetectorStatus, DetectorTypes, DetectorWhere, MethodSwitch } from "./DetectorSection";
import { ChecksSection } from "./ChecksSection";
import { KindsSection } from "./KindsSection";
import { CommitNumber } from "../../components/NumberField";
import { CommitText } from "./fields";
import { CODE_KINDS, codeReader, detectorFor, detectorTypes, knownChars, needsTeachingAgain, partSize, reteach } from "./model";

interface Props {
  job: VisionJob;
  /** mm per pixel of the picture the job was taught on; null before calibration. */
  scale: number | null;
  /** How many clear parts of each kind the current picture shows. */
  counts: Map<number, number>;
  proposal: TeachProposal | null;
  teaching: boolean;
  setProposal: (proposal: TeachProposal | null) => void;
  saveJob: (job: VisionJob) => void;
  /** Save now and say how it went (null: it failed). */
  saveJobNow: (job: VisionJob) => Promise<VisionJob | null>;
  /** The jobs' external detectors (asked for while the job uses one). */
  external: ExternalState | null;
  /** Show a newer state of the detectors at once. */
  setExternal: (state: ExternalState) => void;
  /** The picture shown: its parts and the objects the detector reported. */
  frame: VisionFrame | null;
  /** Take a picture now (and send it to the detector). */
  shoot: () => void;
  canShoot: boolean;
  /** The sample of the proposal taught again: by its look or by its shape. */
  teachBy: (by: TeachBy) => void;
  /** The next box drawn is an area of the sample to leave out of its outline. */
  leavingOut: boolean;
  setLeavingOut: (on: boolean) => void;
  /** How many areas of the sample are left out; clearing them teaches it again. */
  leftOut: number;
  clearLeftOut: () => void;
  /** The part whose pick point the next click on the picture sets (one of the job's, or the proposal: "new"). */
  placing: number | "new" | null;
  setPlacing: (placing: number | "new" | null) => void;
  /** Reading text: the next box drawn is a line, for a new part or more characters for one. */
  textFor: number | "new" | null;
  /** The line boxed, if any: what it says and the way it reads are asked for. */
  textBox: TeachBox | null;
  readText: (target: number | "new" | null) => void;
  teachText: (text: string, reads: TextReads) => void;
  /** The check learned from good parts waiting for a good part clicked on the picture. */
  learning: { part: number; check: number } | null;
  /** Learn good parts into a check: every part on the picture, or the next one clicked. */
  learn: (part: number, check: number, every: boolean) => void;
  /** The kind whose examples the next clicks on the picture name. */
  naming: { part: number; kind: string } | null;
  setNaming: (naming: { part: number; kind: string } | null) => void;
  trainKinds: (part: number) => void;
  /** The look-alike practice camera: lay its parts out anew; null for other cameras. */
  layOut: (() => void) | null;
}

const QUALITY = { good: "ok", fair: "warn", poor: "bad" } as const;
const percent = (share: number) => Math.round(share * 100);

export function PartsStep(props: Props) {
  const { job, scale, counts, proposal, teaching, setProposal, saveJob, saveJobNow, external, setExternal, frame, shoot, canShoot } = props;
  const { teachBy, leavingOut, setLeavingOut, leftOut, clearLeftOut, placing, setPlacing, textFor, textBox, readText, teachText, learning, learn, naming, setNaming, trainKinds, layOut } = props;
  const t = useT();
  const detector = job.detector ?? null;
  const info = detector ? detectorFor(job, external) : null;
  const change = (id: number, patch: Partial<VisionPart>) =>
    saveJob({ ...job, parts: job.parts.map((p) => (p.id === id ? { ...p, ...patch } : p)) });
  // The part being taught again: the next box drawn measures it anew.
  const [againId, setAgainId] = useState<number | null>(null);
  const again = job.parts.find((p) => p.id === againId) ?? null;

  return (
    <div className="vis-step">
      <MethodSwitch job={job} saveJob={saveJob} />
      {detector ? (
        <>
          <p className="vis-note lead">{t("vision.detector.intro")}</p>
          <DetectorStatus info={info} problem={frame?.problem ?? null} shoot={shoot} canShoot={canShoot} />
          <DetectorWhere key={job.id} job={job} run={external?.runs?.find((r) => r.job === job.id) ?? null} saveJobNow={saveJobNow} setExternal={setExternal} />
          <DetectorTypes job={job} types={detectorTypes(job, info, frame?.found ?? [], frame?.ignored ?? [])} saveJob={saveJob} />
          <DetectorSamples job={job} />
          <DetectorSettings job={job} detector={detector} saveJob={saveJob} />
        </>
      ) : textFor !== null ? (
        <TextSample
          key={`${textFor}-${textBox !== null}`}
          target={textFor === "new" ? null : (job.parts.find((p) => p.id === textFor) ?? null)}
          box={textBox}
          teaching={teaching}
          onTeach={teachText}
          onCancel={() => readText(null)}
        />
      ) : again ? (
        <div className="vis-note lead row">
          <span className="grow">{t("vision.parts.again.draw", { name: again.name })}</span>
          <button
            type="button"
            className="btn ghost sm"
            onClick={() => {
              setProposal(null);
              setAgainId(null);
            }}
          >
            {t("vision.parts.discard")}
          </button>
        </div>
      ) : (
        <div className="vis-note lead row">
          <span className="grow">{t("vision.parts.teach")}</span>
          <button type="button" className="btn sm" title={t("vision.codes.add.hint")} onClick={() => saveJob({ ...job, parts: [...job.parts, codeReader(job)] })}>
            {t("vision.codes.add")}
          </button>
          <button type="button" className="btn sm" title={t("vision.text.add.hint")} onClick={() => readText("new")}>
            {t("vision.text.add")}
          </button>
        </div>
      )}
      {scale === null && !detector ? <p className="vis-note warn">{t("vision.parts.uncalibrated")}</p> : null}
      {teaching ? <Spinner /> : null}

      {proposal ? (
        <ProposalCard
          key={again ? `again-${again.id}` : `new-${proposal.part.id}`}
          proposal={proposal}
          again={again ?? (proposal.part.finder.kind === "text" ? (job.parts.find((p) => p.id === proposal.part.id) ?? null) : null)}
          teaching={teaching}
          teachBy={teachBy}
          leavingOut={leavingOut}
          setLeavingOut={setLeavingOut}
          leftOut={leftOut}
          clearLeftOut={clearLeftOut}
          placing={placing === "new"}
          setPlacing={(on) => setPlacing(on ? "new" : null)}
          setPick={(pick) => proposal.part.model && setProposal({ ...proposal, part: { ...proposal.part, model: { ...proposal.part.model, pick } } })}
          onAdd={(name) => {
            const more = proposal.part.finder.kind === "text" && job.parts.some((p) => p.id === proposal.part.id);
            if (more) saveJob({ ...job, parts: job.parts.map((p) => (p.id === proposal.part.id ? { ...p, font: proposal.part.font, width: proposal.part.width } : p)) });
            else if (again) saveJob({ ...job, parts: job.parts.map((p) => (p.id === again.id ? reteach(p, proposal.part) : p)) });
            else saveJob({ ...job, parts: [...job.parts, { ...proposal.part, name }] });
            setProposal(null);
            setAgainId(null);
          }}
          onDiscard={() => {
            if (job.camera === "sim" && job.name === "Practice") taskReporter()("sample");
            setProposal(null);
            setAgainId(null);
          }}
        />
      ) : null}

      {job.parts.length === 0 && !proposal ? <p className="vis-note">{t(detector ? "vision.parts.noneExternal" : "vision.parts.none")}</p> : null}

      <ul className="vis-list">
        {job.parts.map((part) => {
          const size = partSize(part, scale);
          return (
            <li key={part.id} className="vis-part" data-off={!part.enabled}>
              <div className="row">
                <input
                  type="checkbox"
                  checked={part.enabled}
                  title={t("vision.parts.on")}
                  aria-label={t("vision.parts.on")}
                  onChange={(e) => change(part.id, { enabled: e.target.checked })}
                />
                <input
                  type="color"
                  className="vis-swatch"
                  value={part.color}
                  title={t("vision.parts.color")}
                  aria-label={t("vision.parts.color")}
                  onChange={(e) => change(part.id, { color: e.target.value })}
                />
                <CommitText className="input grow" value={part.name} label={t("vision.parts.name")} onCommit={(name) => change(part.id, { name })} />
                <button
                  type="button"
                  className="btn icon ghost"
                  title={t("vision.parts.delete")}
                  aria-label={t("vision.parts.delete")}
                  onClick={() => saveJob({ ...job, parts: job.parts.filter((p) => p.id !== part.id) })}
                >
                  <IconTrash size={15} aria-hidden />
                </button>
              </div>
              <div className="row vis-part-facts">
                <span className="chip">{t("vision.parts.type", { id: part.id })}</span>
                {part.finder.kind === "external" ? (
                  <span className="small muted">{t("vision.detector.type", { n: part.finder.type })}</span>
                ) : part.finder.kind === "code" ? (
                  <span className="chip">{t("vision.codes.chip")}</span>
                ) : part.finder.kind === "text" ? (
                  <>
                    <span className="chip">{t("vision.text.chip")}</span>
                    {part.finder.format ? <code className="small">{part.finder.format}</code> : null}
                  </>
                ) : (
                  <span className="mono small">{t("vision.parts.size", { w: size.width, l: size.length, unit: size.unit })}</span>
                )}
                {part.finder.kind === "shape" ? <span className="chip">{t("vision.parts.byShape")}</span> : null}
                {part.enabled ? (
                  <span className={counts.get(part.id) ? "chip ok" : "chip"}>{t("vision.parts.count", { n: counts.get(part.id) ?? 0 })}</span>
                ) : null}
              </div>
              {needsTeachingAgain(part, scale) ? (
                <div className="vis-note warn row">
                  <span className="grow">{t("vision.parts.inPixels")}</span>
                  <button
                    type="button"
                    className="btn sm"
                    aria-pressed={againId === part.id}
                    onClick={() => {
                      setProposal(null);
                      setAgainId(againId === part.id ? null : part.id);
                    }}
                  >
                    {t("vision.parts.again")}
                  </button>
                </div>
              ) : null}
              <Collapsible id={`vision.part.${job.id}.${part.id}`} title={t("vision.parts.advanced")}>
                {part.finder.kind === "external" ? (
                  <ExternalTuning type={part.finder.type} onChange={(patch) => change(part.id, patch)} />
                ) : part.finder.kind === "code" ? (
                  <CodeKinds kinds={part.finder.kinds} onChange={(kinds) => change(part.id, { finder: { kind: "code", kinds } })} />
                ) : part.finder.kind === "text" ? (
                  <TextSettings part={part} onChange={(patch) => change(part.id, patch)} onMore={() => readText(part.id)} />
                ) : (
                  <>
                    <Tuning part={part} onChange={(patch) => change(part.id, patch)} />
                    {part.finder.kind === "shape" && part.model ? (
                      <PickPoint
                        model={part.model}
                        placing={placing === part.id}
                        hint={t("vision.parts.pick.placeFound", { name: part.name })}
                        setPlacing={(on) => setPlacing(on ? part.id : null)}
                        reset={() => change(part.id, { model: { ...part.model!, pick: null } })}
                      />
                    ) : null}
                  </>
                )}
              </Collapsible>
              {part.finder.kind === "code" || part.finder.kind === "text" ? <CodesFound part={part} found={frame?.found ?? []} /> : null}
              {part.finder.kind === "external" || part.finder.kind === "code" || part.finder.kind === "text" ? null : (
                <ChecksSection
                  jobId={job.id}
                  part={part}
                  list={job.output.list}
                  found={frame?.found ?? []}
                  calibrated={scale !== null}
                  learning={learning?.part === part.id ? learning.check : null}
                  learn={(check, every) => learn(part.id, check, every)}
                  onChange={(checks) => change(part.id, { checks })}
                />
              )}
              {part.finder.kind === "code" || part.finder.kind === "text" || part.finder.kind === "top" ? null : (
                <KindsSection
                  jobId={job.id}
                  part={part}
                  found={frame?.found ?? []}
                  naming={naming?.part === part.id ? naming.kind : null}
                  setNaming={(kind) => setNaming(kind === null ? null : { part: part.id, kind })}
                  onChange={(kinds) => change(part.id, { kinds })}
                  train={() => trainKinds(part.id)}
                  layOut={layOut}
                />
              )}
            </li>
          );
        })}
      </ul>
    </div>
  );
}

function ProposalCard(props: {
  proposal: TeachProposal;
  /** The part taught again, or null for a new part. */
  again: VisionPart | null;
  teaching: boolean;
  teachBy: (by: TeachBy) => void;
  leavingOut: boolean;
  setLeavingOut: (on: boolean) => void;
  leftOut: number;
  clearLeftOut: () => void;
  /** The next click on the picture sets where the sample is picked. */
  placing: boolean;
  setPlacing: (on: boolean) => void;
  setPick: (pick: [number, number] | null) => void;
  onAdd: (name: string) => void;
  onDiscard: () => void;
}) {
  const t = useT();
  const { proposal, again, teaching, teachBy, leavingOut, setLeavingOut, leftOut, clearLeftOut, placing, setPlacing, setPick, onAdd, onDiscard } = props;
  const model = proposal.part.model;
  const byShape = proposal.part.finder.kind === "shape";
  const text = proposal.part.finder.kind === "text" ? proposal.part.finder : null;
  const turns = proposal.part.model?.turns ?? 1;
  const [name, setName] = useState(again?.name ?? proposal.part.name);
  return (
    <form
      className="card vis-proposal"
      onSubmit={(e) => {
        e.preventDefault();
        if (name.trim()) onAdd(name.trim());
      }}
    >
      <div className="row">
        <span className="vis-dot" style={{ background: again?.color ?? proposal.part.color }} aria-hidden />
        <strong>
          {again ? t(text ? "vision.text.moreTitle" : "vision.parts.again.title", { name: again.name }) : t("vision.parts.proposal")}
        </strong>
        {text ? null : <span className={`chip ${QUALITY[proposal.quality]}`}>{t(`vision.parts.quality.${proposal.quality}`)}</span>}
      </div>
      <span className="small muted">{t(text ? "vision.text.found" : "vision.parts.proposal.found", { n: proposal.found })}</span>
      {text ? (
        <>
          {text.format ? (
            <span className="small">
              {t("vision.text.format")}: <code>{text.format}</code>
            </span>
          ) : null}
          <span className="small muted">{t("vision.text.known", { chars: knownChars(proposal.part).join(" ") })}</span>
        </>
      ) : (
      <div className="row">
        <span className="small">{t("vision.parts.findBy")}</span>
        <Segmented<TeachBy>
          label={t("vision.parts.findBy")}
          value={byShape ? "shape" : "look"}
          disabled={teaching}
          options={[
            { value: "look", label: t("vision.parts.findBy.look"), title: t("vision.parts.findBy.lookHint") },
            { value: "shape", label: t("vision.parts.findBy.shape"), title: t("vision.parts.findBy.shapeHint") },
          ]}
          onChange={(by) => {
            setLeavingOut(false);
            teachBy(by);
          }}
        />
      </div>
      )}
      {byShape ? (
        <>
          <span className="small muted">{t(`vision.parts.turns.${turns}`)}</span>
          <p className="vis-note">{t(leavingOut ? "vision.parts.leaveOut.draw" : "vision.parts.leaveOut.hint")}</p>
          <div className="row">
            <button type="button" className="btn sm" aria-pressed={leavingOut} disabled={teaching} onClick={() => setLeavingOut(!leavingOut)}>
              {t("vision.parts.leaveOut")}
            </button>
            {leftOut > 0 ? (
              <button type="button" className="btn ghost sm" disabled={teaching} onClick={clearLeftOut}>
                {t("vision.parts.leaveOut.clear", { n: leftOut })}
              </button>
            ) : null}
          </div>
          {model ? (
            <PickPoint
              model={model}
              placing={placing}
              disabled={teaching}
              hint={t("vision.parts.pick.placeSample")}
              setPlacing={setPlacing}
              reset={() => setPick(null)}
            />
          ) : null}
        </>
      ) : null}
      {proposal.quality === "poor" ? (
        <p className="vis-note warn">
          {t(text ? "vision.text.poorHint" : byShape ? "vision.parts.proposal.poorShapeHint" : "vision.parts.proposal.poorHint")}
        </p>
      ) : null}
      {again ? (
        text ? null : <p className="vis-note">{t("vision.parts.again.keeps", { id: again.id })}</p>
      ) : (
        <input
          className="input"
          type="text"
          autoFocus
          autoComplete="off"
          spellCheck={false}
          value={name}
          aria-label={t("vision.parts.name")}
          onChange={(e) => setName(e.target.value)}
        />
      )}
      <div className="row">
        <button type="submit" className="btn primary sm" disabled={!name.trim()}>
          {again ? t(text ? "vision.text.save" : "vision.parts.again.save") : t("vision.parts.add")}
        </button>
        <button type="button" className="btn ghost sm" data-task="discard" onClick={onDiscard}>
          {t("vision.parts.discard")}
        </button>
      </div>
    </form>
  );
}

/** Where a part found by its shape is picked: the middle of its box, or a point set on the picture. A round part has no other. */
function PickPoint(props: {
  model: ShapeModel;
  placing: boolean;
  disabled?: boolean;
  /** What to click while placing. */
  hint: string;
  setPlacing: (on: boolean) => void;
  reset: () => void;
}) {
  const t = useT();
  const { model, placing, disabled = false, hint, setPlacing, reset } = props;
  if (model.turns === 0) return null;
  const moved = Boolean(model.pick);
  return (
    <div className="vis-pick-point">
      <div className="row" title={t("vision.parts.pick.why")}>
        <span className="small">{t("vision.parts.pick")}</span>
        <span className="small muted">{t(moved ? "vision.parts.pick.moved" : "vision.parts.pick.middle")}</span>
      </div>
      {placing ? <p className="vis-note">{hint}</p> : null}
      <div className="row vis-wrap">
        <button type="button" className="btn sm" aria-pressed={placing} disabled={disabled} onClick={() => setPlacing(!placing)}>
          {t("vision.parts.pick.place")}
        </button>
        {moved ? (
          <button type="button" className="btn ghost sm" disabled={disabled} onClick={reset}>
            {t("vision.parts.pick.reset")}
          </button>
        ) : null}
      </div>
    </div>
  );
}

const COLOR: Finder = { kind: "color", hue: 0, hueTolerance: 15, saturationMin: 0.3, valueMin: 0.2 };
const BRIGHT: Finder = { kind: "brightness", brighter: true, threshold: 0.5 };
const SHAPE: Finder = { kind: "shape", minScore: 0.7 };
const TURNS = [1, 2, 4, 0] as const;

function Tuning({ part, onChange }: { part: VisionPart; onChange: (patch: Partial<VisionPart>) => void }) {
  const t = useT();
  const finder = part.finder;
  const set = (patch: Partial<Finder>) => onChange({ finder: { ...finder, ...patch } as Finder });
  return (
    <div className="vis-tune">
      <span className="label">{t("vision.parts.tolerance")}</span>
      <CommitNumber
        value={percent(part.tolerance)}
        min={2}
        max={95}
        unit="± %"
        width="96px"
        label={t("vision.parts.tolerance")}
        onCommit={(v) => v !== null && onChange({ tolerance: v / 100 })}
      />
      {finder.kind === "shape" ? null : (
        <>
          <span className="label">{t("vision.parts.shape")}</span>
          <Segmented
            label={t("vision.parts.shape")}
            value={part.shape}
            options={[
              { value: "any", label: t("vision.parts.shape.any") },
              { value: "circle", label: t("vision.parts.shape.circle") },
              { value: "marked", label: t("vision.parts.shape.marked") },
            ]}
            onChange={(shape) => onChange({ shape })}
          />
        </>
      )}
      <span className="label">{t("vision.parts.finder")}</span>
      <Segmented
        label={t("vision.parts.finder")}
        value={finder.kind}
        options={[
          { value: "color", label: t("vision.parts.finder.color") },
          { value: "brightness", label: t("vision.parts.finder.brightness") },
          // Only a part taught by its outline has one to look for.
          ...(part.model ? [{ value: "shape" as const, label: t("vision.parts.finder.shape") }] : []),
        ]}
        onChange={(kind) => onChange({ finder: kind === "color" ? COLOR : kind === "brightness" ? BRIGHT : SHAPE })}
      />
      {finder.kind === "shape" && part.model ? (
        <>
          <span className="label">{t("vision.parts.minScore")}</span>
          <CommitNumber
            value={percent(finder.minScore)}
            min={30}
            max={99}
            unit="%"
            width="80px"
            label={t("vision.parts.minScore")}
            onCommit={(v) => v !== null && set({ minScore: v / 100 })}
          />
          <span className="label">{t("vision.parts.turns")}</span>
          <select
            className="select"
            value={part.model.turns}
            aria-label={t("vision.parts.turns")}
            title={t(`vision.parts.turns.${part.model.turns}`)}
            onChange={(e) => {
              const turns = Number(e.target.value);
              onChange({ model: { ...part.model!, turns }, shape: turns === 0 ? "circle" : "any" });
            }}
          >
            {TURNS.map((n) => (
              <option key={n} value={n}>
                {t(`vision.parts.turns.short.${n}`)}
              </option>
            ))}
          </select>
        </>
      ) : finder.kind === "color" ? (
        <>
          <span className="label">{t("vision.parts.hue")}</span>
          <div className="row">
            <CommitNumber value={Math.round(finder.hue)} min={0} max={360} unit="°" width="80px" label={t("vision.parts.hue")} onCommit={(v) => v !== null && set({ hue: v % 360 })} />
            <span className="vis-dot" style={{ background: `hsl(${finder.hue} 85% 50%)` }} aria-hidden />
          </div>
          <span className="label">{t("vision.parts.hueTolerance")}</span>
          <CommitNumber value={Math.round(finder.hueTolerance)} min={1} max={90} unit="°" width="80px" label={t("vision.parts.hueTolerance")} onCommit={(v) => v !== null && set({ hueTolerance: v })} />
          <span className="label">{t("vision.parts.saturation")}</span>
          <CommitNumber value={percent(finder.saturationMin)} min={0} max={100} unit="%" width="80px" label={t("vision.parts.saturation")} onCommit={(v) => v !== null && set({ saturationMin: v / 100 })} />
          <span className="label">{t("vision.parts.value")}</span>
          <CommitNumber value={percent(finder.valueMin)} min={0} max={100} unit="%" width="80px" label={t("vision.parts.value")} onCommit={(v) => v !== null && set({ valueMin: v / 100 })} />
        </>
      ) : finder.kind !== "brightness" ? null : (
        <>
          <span className="label">{t("vision.parts.brighter")}</span>
          <Segmented
            label={t("vision.parts.brighter")}
            value={finder.brighter ? "yes" : "no"}
            options={[
              { value: "yes", label: t("vision.parts.brighter.yes") },
              { value: "no", label: t("vision.parts.brighter.no") },
            ]}
            onChange={(v) => set({ brighter: v === "yes" })}
          />
          <span className="label">{t("vision.parts.threshold")}</span>
          <CommitNumber value={percent(finder.threshold)} min={0} max={100} unit="%" width="80px" label={t("vision.parts.threshold")} onCommit={(v) => v !== null && set({ threshold: v / 100 })} />
        </>
      )}
    </div>
  );
}

/** Which kinds of code a code reader reads; at least one stays. */
function CodeKinds({ kinds, onChange }: { kinds: CodeKind[]; onChange: (kinds: CodeKind[]) => void }) {
  const t = useT();
  return (
    <div className="vis-code-kinds" role="group" aria-label={t("vision.codes.kinds")}>
      <p className="vis-note">{t("vision.codes.kinds.hint")}</p>
      {CODE_KINDS.map((kind) => {
        const on = kinds.includes(kind);
        return (
          <label key={kind} className="row small">
            <input
              type="checkbox"
              checked={on}
              disabled={on && kinds.length === 1}
              onChange={(e) => onChange(CODE_KINDS.filter((k) => (k === kind ? e.target.checked : kinds.includes(k))))}
            />
            {t(`vision.codes.kind.${kind}`)}
          </label>
        );
      })}
    </div>
  );
}

/** What a code or text reader read on the picture shown, and how a program uses it. */
function CodesFound({ part, found }: { part: VisionPart; found: readonly FoundPart[] }) {
  const t = useT();
  const read = found.filter((f) => f.part === part.id && f.text != null);
  const text = part.finder.kind === "text";
  return (
    <div className="vis-codes-found">
      {read.length === 0 ? (
        <p className="vis-note">{t(text ? "vision.text.none" : "vision.codes.none")}</p>
      ) : (
        <ul className="vis-code-list">
          {read.map((f, i) => (
            <li key={i} className="row small">
              {f.code ? <span className="chip">{t(`vision.codes.kind.${f.code}`)}</span> : null}
              <code className="selectable grow">{f.text}</code>
              {text ? <span className="muted">{percent(f.score)} %</span> : null}
            </li>
          ))}
        </ul>
      )}
      <p className="vis-note">{t(text ? "vision.text.use" : "vision.codes.use")}</p>
    </div>
  );
}

/** Reading text: a box to draw round one line, then what it says. */
function TextSample(props: {
  /** The part the line adds characters to; null: a new part. */
  target: VisionPart | null;
  /** The line boxed; null: none yet. */
  box: TeachBox | null;
  teaching: boolean;
  onTeach: (text: string, reads: TextReads) => void;
  onCancel: () => void;
}) {
  const t = useT();
  const { target, box, teaching, onTeach, onCancel } = props;
  const boxed = box !== null;
  const [text, setText] = useState("");
  // The way the line reads: as chosen, else as the box lies (a tall box, top to bottom).
  const [picked, setPicked] = useState<TextReads | null>(null);
  const reads: TextReads = picked ?? (box && box.height > box.width ? "down" : "right");
  const ways: TextReads[] = ["right", "down", "left", "up"];
  return (
    <form
      className="card vis-proposal"
      onSubmit={(e) => {
        e.preventDefault();
        if (text.trim()) onTeach(text.trim(), reads);
      }}
    >
      <p className="vis-note lead">{target ? t("vision.text.drawMore", { name: target.name }) : t("vision.text.draw")}</p>
      {boxed ? (
        <>
          <label className="label" htmlFor="vis-text-say">
            {t("vision.text.say")}
          </label>
          <input
            id="vis-text-say"
            className="input mono"
            type="text"
            autoFocus
            autoComplete="off"
            spellCheck={false}
            value={text}
            onChange={(e) => setText(e.target.value.toUpperCase())}
          />
          <span className="label">{t("vision.text.reads")}</span>
          <Segmented<TextReads>
            label={t("vision.text.reads")}
            value={reads}
            onChange={setPicked}
            options={ways.map((w) => ({ value: w, label: t(`vision.text.reads.${w}.short`), title: t(`vision.text.reads.${w}`) }))}
          />
        </>
      ) : null}
      <div className="row">
        {boxed ? (
          <button type="submit" className="btn primary sm" disabled={!text.trim() || teaching}>
            {t("vision.text.teach")}
          </button>
        ) : null}
        <button type="button" className="btn ghost sm" onClick={onCancel}>
          {t("vision.parts.discard")}
        </button>
      </div>
    </form>
  );
}

/** A text part: the format its lines read in, how alike each character must be, and the characters it knows. */
function TextSettings({ part, onChange, onMore }: { part: VisionPart; onChange: (patch: Partial<VisionPart>) => void; onMore: () => void }) {
  const t = useT();
  if (part.finder.kind !== "text") return null;
  const finder = part.finder;
  return (
    <div className="vis-text-tune">
      <div className="vis-tune">
        <span className="label">{t("vision.text.format")}</span>
        <CommitText
          className="input mono"
          width="160px"
          value={finder.format}
          label={t("vision.text.format")}
          onCommit={(format) => onChange({ finder: { ...finder, format: format.trim() } })}
        />
        <span className="label">{t("vision.text.minScore")}</span>
        <CommitNumber
          value={percent(finder.minScore)}
          min={30}
          max={100}
          unit="%"
          width="80px"
          label={t("vision.text.minScore")}
          onCommit={(v) => v !== null && onChange({ finder: { ...finder, minScore: v / 100 } })}
        />
      </div>
      <p className="vis-note">{t("vision.text.format.hint")}</p>
      <p className="vis-note">{t("vision.text.known", { chars: knownChars(part).join(" ") })}</p>
      <div className="row">
        <button type="button" className="btn sm" onClick={onMore}>
          {t("vision.text.more")}
        </button>
      </div>
    </div>
  );
}

/** A part the detector finds: only which of its types it is can change. */
function ExternalTuning({ type, onChange }: { type: number; onChange: (patch: Partial<VisionPart>) => void }) {
  const t = useT();
  return (
    <div className="vis-tune">
      <span className="label">{t("vision.parts.externalType")}</span>
      <CommitNumber
        value={type}
        min={0}
        max={9999}
        width="96px"
        label={t("vision.parts.externalType")}
        onCommit={(v) => v !== null && onChange({ finder: { kind: "external", type: v } })}
      />
    </div>
  );
}
