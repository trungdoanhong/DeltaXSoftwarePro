// What stands around the robot, for dry runs: the table height and keep-out boxes (a feeder,
// a camera stand, a fence). Saved with the project; nothing is sent to the robot and a real
// run is not stopped by them. Also the tool: drawn on a delta; on a six-joint arm the app
// moves, reads and teaches its tip. OWNER: ui-core.
import { IconPlus, IconTrash } from "@tabler/icons-react";
import { useEffect, useState } from "react";
import { api } from "../../api";
import type { DeviceInfo, KeepOut, RobotState, SimPlace } from "../../api/types";
import { NumberField } from "../../components/NumberField";
import { formatPlain } from "../../components/format";
import { usualToolLength } from "../../features/robot3d/toolLength";
import { useT } from "../../i18n";
import { useApp, useDevices } from "../../store/app";
import { ui } from "../../store/ui";
import { FrameList, ToolList, frameDraftOf, framesOf, toolDraftOf, toolsOf, type FrameDraft, type ToolDraft } from "./armSetup";
import { movablePoints, pointForTool, taughtPoints, toolTipOf } from "./points";

const MAX_BOXES = 20;
type Coord = "xMin" | "xMax" | "yMin" | "yMax" | "topZ";
/** A box being typed: a number may still be missing. */
type BoxDraft = { name: string } & Record<Coord, number | null>;
type PlaceDraft = { x: number | null; y: number | null; turn: number | null };
type Draft = {
  tableZ: number | null;
  toolLength: number | null;
  /** An arm's tool off the flange's axis, X and Y in the flange's frame. */
  toolX: number | null;
  toolY: number | null;
  keepOut: BoxDraft[];
  simPlace: PlaceDraft;
  /** An arm's tools by name and the one in use (then its tip is the tool's). */
  tools: ToolDraft[];
  toolName: string | null;
  /** An arm's work frames and the one programs write in. */
  frames: FrameDraft[];
  frameName: string | null;
};

const fromDevice = (device: DeviceInfo): Draft => {
  const place = device.config.options.simPlace;
  return {
    tableZ: device.config.options.tableZ ?? null,
    toolLength: device.config.options.toolLength ?? null,
    toolX: device.config.options.toolOffset?.[0] ?? null,
    toolY: device.config.options.toolOffset?.[1] ?? null,
    keepOut: (device.config.options.keepOut ?? []).map((b) => ({ ...b })),
    simPlace: { x: place?.x ?? null, y: place?.y ?? null, turn: place?.turn ?? null },
    tools: (device.config.options.tools ?? []).map(toolDraftOf),
    toolName: device.config.options.toolName ?? null,
    frames: (device.config.options.frames ?? []).map(frameDraftOf),
    frameName: device.config.options.frameName ?? null,
  };
};

/** Where the simulator stands as the core takes it: empty fields are 0, all empty is none. */
function placeOf(draft: PlaceDraft): SimPlace | null {
  if (draft.x == null && draft.y == null && draft.turn == null) return null;
  return { x: draft.x ?? 0, y: draft.y ?? 0, turn: draft.turn ?? 0 };
}

/** The boxes as the core takes them, or null while one is not filled in or cannot be. */
function boxesOf(draft: Draft): KeepOut[] | null {
  const out: KeepOut[] = [];
  for (const b of draft.keepOut) {
    const { xMin, xMax, yMin, yMax, topZ } = b;
    if (xMin == null || xMax == null || yMin == null || yMax == null || topZ == null) return null;
    if (!b.name.trim() || xMin >= xMax || yMin >= yMax) return null;
    out.push({ name: b.name.trim(), xMin, xMax, yMin, yMax, topZ });
  }
  return out;
}

