// The camera picture with what Vision knows drawn over it: found parts, the search area,
// calibration points. Everything drawn is in frame pixels; dragging gives a box and a click
// gives a point, both in frame pixels too. OWNER: ui-vision.
import { useRef, useState, type PointerEvent, type ReactNode } from "react";
import type { CalibrationPoint, FoundPart, TeachBox, VisionFrame, VisionPart, VisionRegion } from "../../api/types";
import { useT } from "../../i18n";
import { boxOf, isBox, isRound, outline, toFramePoint } from "./model";

/** A calibration mark drawn on the picture; numbered by its place unless it has a label. */
export type Marker = CalibrationPoint & { label?: string };

interface Props {
  frame: VisionFrame;
  /** Parts of the job, for the outline colours. */
  parts: readonly VisionPart[];
  /** Found parts to outline (frame pixels). Empty to hide them. */
  found: readonly FoundPart[];
  /** Search area in frame pixels. */
  region: VisionRegion | null;
  /** Calibration points in frame pixels (numbered unless they carry a label). */
  markers: readonly Marker[];
  /** A point clicked but not added yet. */
  pending: [number, number] | null;
  /** Chessboard corners found, frame pixels. */
  corners?: readonly [number, number][];
  /** What the pointer does: drag a box, click a point, or nothing. */
  mode: "box" | "point" | "none";
  onBox?: (box: TeachBox) => void;
  onPoint?: (point: [number, number]) => void;
  /** Size on screen, CSS pixels. */
  size: { width: number; height: number };
  /** Shown over the picture (a note while there is nothing to see yet). */
  children?: ReactNode;
}

export function Picture({ frame, parts, found, region, markers, pending, corners = [], mode, onBox, onPoint, size, children }: Props) {
  const t = useT();
  const svg = useRef<SVGSVGElement>(null);
  // Frame pixels per screen pixel, to draw text and marks at a steady size.
  const zoom = size.width > 0 ? frame.width / size.width : 1;
  const [drag, setDrag] = useState<{ from: [number, number]; to: [number, number] } | null>(null);

  const at = (e: PointerEvent): [number, number] =>
    toFramePoint(e.clientX, e.clientY, svg.current!.getBoundingClientRect(), frame);

  const down = (e: PointerEvent<SVGSVGElement>) => {
    if (mode === "none" || e.button !== 0) return;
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
    } else if (mode === "point") {
      onPoint?.([Math.round(to[0] * 10) / 10, Math.round(to[1] * 10) / 10]);
    }
  };

  const colorOf = (id: number) => parts.find((p) => p.id === id)?.color ?? "var(--accent)";
  const text = 11 * zoom;
  const draft = drag && mode === "box" ? boxOf(drag.from, drag.to) : null;

  return (
    <div className="vis-pic" style={{ width: size.width, height: size.height }} data-mode={mode}>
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

        {found.map((f, i) => {
          const color = f.unclear ? "var(--warning)" : colorOf(f.part);
          return (
            <g key={i} className={f.unclear ? "vis-found unclear" : "vis-found"} style={{ color }}>
              {isRound(f) ? <circle cx={f.u} cy={f.v} r={f.length / 2} /> : <polygon points={outline(f)} />}
              <circle className="vis-centre" cx={f.u} cy={f.v} r={2.2 * zoom} />
              <title>{f.unclear ? t(`vision.unclear.${f.unclear}`) : f.name}</title>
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

        {draft ? <rect className="vis-draft" x={draft.x} y={draft.y} width={draft.width} height={draft.height} /> : null}
      </svg>
      {children ? <div className="vis-pic-note">{children}</div> : null}
    </div>
  );
}
