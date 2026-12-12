// A six-joint arm's named tools and work frames, edited inside the Obstacles and tool section
// (CellSection owns the draft and its Save). A tool's tip and a frame's three points are in
// the robot's millimetres; the arithmetic is `src/api/armPose.ts`. OWNER: ui-core.
import { IconPlus, IconTrash } from "@tabler/icons-react";
import { frameAxes } from "../../api/armPose";
import type { NamedTool, Position, WorkFrame } from "../../api/types";
import { NumberField } from "../../components/NumberField";
import { useT } from "../../i18n";

export const MAX_TOOLS = 20;
export const MAX_FRAMES = 20;

export type ToolDraft = { name: string; length: number | null; x: number | null; y: number | null; mass: number | null };
type Triple = [number | null, number | null, number | null];
export type FrameDraft = { name: string; origin: Triple; xPoint: Triple; planePoint: Triple };
const FRAME_POINTS = ["origin", "xPoint", "planePoint"] as const;
type FramePoint = (typeof FRAME_POINTS)[number];

export const toolDraftOf = (tool: NamedTool): ToolDraft => ({
  name: tool.name,
  length: tool.length,
  x: tool.offset?.[0] ?? null,
  y: tool.offset?.[1] ?? null,
  mass: tool.mass ?? null,
});

export const frameDraftOf = (frame: WorkFrame): FrameDraft => ({
  name: frame.name,
  origin: [...frame.origin],
  xPoint: [...frame.xPoint],
  planePoint: [...frame.planePoint],
});

const sameName = (a: string, b: string) => a.trim().toLowerCase() === b.trim().toLowerCase();
const unique = (names: string[]) => names.every((n, i) => n.trim() !== "" && !names.slice(0, i).some((m) => sameName(m, n)));

/** The tools as the core takes them, or null while one is not filled in. */
export function toolsOf(drafts: ToolDraft[]): NamedTool[] | null {
  if (!unique(drafts.map((d) => d.name))) return null;
  const out: NamedTool[] = [];
  for (const d of drafts) {
    const offset: [number, number] = [d.x ?? 0, d.y ?? 0];
    out.push({
      name: d.name.trim(),
      length: d.length ?? 0,
      offset: offset.some((v) => v !== 0) ? offset : null,
      mass: d.mass,
    });
  }
  return out;
}

/** The frames as the core takes them, or null while one is not filled in or cannot be. */
export function framesOf(drafts: FrameDraft[]): WorkFrame[] | null {
  if (!unique(drafts.map((d) => d.name))) return null;
  const out: WorkFrame[] = [];
  for (const d of drafts) {
    const points = FRAME_POINTS.map((k) => d[k]);
    if (points.some((p) => p.some((v) => v == null))) return null;
    const [origin, xPoint, planePoint] = points as [number, number, number][];
    const frame: WorkFrame = { name: d.name.trim(), origin, xPoint, planePoint };
    if (!frameAxes(frame)) return null;
    out.push(frame);
  }
  return out;
}

interface ToolsProps {
  tools: ToolDraft[];
  inUse: string | null;
  onTools: (tools: ToolDraft[]) => void;
  onInUse: (name: string | null) => void;
  /** The tool set before the list existed, as the first one's values. */
  unnamed: ToolDraft;
}

/** The arm's tools by name, the one in use chosen with a radio. */
export function ToolList({ tools, inUse, onTools, onInUse, unnamed }: ToolsProps) {
  const t = useT();
  const set = (index: number, patch: Partial<ToolDraft>) => {
    const was = tools[index];
    onTools(tools.map((d, i) => (i === index ? { ...d, ...patch } : d)));
    // A renamed tool in use stays in use.
    if (patch.name != null && inUse && sameName(inUse, was.name)) onInUse(patch.name);
  };
  const add = () => {
    const first = tools.length === 0;
    const name = t("control.tools.toolN", { n: tools.length + 1 });
    onTools([...tools, first ? { ...unnamed, name } : { name, length: null, x: null, y: null, mass: null }]);
    if (first) onInUse(name);
  };
  const remove = (index: number) => {
    const gone = tools[index];
    const rest = tools.filter((_, i) => i !== index);
    onTools(rest);
    if (inUse && sameName(inUse, gone.name)) onInUse(rest[0]?.name ?? null);
  };
  const number = (index: number, key: "length" | "x" | "y" | "mass", label: string, unit: string, min: number, max: number) => (
    <div className="ctl-field" key={key}>
      <label className="label" htmlFor={`tool-${index}-${key}`}>
        {label}
      </label>
      <NumberField
        id={`tool-${index}-${key}`}
        label={`${tools[index].name || t("control.tools.tool")} · ${label}`}
        value={tools[index][key]}
        onChange={(value) => set(index, { [key]: value })}
        min={min}
        max={max}
        unit={unit}
        placeholder={key === "mass" ? t("control.cell.none") : "0"}
      />
    </div>
  );
  return (
    <>
      {tools.map((tool, index) => (
        <fieldset key={index} className="ctl-cell-box ctl-arm-item">
          <div className="ctl-line">
            <label className="ctl-in-use" title={t("control.tools.inUseHint")}>
              <input type="radio" name="arm-tool-in-use" checked={inUse != null && sameName(inUse, tool.name)} onChange={() => onInUse(tool.name)} />
              <span>{t("control.tools.inUse")}</span>
            </label>
            <input
              className="input ctl-cell-name"
              value={tool.name}
              maxLength={40}
              placeholder={t("control.tools.namePlaceholder")}
              aria-label={t("control.tools.name")}
              spellCheck={false}
              onChange={(e) => set(index, { name: e.target.value })}
            />
            <button
              type="button"
              className="btn ghost icon sm"
              title={t("control.tools.remove")}
              aria-label={t("control.tools.remove")}
              onClick={() => remove(index)}
            >
              <IconTrash size={14} />
            </button>
          </div>
          <div className="ctl-grid">
            {number(index, "length", t("control.cell.tool"), "mm", 0, 1000)}
            {number(index, "x", t("control.cell.toolX"), "mm", -500, 500)}
            {number(index, "y", t("control.cell.toolY"), "mm", -500, 500)}
            {number(index, "mass", t("control.tools.mass"), "kg", 0, 100)}
          </div>
        </fieldset>
      ))}
      <div className="ctl-line">
        <button type="button" className="btn ghost sm" disabled={tools.length >= MAX_TOOLS} title={t("control.tools.addHint")} onClick={add}>
          <IconPlus size={14} aria-hidden />
          {t("control.tools.add")}
        </button>
      </div>
    </>
  );
}

