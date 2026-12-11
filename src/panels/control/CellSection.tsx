// What stands around the robot, for dry runs: the table height and keep-out boxes (a feeder,
// a camera stand, a fence). Saved with the project; nothing is sent to the robot and a real
// run is not stopped by them. OWNER: ui-core.
import { IconPlus, IconTrash } from "@tabler/icons-react";
import { useEffect, useState } from "react";
import { api } from "../../api";
import type { DeviceInfo, KeepOut, RobotState, SimPlace } from "../../api/types";
import { NumberField } from "../../components/NumberField";
import { formatPlain } from "../../components/format";
import { usualToolLength } from "../../features/robot3d/toolLength";
import { useT } from "../../i18n";
import { ui } from "../../store/ui";

const MAX_BOXES = 20;
type Coord = "xMin" | "xMax" | "yMin" | "yMax" | "topZ";
/** A box being typed: a number may still be missing. */
type BoxDraft = { name: string } & Record<Coord, number | null>;
type PlaceDraft = { x: number | null; y: number | null; turn: number | null };
type Draft = { tableZ: number | null; toolLength: number | null; keepOut: BoxDraft[]; simPlace: PlaceDraft };

const fromDevice = (device: DeviceInfo): Draft => {
  const place = device.config.options.simPlace;
  return {
    tableZ: device.config.options.tableZ ?? null,
    toolLength: device.config.options.toolLength ?? null,
    keepOut: (device.config.options.keepOut ?? []).map((b) => ({ ...b })),
    simPlace: { x: place?.x ?? null, y: place?.y ?? null, turn: place?.turn ?? null },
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

export function CellSection({ device, robot }: { device: DeviceInfo; robot: RobotState }) {
  const t = useT();
  const [draft, setDraft] = useState<Draft>(() => fromDevice(device));
  const [saving, setSaving] = useState(false);
  const saved = JSON.stringify(fromDevice(device));
  // Another window or the AI changed it: show theirs.
  useEffect(() => setDraft(JSON.parse(saved) as Draft), [saved]);

  const boxes = boxesOf(draft);
  const changed = JSON.stringify(draft) !== saved;
  const problem = boxes == null ? t("control.cell.incomplete") : null;
  const z = robot.position?.z ?? null;
  const effector = device.config.options.endEffector ?? "none";
  const simulated = device.config.link.type === "simulated";

  const save = async () => {
    if (!boxes) return;
    setSaving(true);
    try {
      const toolLength = draft.toolLength != null && draft.toolLength > 0 ? draft.toolLength : null;
      const simPlace = simulated ? placeOf(draft.simPlace) : (device.config.options.simPlace ?? null);
      const options = { ...device.config.options, tableZ: draft.tableZ, toolLength, keepOut: boxes, simPlace };
      await api.updateDevice({ ...device.config, options });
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

      {effector !== "none" ? (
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
