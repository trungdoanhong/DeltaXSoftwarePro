// The cell around the robot, drawn into the top view of the workspace: what the cameras
// see, the belt and its way, the pick window, the parts of the last picture and the part a
// program is going for. It only draws. OWNER: ui-cellmap.
import { useId } from "react";
import { formatPlain } from "../../components/format";
import { useT } from "../../i18n";
import type { Box } from "../../panels/workspace/geometry";
import { ageOf, type CellBelt, type CellPart, type Xy } from "./model";
import type { CellView } from "./useCellMap";
import "./cellmap.css";

/** A part with no size is drawn this big, and no part smaller: drawing units. */
const DOT = 3.5;
/** Arrows on a belt are this far apart: drawing units. */
const ARROW_GAP = 46;

const pointsOf = (box: Box, polygon: readonly Xy[]) => polygon.map((p) => box.at(p[0], p[1]).map((v) => v.toFixed(1)).join(",")).join(" ");

/** The box around a shape, in drawing units. */
function frameOf(box: Box, polygon: readonly Xy[]) {
  const at = polygon.map((p) => box.at(p[0], p[1]));
  const xs = at.map((p) => p[0]);
  const ys = at.map((p) => p[1]);
  return { left: Math.min(...xs), right: Math.max(...xs), top: Math.min(...ys), bottom: Math.max(...ys) };
}

/** A letter of a name is about this wide (10 px monospace): drawing units. */
const LETTER = 6.05;

/**
 * A name on a shape, kept inside the drawing where it fits. Where it goes is the shape's
 * business: names of different shapes must not meet.
 */
function Name({ box, x, y, children }: { box: Box; x: number; y: number; children: string }) {
  const left = Math.max(1, Math.min(x, box.width - children.length * LETTER - 1));
  return (
    <text x={left.toFixed(1)} y={y.toFixed(1)} className="wsv-label">
      {children}
    </text>
  );
}

function BeltShape({ box, belt, label }: { box: Box; belt: CellBelt; label: string }) {
  const [a, b, c, d] = belt.band.map((p) => box.at(p[0], p[1]));
  // The middle of the belt, from where the parts come to where they go.
  const from: [number, number] = [(a[0] + d[0]) / 2, (a[1] + d[1]) / 2];
  const to: [number, number] = [(b[0] + c[0]) / 2, (b[1] + c[1]) / 2];
  const length = Math.hypot(to[0] - from[0], to[1] - from[1]);
  const turn = (Math.atan2(to[1] - from[1], to[0] - from[0]) * 180) / Math.PI;
  const arrows: [number, number][] = [];
  for (let at = ARROW_GAP / 2; at < length; at += ARROW_GAP) {
    const k = at / length;
    arrows.push([from[0] + (to[0] - from[0]) * k, from[1] + (to[1] - from[1]) * k]);
  }
  // The belt's name sits inside the band, at its lower left: the camera's is above its frame.
  const frame = frameOf(box, belt.band);
  return (
    <g className="wsv-cell-belt">
      <polygon points={pointsOf(box, belt.band)} />
      {arrows.map(([x, y], n) => (
        <path key={n} d="M-4 -5L3 0L-4 5" transform={`translate(${x.toFixed(1)} ${y.toFixed(1)}) rotate(${turn.toFixed(1)})`} />
      ))}
      <Name box={box} x={frame.left + 4} y={Math.min(frame.bottom, box.height) - 4}>
        {label}
      </Name>
    </g>
  );
}

function PartShape({ box, part }: { box: Box; part: CellPart }) {
  const [x, y] = box.at(part.x, part.y);
  const style = part.color ? { stroke: part.color } : undefined;
  const long = Math.max(part.length, part.width) * box.scale;
  const short = Math.min(part.length, part.width) * box.scale;
  if (part.angle === null || long < 2 * DOT) {
    return <circle cx={x} cy={y} r={Math.max(DOT, long / 2)} style={style} className={part.old ? "is-old" : undefined} />;
  }
  // On screen Y grows downwards: a turn counter-clockwise on the table is a negative one here.
  return (
    <rect
      x={-long / 2}
      y={-Math.max(short, DOT) / 2}
      width={long}
      height={Math.max(short, DOT)}
      rx={1.5}
      transform={`translate(${x.toFixed(1)} ${y.toFixed(1)}) rotate(${(-part.angle).toFixed(1)})`}
      style={style}
      className={part.old ? "is-old" : undefined}
    />
  );
}

