// Orthographic views only. The parent owns motion, input and device lifetimes.
import type { ReactNode, SVGProps } from "react";
import type { Workspace } from "../../api/types";
import { formatCoord, formatPlain } from "../../components/format";
import { CellLayer } from "../../features/cellmap/CellLayer";
import type { CellView } from "../../features/cellmap/useCellMap";
import { PathLayer, type PathView } from "../../features/paths/PathLayer";
import { useT } from "../../i18n";
import type { TaughtPoint } from "../control/points";
import { inside, placeLabels, rings, sideBox, topBox, type Box } from "../../api/geometry";
import { viewOf, type Target, type View, type Xyz } from "./pointer";

/** Where the pointer is over a view, after snapping. */
export interface Hover {
  view: View;
  h: number;
  v: number;
  point: string | null;
}

/** What a view needs to take part in mouse control. */
export interface Pointer {
  on: boolean;
  /** Follow mode and the button is held: the ghost is where the robot is going now. */
  following: boolean;
  target: Target | null;
  hover: Hover | null;
  /** The target is outside the reach. */
  out: boolean;
  bind(view: View, box: Box): Partial<SVGProps<SVGSVGElement>> & { ref: (el: SVGSVGElement | null) => void };
}

interface ViewProps {
  ws: Workspace;
  pos: { x: number; y: number; z: number } | null;
  trusted: boolean;
  points: TaughtPoint[];
  pointer: Pointer;
  /** The open program's path and the lists of places; null when they are switched off. */
  path: PathView | null;
  /** The cell around the robot; null when it is switched off. Both views share its extent. */
  cell: CellView | null;
}

function Marks({ box, points, pick }: { box: Box; points: TaughtPoint[]; pick: (p: TaughtPoint) => [number, number] }) {
  const placed = placeLabels(points.map((p) => ({ name: p.name, at: box.at(...pick(p)) })));
  return (
    <g className="wsv-points">
      {points.map((p, i) => {
        const [cx, cy] = placed[i].at;
        const label = placed[i].label;
        return (
          <g key={p.name}>
            <title>{`${p.name}: X${formatCoord(p.point.x)} Y${formatCoord(p.point.y)} Z${formatCoord(p.point.z)}`}</title>
            <rect x={cx - 3} y={cy - 3} width={6} height={6} transform={`rotate(45 ${cx} ${cy})`} />
            {label ? (
              <text x={label.x} y={label.y} textAnchor={label.anchor}>
                {p.name}
              </text>
            ) : null}
          </g>
        );
      })}
    </g>
  );
}

function Tool({ box, h, v, out, trusted }: { box: Box; h: number; v: number; out: boolean; trusted: boolean }) {
  const [cx, cy] = box.at(h, v);
  return (
    <g className="wsv-tool" data-out={out} data-trusted={trusted}>
      <circle cx={cx} cy={cy} r={9} className="wsv-tool-halo" />
      <circle cx={cx} cy={cy} r={4.5} className="wsv-tool-dot" />
    </g>
  );
}

/** The target, the line to it from the tool, and the crosshair under the pointer. */
function Ghost({ view, box, pos, pointer }: { view: View; box: Box; pos: Xyz | null; pointer: Pointer }) {
  const { target, hover } = pointer;
  let ghost: ReactNode = null;
  if (target) {
    const [tx, ty] = box.at(...viewOf(view, target));
    ghost = (
      <g className="wsv-ghost" data-out={pointer.out} data-following={pointer.following}>
        {pos ? (
          <line
            x1={box.at(...viewOf(view, pos))[0]}
            y1={box.at(...viewOf(view, pos))[1]}
            x2={tx}
            y2={ty}
            className="wsv-ghost-path"
          />
        ) : null}
        <circle cx={tx} cy={ty} r={7} className="wsv-ghost-ring" />
        <line x1={tx - 11} y1={ty} x2={tx + 11} y2={ty} className="wsv-ghost-cross" />
        <line x1={tx} y1={ty - 11} x2={tx} y2={ty + 11} className="wsv-ghost-cross" />
      </g>
    );
  }
  let cursor: ReactNode = null;
  if (hover && hover.view === view) {
    const [hx, hy] = box.at(hover.h, hover.v);
    const label = `${hover.point ? `${hover.point} ` : ""}X${formatPlain(hover.h)} ${view === "top" ? "Y" : "Z"}${formatPlain(hover.v)}`;
    const right = hx < box.width - 110;
    cursor = (
      <g className="wsv-cursor" pointerEvents="none">
        <line x1={0} y1={hy} x2={box.width} y2={hy} />
        <line x1={hx} y1={0} x2={hx} y2={box.height} />
        <text x={right ? hx + 8 : hx - 8} y={hy > 20 ? hy - 6 : hy + 16} textAnchor={right ? "start" : "end"}>
          {label}
        </text>
      </g>
    );
  }
  return (
    <>
      {ghost}
      {cursor}
    </>
  );
}

