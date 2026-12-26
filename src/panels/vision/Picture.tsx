// The camera picture with what Vision knows drawn over it: found parts, the search area,
// calibration points. Everything drawn is in frame pixels; dragging gives a box and a click
// gives a point, both in frame pixels too. OWNER: ui-vision.
import { useRef, useState, type PointerEvent, type ReactNode } from "react";
import type { CalibrationPoint, CheckResult, FoundPart, IgnoredObject, TeachBox, VisionFrame, VisionPart, VisionRegion } from "../../api/types";
import { useT } from "../../i18n";
import { boxOf, halfHeight, isBox, isRound, middleOf, outline, toFramePoint, type PictureBox } from "./model";

/** A calibration mark drawn on the picture; numbered by its place unless it has a label. */
export type Marker = CalibrationPoint & { label?: string };

interface Props {
  frame: VisionFrame;
  /** Parts of the job, for the outline colours. */
  parts: readonly VisionPart[];
  /** Found parts to outline (frame pixels). Empty to hide them. */
  found: readonly FoundPart[];
  /** Objects of the external detector no part takes: outlined greyed, with their type. */
  ignored?: readonly IgnoredObject[];
  /** Write how sure the detector is next to each part. */
  confidence?: boolean;
  /** Search area in frame pixels. */
  region: VisionRegion | null;
  /** Calibration points in frame pixels (numbered unless they carry a label). */
  markers: readonly Marker[];
  /** A point clicked but not added yet. */
  pending: [number, number] | null;
  /** Chessboard corners found, frame pixels. */
  corners?: readonly [number, number][];
  /** The outline of a part being taught by its shape, frame pixels. */
  outline?: readonly [number, number][];
  /** Areas of that sample left out of its outline, frame pixels. */
  leftOut?: readonly VisionRegion[];
  /** The box being dragged is an area to leave out. */
  leaving?: boolean;
  /** A box drawn and kept while something is asked about it (the line of text whose words are typed), frame pixels. */
  held?: VisionRegion | null;
  /** Where the sample being taught is picked, when not at its middle, frame pixels. */
  pick?: [number, number] | null;
  /** What the pointer does: drag a box, click a point, or nothing. */
  mode: "box" | "point" | "none";
  onBox?: (box: TeachBox) => void;
  onPoint?: (point: [number, number]) => void;
  /** A click that neither draws nor sets a point: on a found part, or beside them. */
  onPick?: (point: [number, number]) => void;
  /** The found part clicked, drawn bolder. */
  picked?: FoundPart | null;
  /** The number each found part has in the list just made, by its place in `found`. */
  numbers?: ReadonlyMap<number, number>;
  /** Size on screen, CSS pixels. */
  size: { width: number; height: number };
  /** Shown over the picture (a note while there is nothing to see yet). */
  children?: ReactNode;
}

