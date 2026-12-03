// Workspace view: where the robot's tool is, seen from above and from the side, inside the
// reach the app checks moves against, with the taught points. Read-only: it never moves the
// robot. Follows the device selected in the control panel. OWNER: ui-core.
import { IconRadar2 } from "@tabler/icons-react";
import { useEffect, useMemo, useRef, useState } from "react";
import type { DeviceInfo, Workspace } from "../../api/types";
import { formatCoord, formatPlain } from "../../components/format";
import { useT } from "../../i18n";
import { useApp, useDevices, useProfile } from "../../store/app";
import { ui, useUi } from "../../store/ui";
import type { PanelProps } from "../../workspace/panels";
import { taughtPoints, type TaughtPoint } from "../control/points";
import { effectiveWorkspace, inside, rings, sideBox, topBox, type Box } from "./geometry";
import "./WorkspacePanel.css";

export function WorkspacePanel(_props: PanelProps) {
  const t = useT();
  const activeId = useUi((s) => s.activeDevice);
  const devices = useDevices();
  const robots = devices.filter((d) => d.config.kind === "robot");
  const device = robots.find((d) => d.config.id === activeId) ?? robots[0];

  if (!device) {
    return (
      <div className="wsv wsv-empty">
        <IconRadar2 size={28} stroke={1.4} aria-hidden />
        <p>{t("workspace.noRobot")}</p>
      </div>
    );
  }
  return <RobotView key={device.config.id} device={device} robots={robots} />;
}

function RobotView({ device, robots }: { device: DeviceInfo; robots: DeviceInfo[] }) {
  const t = useT();
  const profile = useProfile(device.config.profile);
  const vars = useApp((s) => s.vars);
  const points = useMemo(() => taughtPoints(vars), [vars]);
  const ws = effectiveWorkspace(profile?.workspace ?? null, device.config.options.workspace);
  const robot = device.state.robot;
  const connected = device.connection === "connected";
  const pos = connected ? (robot?.position ?? null) : null;

  // Draw as wide as the panel, within reason.
  const root = useRef<HTMLDivElement>(null);
  const [width, setWidth] = useState(260);
  useEffect(() => {
    const el = root.current;
    if (!el) return;
    const observer = new ResizeObserver(([entry]) => {
      setWidth(Math.max(160, Math.min(420, Math.floor(entry.contentRect.width) - 24)));
    });
    observer.observe(el);
    return () => observer.disconnect();
  }, []);

  return (
    <div className="wsv" ref={root}>
      <header className="wsv-head">
        {robots.length > 1 ? (
          <select
            className="select"
            aria-label={t("control.device")}
            value={device.config.id}
            onChange={(e) => ui.setActiveDevice(e.target.value)}
          >
            {robots.map((d) => (
              <option key={d.config.id} value={d.config.id}>
                {d.config.name}
              </option>
            ))}
          </select>
        ) : (
          <span className="wsv-name">{device.config.name}</span>
        )}
        <span className="wsv-pos selectable">
          {pos ? `X${formatCoord(pos.x)} Y${formatCoord(pos.y)} Z${formatCoord(pos.z)}` : t("control.positionUnknown")}
        </span>
      </header>

      {ws ? (
        <>
          <TopView ws={ws} size={width} pos={pos} trusted={robot?.positionTrusted ?? false} points={points} />
          <SideView ws={ws} width={width} pos={pos} trusted={robot?.positionTrusted ?? false} points={points} />
          <p className="wsv-note">
            {t("workspace.note", {
              radius: formatPlain(ws.radius),
              zMin: formatPlain(ws.zMin),
              zMax: formatPlain(ws.zMax),
            })}
          </p>
        </>
      ) : (
        <p className="wsv-note">{t("workspace.noLimits")}</p>
      )}
    </div>
  );
}

interface ViewProps {
  ws: Workspace;
  pos: { x: number; y: number; z: number } | null;
  trusted: boolean;
  points: TaughtPoint[];
}

function Marks({ box, points, pick }: { box: Box; points: TaughtPoint[]; pick: (p: TaughtPoint) => [number, number] }) {
  return (
    <g className="wsv-points">
      {points.map((p) => {
        const [h, v] = pick(p);
        const [cx, cy] = box.at(h, v);
        return (
          <g key={p.name}>
            <title>{`${p.name}: X${formatCoord(p.point.x)} Y${formatCoord(p.point.y)} Z${formatCoord(p.point.z)}`}</title>
            <rect x={cx - 3} y={cy - 3} width={6} height={6} transform={`rotate(45 ${cx} ${cy})`} />
            <text x={cx + 6} y={cy - 5}>
              {p.name}
            </text>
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

function TopView({ ws, size, pos, trusted, points }: ViewProps & { size: number }) {
  const t = useT();
  const box = topBox(ws, size);
  const [cx, cy] = box.at(0, 0);
  const out = pos ? !inside(ws, pos.x, pos.y, pos.z) : false;
  return (
    <figure className="wsv-view">
      <figcaption>{t("workspace.top")}</figcaption>
      <svg width={box.width} height={box.height} role="img" aria-label={t("workspace.top")}>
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
        <Marks box={box} points={points} pick={(p) => [p.point.x, p.point.y]} />
        {pos ? <Tool box={box} h={pos.x} v={pos.y} out={out} trusted={trusted} /> : null}
      </svg>
    </figure>
  );
}

function SideView({ ws, width, pos, trusted, points }: ViewProps & { width: number }) {
  const t = useT();
  const box = sideBox(ws, width);
  const [x0, yTop] = box.at(-ws.radius, ws.zMax);
  const [x1, yBottom] = box.at(ws.radius, ws.zMin);
  const out = pos ? !inside(ws, pos.x, pos.y, pos.z) : false;
  return (
    <figure className="wsv-view">
      <figcaption>{t("workspace.side")}</figcaption>
      <svg width={box.width} height={box.height} role="img" aria-label={t("workspace.side")}>
        <rect x={x0} y={yTop} width={x1 - x0} height={yBottom - yTop} className="wsv-reach" />
        <line x1={(x0 + x1) / 2} y1={yTop} x2={(x0 + x1) / 2} y2={yBottom} className="wsv-axis" />
        <text x={x0 + 3} y={yTop + 11} className="wsv-label">
          Z{formatCoord(ws.zMax)}
        </text>
        <text x={x0 + 3} y={yBottom - 4} className="wsv-label">
          Z{formatCoord(ws.zMin)}
        </text>
        <Marks box={box} points={points} pick={(p) => [p.point.x, p.point.z]} />
        {pos ? <Tool box={box} h={pos.x} v={pos.z} out={out} trusted={trusted} /> : null}
      </svg>
    </figure>
  );
}