export function TopView({ ws, size, pos, trusted, points, pointer, path, cell }: ViewProps & { size: number }) {
  const t = useT();
  const box = topBox(ws, size, cell?.extent);
  const [cx, cy] = box.at(0, 0);
  const out = pos ? !inside(ws, pos.x, pos.y, pos.z) : false;
  return (
    <figure className="wsv-view">
      <figcaption>{t("workspace.top")}</figcaption>
      <svg width={box.width} height={box.height} role="img" aria-label={t("workspace.top")} {...pointer.bind("top", box)}>
        <circle cx={cx} cy={cy} r={ws.radius * box.scale} className="wsv-reach" />
        {rings(ws).map((r) => (
          <circle key={r} cx={cx} cy={cy} r={r * box.scale} className="wsv-grid" />
        ))}
        <line x1={cx - ws.radius * box.scale} y1={cy} x2={cx + ws.radius * box.scale} y2={cy} className="wsv-axis" />
        <line x1={cx} y1={cy - ws.radius * box.scale} x2={cx} y2={cy + ws.radius * box.scale} className="wsv-axis" />
        <text x={cx + ws.radius * box.scale - 2} y={cy - 4} className="wsv-label" textAnchor="end">
          +X
        </text>
        <text x={cx + 4} y={cy - ws.radius * box.scale + 10} className="wsv-label">
          +Y
        </text>
        {cell ? <CellLayer box={box} view={cell} /> : null}
        {path ? <PathLayer box={box} view={path} pick={(p) => [p.x, p.y]} /> : null}
        <Marks box={box} points={points} pick={(p) => [p.point.x, p.point.y]} />
        {pos ? <Tool box={box} h={pos.x} v={pos.y} out={out} trusted={trusted} /> : null}
        <Ghost view="top" box={box} pos={pos} pointer={pointer} />
      </svg>
    </figure>
  );
}

export function SideView({ ws, width, pos, trusted, points, pointer, path, cell }: ViewProps & { width: number }) {
  const t = useT();
  const box = sideBox(ws, width, cell?.extent);
  const [x0, yTop] = box.at(-ws.radius, ws.zMax);
  const [x1, yBottom] = box.at(ws.radius, ws.zMin);
  const out = pos ? !inside(ws, pos.x, pos.y, pos.z) : false;
  return (
    <figure className="wsv-view">
      <figcaption>{t("workspace.side")}</figcaption>
      <svg width={box.width} height={box.height} role="img" aria-label={t("workspace.side")} {...pointer.bind("side", box)}>
        <rect x={x0} y={yTop} width={x1 - x0} height={yBottom - yTop} className="wsv-reach" />
        <line x1={(x0 + x1) / 2} y1={yTop} x2={(x0 + x1) / 2} y2={yBottom} className="wsv-axis" />
        <text x={x0 + 3} y={yTop + 11} className="wsv-label">
          Z{formatCoord(ws.zMax)}
        </text>
        <text x={x0 + 3} y={yBottom - 4} className="wsv-label">
          Z{formatCoord(ws.zMin)}
        </text>
        {path ? <PathLayer box={box} view={path} pick={(p) => [p.x, p.z]} /> : null}
        <Marks box={box} points={points} pick={(p) => [p.point.x, p.point.z]} />
        {pos ? <Tool box={box} h={pos.x} v={pos.z} out={out} trusted={trusted} /> : null}
        <Ghost view="side" box={box} pos={pos} pointer={pointer} />
      </svg>
    </figure>
  );
}
