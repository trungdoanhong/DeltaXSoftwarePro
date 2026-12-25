// Calibration with a tool laid along the belt: a straight bar with 4 marks P1 … P4 at known
// gaps, laid on the still belt along its run. P1 and P2 lie under the camera and are clicked
// on the picture; P3 and P4 lie where the robot reaches and are touched with its tip. The core
// works out where P1 and P2 are in robot coordinates (the gaps along the line P3 → P4) and
// the belt's direction. Needs the chessboard (the marks lie on one line). OWNER: ui-vision.
import { IconTrash } from "@tabler/icons-react";
import type { Calibration, ToolCalibration, ToolPlacement, VisionFrame } from "../../api/types";
import { useT } from "../../i18n";
import { CommitNumber } from "../../components/NumberField";

interface Props {
  cal: Calibration;
  frame: VisionFrame | null;
  /** The spot clicked on the picture, frame pixels. */
  pending: [number, number] | null;
  setPending: (point: [number, number] | null) => void;
  /** Where the robot's tip is, when known. */
  position: { x: number; y: number } | null;
  save: (calibration: Calibration) => void;
}

export const DEFAULT_TOOL: ToolCalibration = { gapsMm: [50, 100, 50], placements: [] };

/** Beyond these a placement is flagged. */
const TOUCH_OFF_MM = 0.5;
const SEEN_OFF_MM = 1;
const TURN_OFF_DEG = 0.5;

const round2 = (value: number) => Math.round(value * 100) / 100;
const complete = (p: ToolPlacement) => p.image.length >= 2 && p.robot.length >= 2;

/** The placement being filled in: the last one while it misses marks, a new first one, or none. */
export function workingPlacement(tool: ToolCalibration): number | null {
  const n = tool.placements.length;
  if (n === 0) return 0;
  return complete(tool.placements[n - 1]) ? null : n - 1;
}