export function Picture(props: Props) {
  const { frame, parts, found, ignored = [], confidence = false, region, markers, pending, corners = [], mode, onBox, onPoint, onPick, picked = null, numbers, size, children } = props;
  const { outline: edges = [], leftOut = [], leaving = false, pick = null, held = null } = props;
  const t = useT();
  const svg = useRef<SVGSVGElement>(null);
  // Frame pixels per screen pixel, to draw text and marks at a steady size.
  const zoom = size.width > 0 ? frame.width / size.width : 1;
  const [drag, setDrag] = useState<{ from: [number, number]; to: [number, number] } | null>(null);

  const at = (e: PointerEvent): [number, number] =>
    toFramePoint(e.clientX, e.clientY, svg.current!.getBoundingClientRect(), frame);

  const down = (e: PointerEvent<SVGSVGElement>) => {
    if (e.button !== 0) return;
    e.currentTarget.setPointerCapture(e.pointerId);
    const p = at(e);
    setDrag({ from: p, to: p });
  };
  const move = (e: PointerEvent<SVGSVGElement>) => {
    if (drag) setDrag({ from: drag.from, to: at(e) });
  };
  const up = (e: PointerEvent<SVGSVGElement>) => {
    if (!drag) return;
    const to = at(e);
    setDrag(null);
    if (mode === "box") {
      const box = boxOf(drag.from, to);
      if (isBox(box)) onBox?.(box);
      else onPick?.(to);
    } else if (mode === "none") {
      // A finger or a mouse that moved was no click.
      if (!isBox(boxOf(drag.from, to))) onPick?.(to);
    } else if (mode === "point") {
      onPoint?.([Math.round(to[0] * 10) / 10, Math.round(to[1] * 10) / 10]);
    }
  };

  const colorOf = (id: number) => parts.find((p) => p.id === id)?.color ?? "var(--accent)";
  const text = 11 * zoom;
  const shape = (b: PictureBox) => (isRound(b) ? <circle cx={b.u} cy={b.v} r={b.length / 2} /> : <polygon points={outline(b)} />);
  // Just above the part as it lies, and never off the picture.
  const labelY = (b: PictureBox) => Math.max(text, b.v - halfHeight(b) - 3 * zoom);
  const underY = (b: PictureBox) => Math.min(frame.height - 3 * zoom, b.v + halfHeight(b) + text);
  const draft = drag && mode === "box" ? boxOf(drag.from, drag.to) : null;
  // A cross where a part is picked off the middle of its box.
  const cross = ([u, v]: [number, number]) => `M${u - 6 * zoom} ${v}h${12 * zoom}M${u} ${v - 6 * zoom}v${12 * zoom}`;

  return (
    <div className="vis-pic" data-task="picture" style={{ width: size.width, height: size.height }} data-mode={mode}>
      {frame.jpeg ? <img src={`data:image/jpeg;base64,${frame.jpeg}`} alt="" draggable={false} /> : null}
      <svg
        ref={svg}
        viewBox={`0 0 ${frame.width} ${frame.height}`}
        preserveAspectRatio="none"
        onPointerDown={down}
        onPointerMove={move}
        onPointerUp={up}
        onPointerCancel={() => setDrag(null)}
      >
        {region ? (
          <>
            <path
              className="vis-shade"
              fillRule="evenodd"
              d={`M0 0H${frame.width}V${frame.height}H0Z M${region.x} ${region.y}h${region.width}v${region.height}h${-region.width}Z`}
            />
            <rect className="vis-region" x={region.x} y={region.y} width={region.width} height={region.height} />
          </>
        ) : null}

        {ignored.map((o, i) => (
          <g key={`i${i}`} className="vis-found ignored">
            {shape(o)}
            <text x={o.u - o.length / 2} y={labelY(o)} fontSize={text}>
              {`${o.type}${o.label ? ` ${o.label}` : ""} ${percent(o.confidence)}`}
            </text>
            <title>{t(`vision.ignored.${o.why}`)}</title>
          </g>
        ))}

        {found.map((f, i) => {
          const color = f.unclear ? "var(--warning)" : f.pass === false ? "#f87171" : colorOf(f.part);
          const number = numbers?.get(i);
          const [u, v] = middleOf(f);
          const box = { ...f, u, v };
          return (
            <g key={i} className={`vis-found${f.unclear ? " unclear" : ""}${f === picked ? " picked" : ""}`} style={{ color }}>
              {/* A printed line shows its own text: only a code's text is written by it. */}
              {f.corners ? <CodeMark corners={f.corners} text={f.code ? (f.text ?? "") : ""} size={text} /> : shape(box)}
              {f.corners && !f.code && f.text ? <title>{f.text}</title> : null}
              <circle className="vis-centre" cx={f.u} cy={f.v} r={2.2 * zoom} />
              {f.boxCentre ? <path className="vis-pick" d={cross([f.u, f.v])} /> : null}
              {confidence ? (
                <text x={u - f.length / 2} y={labelY(box)} fontSize={text}>
                  {percent(f.score)}
                </text>
              ) : null}
              {f.checks?.map((c) => <CheckMark key={c.check} result={c} zoom={zoom} />)}
              {/* Under the part's own top, so it cannot be read as its neighbour's. */}
              {f.pass != null ? (
                <Tag tone={f.pass ? "ok" : "bad"} u={u} v={v - halfHeight(box) + 0.7 * text} size={text} frame={frame}>
                  {t(f.pass ? "vision.checks.pass" : "vision.checks.fail")}
                </Tag>
              ) : null}
              {number !== undefined ? (
                <Tag tone="number" u={f.u} v={f.v + 1.3 * text} size={text} frame={frame}>
                  {`${number}`}
                </Tag>
              ) : null}
              {/* The kind it was sorted into, under it (its checks' verdict is above). */}
              {f.kind ? (
                <text className="vis-kind" x={u - f.length / 2} y={underY(box)} fontSize={text}>
                  {f.kind}
                </text>
              ) : null}
              <title>{f.unclear ? t(`vision.unclear.${f.unclear}`) : checkTitle(f)}</title>
            </g>
          );
        })}

        {corners.length ? (
          <g className="vis-corners">
            {corners.map(([u, v], i) => (
              <circle key={i} cx={u} cy={v} r={(i === 0 ? 5 : 3.5) * zoom} data-first={i === 0 || undefined} />
            ))}
          </g>
        ) : null}

        {markers.map((m, i) => (
          <g key={i} className={m.check ? "vis-marker check" : "vis-marker"}>
            <circle cx={m.image[0]} cy={m.image[1]} r={7 * zoom} />
            <path d={`M${m.image[0] - 11 * zoom} ${m.image[1]}h${22 * zoom}M${m.image[0]} ${m.image[1] - 11 * zoom}v${22 * zoom}`} />
            <text x={m.image[0] + 10 * zoom} y={m.image[1] - 9 * zoom} fontSize={text}>
              {m.label ?? i + 1}
            </text>
          </g>
        ))}
        {pending ? (
          <g className="vis-marker pending">
            <circle cx={pending[0]} cy={pending[1]} r={7 * zoom} />
            <path d={`M${pending[0] - 11 * zoom} ${pending[1]}h${22 * zoom}M${pending[0]} ${pending[1] - 11 * zoom}v${22 * zoom}`} />
          </g>
        ) : null}

        {held ? <rect className="vis-draft" x={held.x} y={held.y} width={held.width} height={held.height} /> : null}
        {leftOut.map((r, i) => (
          <rect key={`o${i}`} className="vis-left-out" x={r.x} y={r.y} width={r.width} height={r.height} />
        ))}
        {/* One path of dots: a few hundred points stay cheap to draw. */}
        {edges.length ? <path className="vis-outline" d={edges.map(([u, v]) => `M${u} ${v}h0`).join("")} /> : null}
        {pick ? (
          <g className="vis-pick taught">
            <circle cx={pick[0]} cy={pick[1]} r={4 * zoom} />
            <path d={cross(pick)} />
          </g>
        ) : null}

        {draft ? (
          <rect className={leaving ? "vis-draft vis-left-out" : "vis-draft"} x={draft.x} y={draft.y} width={draft.width} height={draft.height} />
        ) : null}
      </svg>
      {children ? <div className="vis-pic-note">{children}</div> : null}
    </div>
  );
}