/** The cell in one view. Only the top view has one: nothing here knows a height. */
export function CellLayer({ box, view }: { box: Box; view: CellView }) {
  const t = useT();
  const clip = useId();
  return (
    <g className="wsv-cell" pointerEvents="none" clipPath={`url(#${clip})`}>
      <clipPath id={clip}>
        <rect x={0} y={0} width={box.width} height={box.height} />
      </clipPath>
      {view.belts.map((belt) => (
        <BeltShape
          key={belt.job}
          box={box}
          belt={belt}
          label={belt.speed === null ? t("cellmap.belt") : t("cellmap.belt.speed", { speed: formatPlain(belt.speed, 0) })}
        />
      ))}
      {view.trays.map((tray) => {
        const frame = frameOf(box, tray.outline);
        return (
          <g key={tray.name} className="wsv-cell-tray">
            <polygon points={pointsOf(box, tray.outline)} />
            <Name box={box} x={frame.left - 5} y={frame.top - 9}>
              {tray.name}
            </Name>
          </g>
        );
      })}
      {view.windows.map((area, n) => {
        const frame = frameOf(box, area);
        return (
          <g key={n} className="wsv-cell-window">
            <polygon points={pointsOf(box, area)} />
            <Name box={box} x={frame.left + 3} y={frame.top + 10}>
              {t("cellmap.window")}
            </Name>
          </g>
        );
      })}
      {view.cameras.map((camera) => {
        const frame = frameOf(box, camera.outline);
        return (
          <g key={camera.camera} className="wsv-cell-camera">
            <polygon points={pointsOf(box, camera.outline)} />
            {camera.regions.map((region, n) => (
              <polygon key={n} points={pointsOf(box, region)} className="wsv-cell-region" />
            ))}
            <Name box={box} x={frame.left} y={Math.max(frame.top - 4, 9)}>
              {t("cellmap.camera", { jobs: camera.jobs.join(", ") })}
            </Name>
          </g>
        );
      })}
      <g className="wsv-cell-parts">
        {view.parts.map((part) => (
          <PartShape key={part.key} box={box} part={part} />
        ))}
      </g>
      {view.targets.map((target) => {
        const [x, y] = box.at(target.x, target.y);
        return (
          <g key={target.item} className={`wsv-cell-target${target.missed ? " is-missed" : ""}`}>
            <circle cx={x} cy={y} r={9} />
            <path d={`M${x - 13} ${y}H${x - 5}M${x + 5} ${y}H${x + 13}M${x} ${y - 13}V${y - 5}M${x} ${y + 5}V${y + 13}`} />
            <text x={x + 12} y={y - 10} className="wsv-label">
              {target.item}
            </text>
          </g>
        );
      })}
    </g>
  );
}

/** What the drawing of the cell shows, in words, under the views. */
export function CellNote({ view }: { view: CellView }) {
  const t = useT();
  const lines: string[] = [];
  if (view.cameras.length > 0) lines.push(t(view.belts.length > 0 ? "cellmap.legend.belt" : "cellmap.legend"));
  for (const list of view.lists) {
    const age = list.capturedMs === null ? null : ageOf(view.now - list.capturedMs);
    if (list.moving) lines.push(t("cellmap.note.riding", { list: list.list, n: list.shown, count: list.count }));
    else if (age) lines.push(t("cellmap.note.seen", { list: list.list, n: list.count, when: t(age.unit === "s" ? "cellmap.age.s" : "cellmap.age.min", { n: age.n }) }));
    else lines.push(t("cellmap.note.list", { list: list.list, n: list.count }));
  }
  if (view.cameras.length > 0 && view.lists.length === 0) lines.push(t("cellmap.note.noList"));
  const going = view.targets.filter((target) => !target.missed);
  if (going.length > 0) lines.push(t(going.some((target) => target.moving) ? "cellmap.note.target.belt" : "cellmap.note.target"));
  if (view.targets.some((target) => target.missed)) lines.push(t("cellmap.note.missed"));
  if (view.uncalibrated.length > 0) lines.push(t("cellmap.note.uncalibrated", { jobs: view.uncalibrated.join(", ") }));
  if (view.cut) lines.push(t("cellmap.note.cut"));
  if (lines.length === 0) return null;
  return <p className="wsv-note wsv-cell-note">{lines.join(" ")}</p>;
}