export function ToolCard({ cal, frame, pending, setPending, position, save }: Props) {
  const t = useT();
  const tool = cal.tool ?? DEFAULT_TOOL;
  const fit = cal.fit?.tool ?? null;
  const at = workingPlacement(tool);
  const working: ToolPlacement | null = at === null ? null : (tool.placements[at] ?? { image: [], robot: [], check: false });
  const nextImage = working && working.image.length < 2 ? `P${working.image.length + 1}` : null;
  const nextRobot = working && working.robot.length < 2 ? `P${working.robot.length + 3}` : null;

  const saveTool = (next: ToolCalibration, patch: Partial<Calibration> = {}) => save({ ...cal, ...patch, tool: next });
  const put = (index: number, placement: ToolPlacement, patch: Partial<Calibration> = {}) => {
    const placements = [...tool.placements];
    placements[index] = placement;
    saveTool({ ...tool, placements }, patch);
  };

  const addImage = () => {
    if (at === null || !working || !pending || !frame) return;
    // Marks live in pixels of the picture the calibration was first taken on.
    const k = cal.imageSize ? cal.imageSize[0] / frame.width : 1;
    put(at, { ...working, image: [...working.image, [pending[0] * k, pending[1] * k]] }, { imageSize: cal.imageSize ?? [frame.width, frame.height] });
    setPending(null);
  };
  const touch = () => {
    if (at === null || !working || !position) return;
    put(at, { ...working, robot: [...working.robot, [round2(position.x), round2(position.y)]] });
  };

  const gap = (i: 0 | 1 | 2, label: string) => (
    <span key={label} className="row small">
      <span className="mono">{label}</span>
      <CommitNumber
        value={tool.gapsMm[i]}
        min={1}
        max={2000}
        unit="mm"
        width="96px"
        label={`${t("vision.calib.tool.gaps")} ${label}`}
        onCommit={(v) => {
          if (v === null || !(v > 0)) return;
          const gapsMm: [number, number, number] = [...tool.gapsMm];
          gapsMm[i] = v;
          saveTool({ ...tool, gapsMm });
        }}
      />
    </span>
  );

  // Warnings for placements whose measures do not agree with the gaps typed.
  const warnings: string[] = [];
  fit?.placements.forEach((p, n) => {
    if (p.touchedMm !== null && Math.abs(p.touchedMm - tool.gapsMm[2]) > TOUCH_OFF_MM)
      warnings.push(t("vision.calib.tool.touchOff", { n: n + 1, mm: Math.abs(p.touchedMm - tool.gapsMm[2]).toFixed(2) }));
    if (p.seenMm !== null && Math.abs(p.seenMm - tool.gapsMm[0]) > SEEN_OFF_MM)
      warnings.push(t("vision.calib.tool.seenOff", { n: n + 1, mm: Math.abs(p.seenMm - tool.gapsMm[0]).toFixed(2) }));
    if (p.turnDeg !== null && Math.abs(p.turnDeg) > TURN_OFF_DEG)
      warnings.push(t("vision.calib.tool.turnOff", { n: n + 1, deg: Math.abs(p.turnDeg).toFixed(2) }));
  });
  const way = fit && (fit.direction[0] || fit.direction[1]) ? fit.direction : null;

  return (
    <div className="card vis-board">
      <p className="vis-note">{t("vision.calib.tool.intro")}</p>
      {!cal.board ? <p className="vis-note warn">{t("vision.calib.tool.needBoard")}</p> : null}
      <div className="row vis-wrap">
        <span className="label">{t("vision.calib.tool.gaps")}</span>
        {gap(0, "P1–P2")}
        {gap(1, "P2–P3")}
        {gap(2, "P3–P4")}
      </div>

      {tool.placements.length > 0 ? (
        <ul className="vis-list">
          {tool.placements.map((p, n) => {
            const measured = fit?.placements[n];
            const done = (k: number) => (k < 2 ? p.image.length > k : p.robot.length > k - 2);
            return (
              <li key={n} className="vis-tool">
                <div className="row">
                  <span className={p.check ? "vis-badge check" : "vis-badge"}>{n + 1}</span>
                  <span className="row small">
                    {[0, 1, 2, 3].map((k) => (
                      <span key={k} className={done(k) ? "chip ok" : "chip"}>
                        P{k + 1}
                      </span>
                    ))}
                  </span>
                  <label className="row small" title={t("vision.calib.check.hint")}>
                    <input type="checkbox" checked={p.check} onChange={(e) => put(n, { ...p, check: e.target.checked })} />
                    {t("vision.calib.check")}
                  </label>
                  <button
                    type="button"
                    className="btn icon ghost"
                    title={t("vision.calib.tool.delete", { n: n + 1 })}
                    aria-label={t("vision.calib.tool.delete", { n: n + 1 })}
                    onClick={() => saveTool({ ...tool, placements: tool.placements.filter((_, k) => k !== n) })}
                  >
                    <IconTrash size={15} aria-hidden />
                  </button>
                </div>
                {measured && (measured.touchedMm !== null || measured.seenMm !== null) ? (
                  <dl className="vis-facts">
                    {measured.touchedMm !== null ? (
                      <>
                        <dt>{t("vision.calib.tool.touched")}</dt>
                        <dd className="mono">{measured.touchedMm.toFixed(2)} mm</dd>
                      </>
                    ) : null}
                    {measured.seenMm !== null ? (
                      <>
                        <dt>{t("vision.calib.tool.seen")}</dt>
                        <dd className="mono">{measured.seenMm.toFixed(2)} mm</dd>
                      </>
                    ) : null}
                    {measured.turnDeg !== null ? (
                      <>
                        <dt>{t("vision.calib.tool.turn")}</dt>
                        <dd className="mono">{measured.turnDeg.toFixed(2)}°</dd>
                      </>
                    ) : null}
                    {measured.errorMm !== null ? (
                      <>
                        <dt>{t("vision.calib.tool.error")}</dt>
                        <dd className="mono">{measured.errorMm.toFixed(2)} mm</dd>
                      </>
                    ) : null}
                  </dl>
                ) : null}
              </li>
            );
          })}
        </ul>
      ) : null}

      {working && at !== null ? (
        <div className="vis-proposal">
          <strong>{t("vision.calib.tool.placement", { n: at + 1 })}</strong>
          {nextImage ? (
            <div className="row vis-wrap">
              <span className="small">{t("vision.calib.tool.nextImage", { mark: nextImage })}</span>
              <button type="button" className="btn primary sm" disabled={!pending || !frame || !cal.board} onClick={addImage}>
                {t("vision.calib.tool.addImage", { mark: nextImage })}
              </button>
            </div>
          ) : null}
          {nextRobot ? (
            <div className="row vis-wrap">
              <span className="small">{t("vision.calib.tool.nextRobot", { mark: nextRobot })}</span>
              <button type="button" className="btn primary sm" disabled={!position || !cal.board} onClick={touch}>
                {t("vision.calib.tool.touch", { mark: nextRobot })}
              </button>
            </div>
          ) : null}
        </div>
      ) : (
        <div className="row vis-wrap">
          <button
            type="button"
            className="btn sm"
            onClick={() => saveTool({ ...tool, placements: [...tool.placements, { image: [], robot: [], check: false }] })}
          >
            {t("vision.calib.tool.again")}
          </button>
        </div>
      )}
      {tool.placements.filter(complete).length > 0 && tool.placements.filter(complete).length < 3 ? (
        <p className="small muted">{t("vision.calib.tool.againHint")}</p>
      ) : null}

      {warnings.map((w) => (
        <p key={w} className="vis-note warn">
          {w}
        </p>
      ))}
      {way ? <p className="small mono">{t("vision.calib.tool.way", { deg: ((Math.atan2(way[1], way[0]) * 180) / Math.PI).toFixed(1) })}</p> : null}
    </div>
  );
}