/** A short word on a filled plate, its middle at `u`, `v`, kept inside the picture. */
function Tag(props: { tone: "ok" | "bad" | "number"; u: number; v: number; size: number; frame: { width: number; height: number }; children: string }) {
  const { tone, u, v, size, frame, children } = props;
  const [w, h] = [children.length * 0.62 * size + 0.9 * size, 1.45 * size];
  const inside = (at: number, half: number, all: number) => Math.min(Math.max(at, half), Math.max(half, all - half));
  const [x, y] = [inside(u, w / 2, frame.width), inside(v, h / 2, frame.height)];
  return (
    <g className={`vis-tag ${tone}`}>
      <rect x={x - w / 2} y={y - h / 2} width={w} height={h} rx={h / 4} />
      <text x={x} y={y + 0.35 * size} textAnchor="middle" fontSize={size}>
        {children}
      </text>
    </g>
  );
}

const percent = (share: number) => `${Math.round(share * 100)}%`;

/** A part's name with the checks it failed. */
function checkTitle(f: FoundPart): string {
  const failed = (f.checks ?? []).filter((c) => c.fail).map((c) => c.name);
  const name = f.kind ? `${f.name} · ${f.kind}` : f.name;
  return failed.length ? `${name}: ${failed.join(", ")}` : name;
}

/** What one check measured, drawn where it was measured: green when it passed, red when not. */
/** A code read: its outline, a bar along the side it reads from, and its text above it. */
function CodeMark({ corners, text, size }: { corners: [number, number][]; text: string; size: number }) {
  const [a, b] = corners;
  const shown = text.length > 28 ? `${text.slice(0, 27)}…` : text;
  const top = Math.min(...corners.map((c) => c[1]));
  const left = Math.min(...corners.map((c) => c[0]));
  return (
    <>
      <polygon points={corners.map((c) => c.join(",")).join(" ")} />
      <line className="vis-code-top" x1={a[0]} y1={a[1]} x2={b[0]} y2={b[1]} />
      {shown ? (
        <text className="vis-code-text" x={left} y={top - size * 0.4} fontSize={size * 1.05}>
          {shown}
        </text>
      ) : null}
    </>
  );
}

function CheckMark({ result, zoom }: { result: CheckResult; zoom: number }) {
  const points = result.points ?? [];
  const state = result.fail ? "bad" : "ok";
  return (
    <g className={`vis-check-result ${state}`}>
      {points.length === 2 ? (
        <>
          <line x1={points[0][0]} y1={points[0][1]} x2={points[1][0]} y2={points[1][1]} />
          {points.map(([x, y], i) => (
            <circle key={i} cx={x} cy={y} r={2 * zoom} />
          ))}
        </>
      ) : null}
      {points.length === 1 && result.radius ? <circle cx={points[0][0]} cy={points[0][1]} r={result.radius} /> : null}
      {points.length === 4 ? <polygon points={points.map(([x, y]) => `${x},${y}`).join(" ")} /> : null}
      {(result.spots ?? []).map(([x, y, r], i) => (
        <circle key={`s${i}`} className="spot" cx={x} cy={y} r={Math.max(r, 3 * zoom)} />
      ))}
    </g>
  );
}