interface FramesProps {
  frames: FrameDraft[];
  inUse: string | null;
  onFrames: (frames: FrameDraft[]) => void;
  onInUse: (name: string | null) => void;
  /** Where the tool's tip is now, in the robot's coordinates; null while not known. */
  tip: Position | null;
}

/** The arm's work frames, each taught by three points of the tip. */
export function FrameList({ frames, inUse, onFrames, onInUse, tip }: FramesProps) {
  const t = useT();
  const set = (index: number, patch: Partial<FrameDraft>) => {
    const was = frames[index];
    onFrames(frames.map((d, i) => (i === index ? { ...d, ...patch } : d)));
    if (patch.name != null && inUse && sameName(inUse, was.name)) onInUse(patch.name);
  };
  const setPoint = (index: number, key: FramePoint, axis: number, value: number | null) => {
    const point = [...frames[index][key]] as Triple;
    point[axis] = value;
    set(index, { [key]: point });
  };
  const here = (index: number, key: FramePoint) => {
    if (tip) set(index, { [key]: [tip.x, tip.y, tip.z] as Triple });
  };
  const add = () =>
    onFrames([
      ...frames,
      { name: t("control.frames.frameN", { n: frames.length + 1 }), origin: [null, null, null], xPoint: [null, null, null], planePoint: [null, null, null] },
    ]);
  const remove = (index: number) => {
    const gone = frames[index];
    onFrames(frames.filter((_, i) => i !== index));
    if (inUse && sameName(inUse, gone.name)) onInUse(null);
  };
  const filled = (d: FrameDraft) => FRAME_POINTS.every((k) => d[k].every((v) => v != null));
  return (
    <>
      <p className="ctl-foot-note">{t("control.frames.hint")}</p>
      <div className="ctl-line">
        <div className="ctl-field">
          <label className="label" htmlFor="frame-in-use">
            {t("control.frames.inUse")}
          </label>
          <select id="frame-in-use" className="input" value={inUse ?? ""} title={t("control.frames.inUseHint")} onChange={(e) => onInUse(e.target.value || null)}>
            <option value="">{t("control.frames.robot")}</option>
            {frames
              .filter((d) => d.name.trim())
              .map((d, i) => (
                <option key={i} value={d.name}>
                  {d.name}
                </option>
              ))}
          </select>
        </div>
      </div>
      {frames.map((frame, index) => (
        <fieldset key={index} className="ctl-cell-box ctl-arm-item">
          <div className="ctl-line">
            <input
              className="input ctl-cell-name"
              value={frame.name}
              maxLength={40}
              placeholder={t("control.frames.namePlaceholder")}
              aria-label={t("control.frames.name")}
              spellCheck={false}
              onChange={(e) => set(index, { name: e.target.value })}
            />
            <button
              type="button"
              className="btn ghost icon sm"
              title={t("control.frames.remove")}
              aria-label={t("control.frames.remove")}
              onClick={() => remove(index)}
            >
              <IconTrash size={14} />
            </button>
          </div>
          {FRAME_POINTS.map((key) => (
            <div className="ctl-frame-point" key={key}>
              <span className="label">{t(`control.frames.${key}`)}</span>
              <div className="ctl-grid">
                {(["X", "Y", "Z"] as const).map((axis, a) => (
                  <NumberField
                    key={axis}
                    id={`frame-${index}-${key}-${axis}`}
                    label={`${frame.name || t("control.frames.frame")} · ${t(`control.frames.${key}`)} ${axis}`}
                    value={frame[key][a]}
                    onChange={(value) => setPoint(index, key, a, value)}
                    unit={axis}
                  />
                ))}
              </div>
              <button type="button" className="btn ghost sm" disabled={!tip} title={t("control.frames.hereHint")} onClick={() => here(index, key)}>
                {t("control.frames.here")}
              </button>
            </div>
          ))}
          {filled(frame) && !framesOf([frame]) ? <p className="ctl-foot-note ctl-warn">{t("control.frames.bad")}</p> : null}
        </fieldset>
      ))}
      <div className="ctl-line">
        <button type="button" className="btn ghost sm" disabled={frames.length >= MAX_FRAMES} onClick={add}>
          <IconPlus size={14} aria-hidden />
          {t("control.frames.add")}
        </button>
      </div>
    </>
  );
}