/** The tool as the core takes it: a length above 0 and an offset that is not all 0, or none. */
function toolOf(draft: Draft): { toolLength: number | null; toolOffset: [number, number] | null } {
  // A named tool in use is the tip.
  const named = draft.toolName ? draft.tools.find((d) => d.name.trim().toLowerCase() === draft.toolName?.trim().toLowerCase()) : undefined;
  const length = named ? named.length : draft.toolLength;
  const toolLength = length != null && length > 0 ? length : null;
  const offset: [number, number] = named ? [named.x ?? 0, named.y ?? 0] : [draft.toolX ?? 0, draft.toolY ?? 0];
  return { toolLength, toolOffset: offset.some((v) => v !== 0) ? offset : null };
}

interface Props {
  device: DeviceInfo;
  robot: RobotState;
  /** A six-joint arm: the app works at its tool's tip. */
  arm?: boolean;
}

export function CellSection({ device, robot, arm = false }: Props) {
  const t = useT();
  const vars = useApp((s) => s.vars);
  // Keep the arm's taught points where the arm goes when its tool changes.
  const [movePoints, setMovePoints] = useState(true);
  const [draft, setDraft] = useState<Draft>(() => fromDevice(device));
  const [saving, setSaving] = useState(false);
  const saved = JSON.stringify(fromDevice(device));
  // Another window or the AI changed it: show theirs.
  useEffect(() => setDraft(JSON.parse(saved) as Draft), [saved]);

  const boxes = boxesOf(draft);
  const changed = JSON.stringify(draft) !== saved;
  const tools = arm ? toolsOf(draft.tools) : [];
  const frames = arm ? framesOf(draft.frames) : [];
  const problem =
    boxes == null
      ? t("control.cell.incomplete")
      : tools == null
        ? t("control.tools.incomplete")
        : frames == null
          ? t("control.frames.incomplete")
          : null;
  const z = robot.position?.z ?? null;
  const effector = device.config.options.endEffector ?? "none";
  const simulated = device.config.link.type === "simulated";
  const before = toolTipOf(device.config.options.toolLength, device.config.options.toolOffset);
  const tool = toolOf(draft);
  const after = toolTipOf(tool.toolLength, tool.toolOffset);
  const toolChanged = arm && JSON.stringify(before) !== JSON.stringify(after);
  const id = device.config.id;
  const profiles = useApp((s) => s.profiles);
  const arms = useDevices()
    .filter((d) => profiles.find((p) => p.id === d.config.profile)?.joints?.length === 6)
    .map((d) => d.config.id);
  // Another arm's points are places in its own coordinates: they stay.
  const { mine: movable, left } = movablePoints(toolChanged ? taughtPoints(vars) : [], id, arms, before, after);

  const save = async () => {
    if (!boxes || !tools || !frames) return;
    setSaving(true);
    try {
      const simPlace = simulated ? placeOf(draft.simPlace) : (device.config.options.simPlace ?? null);
      const armOptions = arm
        ? { ...tool, tools, toolName: tools.length ? draft.toolName : null, frames, frameName: draft.frameName }
        : { toolLength: tool.toolLength };
      const options = { ...device.config.options, tableZ: draft.tableZ, ...armOptions, keepOut: boxes, simPlace };
      await api.updateDevice({ ...device.config, options });
      if (toolChanged) {
        if (movePoints) {
          for (const p of movable) {
            const moved = pointForTool(p.point, before, after);
            if (moved) await api.setVar(p.name, { type: "point3", value: moved }, true, id);
          }
          const stayed = left > 0 ? t("control.cell.toolLeft", { n: left }) : undefined;
          if (movable.length > 0) ui.toast("success", t("control.cell.toolMoved", { n: movable.length }), stayed);
          else if (stayed) ui.toast("info", stayed);
        }
        // The robot reports its flange: ask again, so the readout shows the new tip now.
        await api.sendCommand(device.config.id, "Position").catch(() => undefined);
      }
    } catch (e) {
      ui.toastError(e);
    } finally {
      setSaving(false);
    }
  };
  const setBox = (index: number, patch: Partial<BoxDraft>) =>
    setDraft((d) => ({ ...d, keepOut: d.keepOut.map((b, i) => (i === index ? { ...b, ...patch } : b)) }));

  const field = (index: number, key: Coord) => (
    <div className="ctl-field" key={key}>
      <label className="label" htmlFor={`cell-${index}-${key}`}>
        {t(`control.cell.${key}`)}
      </label>
      <NumberField
        id={`cell-${index}-${key}`}
        label={`${draft.keepOut[index].name || t("control.cell.box")} · ${t(`control.cell.${key}`)}`}
        value={draft.keepOut[index][key]}
        onChange={(value) => setBox(index, { [key]: value })}
        unit="mm"
      />
    </div>
  );

  return (
    <div className="ctl-section ctl-cell">
      <p className="ctl-foot-note">{t("control.cell.hint")}</p>
      <div className="ctl-line">
        <div className="ctl-field">
          <label className="label" htmlFor="cell-table">
            {t("control.cell.table")}
          </label>
          <NumberField
            id="cell-table"
            label={t("control.cell.table")}
            value={draft.tableZ}
            onChange={(value) => setDraft((d) => ({ ...d, tableZ: value }))}
            unit="mm"
            placeholder={t("control.cell.none")}
          />
        </div>
        <button
          type="button"
          className="btn ghost sm"
          disabled={z == null}
          title={t("control.cell.useZHint")}
          onClick={() => setDraft((d) => ({ ...d, tableZ: z }))}
        >
          {t("control.cell.useZ", { z: z == null ? "–" : formatPlain(Math.round(z * 10) / 10) })}
        </button>
      </div>

      {arm ? (
        <fieldset className="ctl-cell-box" title={t("control.cell.toolArmHint")}>
          <p className="ctl-foot-note">{t("control.cell.toolArmHint")}</p>
          {draft.tools.length === 0 ? (
          <div className="ctl-grid">
            <div className="ctl-field">
              <label className="label" htmlFor="cell-tool">
                {t("control.cell.tool")}
              </label>
              <NumberField
                id="cell-tool"
                label={t("control.cell.tool")}
                value={draft.toolLength}
                onChange={(value) => setDraft((d) => ({ ...d, toolLength: value }))}
                min={0}
                max={1000}
                unit="mm"
                placeholder={t("control.cell.none")}
              />
            </div>
            {(["toolX", "toolY"] as const).map((key) => (
              <div className="ctl-field" key={key}>
                <label className="label" htmlFor={`cell-${key}`}>
                  {t(`control.cell.${key}`)}
                </label>
                <NumberField
                  id={`cell-${key}`}
                  label={t(`control.cell.${key}`)}
                  value={draft[key]}
                  onChange={(value) => setDraft((d) => ({ ...d, [key]: value }))}
                  min={-500}
                  max={500}
                  unit="mm"
                  placeholder="0"
                />
              </div>
            ))}
          </div>
          ) : null}
          <ToolList
            tools={draft.tools}
            inUse={draft.toolName}
            onTools={(list) => setDraft((d) => ({ ...d, tools: list }))}
            onInUse={(name) => setDraft((d) => ({ ...d, toolName: name }))}
            unnamed={{ name: "", length: draft.toolLength, x: draft.toolX, y: draft.toolY, mass: null }}
          />
          {movable.length > 0 ? (
            <label className="ctl-checked" title={t("control.cell.toolMove.hint")}>
              <input type="checkbox" checked={movePoints} onChange={(e) => setMovePoints(e.target.checked)} />
              <span>
                {t("control.cell.toolMove", { n: movable.length })}
                <small>{t("control.cell.toolMove.hint")}</small>
              </span>
            </label>
          ) : null}
        </fieldset>
      ) : effector !== "none" ? (
        <div className="ctl-line">
          <div className="ctl-field" title={t("control.cell.toolHint")}>
            <label className="label" htmlFor="cell-tool">
              {t("control.cell.tool")}
            </label>
            <NumberField
              id="cell-tool"
              label={t("control.cell.tool")}
              value={draft.toolLength}
              onChange={(value) => setDraft((d) => ({ ...d, toolLength: value }))}
              min={0}
              max={500}
              unit="mm"
              placeholder={t("control.cell.toolUsual", { mm: formatPlain(usualToolLength(effector)) })}
            />
          </div>
        </div>
      ) : null}

      {arm ? (
        <fieldset className="ctl-cell-box" title={t("control.frames.hint")}>
          <p className="ctl-foot-note">
            <strong>{t("control.frames.title")}</strong>
          </p>
          <FrameList
            frames={draft.frames}
            inUse={draft.frameName}
            onFrames={(list) => setDraft((d) => ({ ...d, frames: list }))}
            onInUse={(name) => setDraft((d) => ({ ...d, frameName: name }))}
            tip={robot.positionTrusted ? (robot.position ?? null) : null}
          />
        </fieldset>
      ) : null}

      {simulated ? (
        <fieldset className="ctl-cell-box" title={t("control.cell.hallHint")}>
          <p className="ctl-foot-note">{t("control.cell.hall")}</p>
          <div className="ctl-grid">
            {(["x", "y", "turn"] as const).map((key) => (
              <div className="ctl-field" key={key}>
                <label className="label" htmlFor={`cell-hall-${key}`}>
                  {t(`control.cell.hall.${key}`)}
                </label>
                <NumberField
                  id={`cell-hall-${key}`}
                  label={t(`control.cell.hall.${key}`)}
                  value={draft.simPlace[key]}
                  onChange={(value) => setDraft((d) => ({ ...d, simPlace: { ...d.simPlace, [key]: value } }))}
                  min={key === "turn" ? -360 : -100000}
                  max={key === "turn" ? 360 : 100000}
                  unit={key === "turn" ? "°" : "mm"}
                  placeholder="0"
                />
              </div>
            ))}
          </div>
        </fieldset>
      ) : null}

      {draft.keepOut.map((b, index) => (
        <fieldset key={index} className="ctl-cell-box">
          <div className="ctl-line">
            <input
              className="input ctl-cell-name"
              value={b.name}
              maxLength={40}
              placeholder={t("control.cell.namePlaceholder")}
              aria-label={t("control.cell.name")}
              spellCheck={false}
              onChange={(e) => setBox(index, { name: e.target.value })}
            />
            <button
              type="button"
              className="btn ghost icon sm"
              title={t("control.cell.remove")}
              aria-label={t("control.cell.remove")}
              onClick={() => setDraft((d) => ({ ...d, keepOut: d.keepOut.filter((_, i) => i !== index) }))}
            >
              <IconTrash size={14} />
            </button>
          </div>
          <div className="ctl-grid">{(["xMin", "xMax", "yMin", "yMax", "topZ"] as const).map((key) => field(index, key))}</div>
        </fieldset>
      ))}

      <div className="ctl-section-foot">
        <button
          type="button"
          className="btn ghost sm"
          disabled={draft.keepOut.length >= MAX_BOXES}
          onClick={() =>
            setDraft((d) => ({
              ...d,
              keepOut: [
                ...d.keepOut,
                {
                  name: t("control.cell.boxN", { n: d.keepOut.length + 1 }),
                  xMin: null,
                  xMax: null,
                  yMin: null,
                  yMax: null,
                  topZ: d.tableZ == null ? null : d.tableZ + 50,
                },
              ],
            }))
          }
        >
          <IconPlus size={14} aria-hidden />
          {t("control.cell.add")}
        </button>
        <span className="ctl-foot-note">{changed && problem ? problem : ""}</span>
        <button type="button" className="btn ghost sm" disabled={!changed || saving} onClick={() => setDraft(JSON.parse(saved) as Draft)}>
          {t("control.cell.undo")}
        </button>
        <button
          type="button"
          className="btn primary sm"
          disabled={!changed || problem != null || saving}
          title={problem ?? undefined}
          onClick={() => void save()}
        >
          {t("control.cell.save")}
        </button>
      </div>
    </div>
  );
}
