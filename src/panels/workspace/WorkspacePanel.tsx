// Workspace view: where the robot's tool is, seen from above and from the side, inside the
// reach the app checks moves against, with the taught points. Follows the device selected in
// the control panel.
//
// With "Use the mouse" on, a click places a target (snapped to taught points, the centre or
// the jog step); the robot moves only when the operator confirms it (Go, Enter or a double
// click). The wheel changes the target's Z, never the robot's. Esc stays STOP.
// OWNER: ui-core.
import {
  IconArrowRight,
  IconCopy,
  IconMapPinPlus,
  IconPointer,
  IconRadar2,
  IconTextPlus,
  IconX,
} from "@tabler/icons-react";
import {
  useEffect,
  useMemo,
  useRef,
  useState,
  type MouseEvent as ReactMouseEvent,
  type ReactNode,
  type SVGProps,
} from "react";
import { api } from "../../api";
import type { DeviceInfo, Workspace } from "../../api/types";
import { formatCoord, formatPlain } from "../../components/format";
import { Menu, type MenuEntry } from "../../features/ui/Menu";
import { useT } from "../../i18n";
import { useApp, useDevices, useProfile } from "../../store/app";
import { programInsert } from "../../store/programInsert";
import { ui, useUi } from "../../store/ui";
import type { PanelProps } from "../../workspace/panels";
import { controlBlock, deviceBlock, motionBlock } from "../control/guard";
import { moveLine, nextPointName, taughtPoints, type TaughtPoint } from "../control/points";
import { useDeviceActions } from "../control/useDeviceActions";
import { effectiveWorkspace, inside, rings, sideBox, topBox, type Box } from "./geometry";
import {
  nudgeZ,
  reachable,
  snapPointer,
  targetFrom,
  targetLine,
  travel,
  viewOf,
  type Target,
  type View,
  type Xyz,
} from "./pointer";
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

/** Wheel travel (pixels) that counts as one notch. */
const WHEEL_NOTCH = 100;

/** Where the pointer is over a view, after snapping. */
interface Hover {
  view: View;
  h: number;
  v: number;
  point: string | null;
}

/** What a view needs to take part in mouse control. */
interface Pointer {
  on: boolean;
  target: Target | null;
  hover: Hover | null;
  /** The target is outside the reach. */
  out: boolean;
  bind(view: View, box: Box): Partial<SVGProps<SVGSVGElement>> & { ref: (el: SVGSVGElement | null) => void };
}

function RobotView({ device, robots }: { device: DeviceInfo; robots: DeviceInfo[] }) {
  const t = useT();
  const id = device.config.id;
  const profile = useProfile(device.config.profile);
  const vars = useApp((s) => s.vars);
  const cell = useApp((s) => s.cell);
  const settings = useApp((s) => s.settings);
  const points = useMemo(() => taughtPoints(vars), [vars]);
  const ws = effectiveWorkspace(profile?.workspace ?? null, device.config.options.workspace);
  const robot = device.state.robot;
  const connected = device.connection === "connected";
  const pos = connected ? (robot?.position ?? null) : null;
  const actions = useDeviceActions(id);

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

  // ── mouse control ──
  const [mouse, setMouse] = useState(false);
  const [target, setTarget] = useState<Target | null>(null);
  const [hover, setHover] = useState<Hover | null>(null);
  const [menu, setMenu] = useState<{ x: number; y: number } | null>(null);
  const [menuAnchor, setMenuAnchor] = useState<HTMLSpanElement | null>(null);

  const step = settings?.jog.step ?? 1;
  const feed = settings?.jog.feed ?? 50;
  const limit = settings?.safety.limitSpeed ? settings.safety.speedLimit : null;
  const block = motionBlock(
    controlBlock(deviceBlock(device, cell), robot?.stopped ?? false),
    robot?.homed ?? "unknown",
    settings?.safety.requireHome ?? true,
  );
  const out = target != null && ws != null && !reachable(ws, target);
  const goReason = block
    ? t(`control.block.${block}`)
    : !pos
      ? t("control.positionUnknown")
      : out
        ? t("workspace.target.out")
        : null;
  const going = actions.isPending("mouseGo");

  const go = (to: Target | null = target) => {
    if (!to || goReason || going) return;
    void actions
      .run("mouseGo", { type: "moveTo", target: { x: to.x, y: to.y, z: to.z }, relative: false, motion: { feed } })
      .then((ok) => {
        // Arrived: the ghost is done, unless another target was placed meanwhile.
        if (ok) setTarget((now) => (now === to ? null : now));
      });
  };

  const teach = async (to: Target) => {
    const name = nextPointName(vars);
    const value = { type: "point3" as const, value: { x: to.x, y: to.y, z: to.z } };
    try {
      await api.setVar(name, value, true);
      ui.toast("success", t("workspace.taught", { name }));
      setTarget({ ...to, point: name });
    } catch (e) {
      ui.toastError(e);
    }
  };

  const insert = async (to: Target) => {
    const line = to.point ? moveLine(to.point) : targetLine(to);
    if (programInsert.insertLine(line)) {
      ui.toast("success", t("workspace.inserted"), line);
      return;
    }
    try {
      await navigator.clipboard.writeText(line);
      ui.toast("info", t("control.points.copied"), line);
    } catch {
      ui.toast("warning", t("control.points.noProgram"), line);
    }
  };

  const copy = async (to: Target) => {
    const text = `X${formatPlain(to.x)} Y${formatPlain(to.y)} Z${formatPlain(to.z)}`;
    try {
      await navigator.clipboard.writeText(text);
      ui.toast("success", t("workspace.copied", { text }));
    } catch (e) {
      ui.toastError(e);
    }
  };

  // The wheel needs a listener that may cancel scrolling (React's is passive).
  // A notch of a mouse wheel is one step; a trackpad's many small deltas add up to one.
  const wheel = useRef<(e: WheelEvent) => void>(() => {});
  const wheelSum = useRef(0);
  wheel.current = (e: WheelEvent) => {
    if (!mouse || !target || e.deltaY === 0) return;
    e.preventDefault();
    const delta = e.deltaMode === 1 ? e.deltaY * 40 : e.deltaY;
    // Turning the other way starts afresh.
    if (Math.sign(delta) !== Math.sign(wheelSum.current)) wheelSum.current = 0;
    wheelSum.current += delta;
    const notches = Math.trunc(wheelSum.current / WHEEL_NOTCH);
    if (notches === 0) return;
    wheelSum.current -= notches * WHEEL_NOTCH;
    setTarget((now) => {
      let next = now;
      for (let i = 0; next && i < Math.abs(notches); i++) next = nudgeZ(next, -notches, step);
      return next;
    });
  };
  // One stable ref per view, so the listener is added once per drawing.
  const wheelRefs = useMemo(() => {
    const listener = (e: WheelEvent) => wheel.current(e);
    const make = () => {
      let el: SVGSVGElement | null = null;
      return (next: SVGSVGElement | null) => {
        if (next === el) return;
        el?.removeEventListener("wheel", listener);
        next?.addEventListener("wheel", listener, { passive: false });
        el = next;
      };
    };
    return { top: make(), side: make() };
  }, []);

  const pointerAt = (view: View, box: Box, e: ReactMouseEvent<SVGSVGElement>): Hover => {
    const r = e.currentTarget.getBoundingClientRect();
    const snapped = snapPointer(e.clientX - r.left, e.clientY - r.top, {
      view,
      box,
      points,
      step,
      lockAxis: e.shiftKey,
      free: e.altKey,
      from: pos ?? target,
    });
    return { view, ...snapped };
  };
  const place = (h: Hover): Target => {
    const base: Xyz = target ?? pos ?? { x: 0, y: 0, z: ws?.zMax ?? 0 };
    const next = targetFrom(h.view, h.h, h.v, base, h.point);
    // A snapped point brings its third coordinate too.
    const taught = h.point ? points.find((p) => p.name === h.point) : undefined;
    const placed = taught ? { ...taught.point, point: taught.name } : next;
    setTarget(placed);
    return placed;
  };

  const pointer: Pointer = {
    on: mouse,
    target: mouse ? target : null,
    hover: mouse ? hover : null,
    out,
    bind: (view, box) =>
      mouse
        ? {
            ref: wheelRefs[view],
            tabIndex: 0,
            className: "wsv-live",
            onMouseMove: (e) => setHover(pointerAt(view, box, e)),
            onMouseLeave: () => setHover(null),
            onClick: (e) => place(pointerAt(view, box, e)),
            onDoubleClick: (e) => go(place(pointerAt(view, box, e))),
            onContextMenu: (e) => {
              e.preventDefault();
              place(pointerAt(view, box, e));
              const host = root.current;
              const r = host?.getBoundingClientRect();
              setMenu({
                x: e.clientX - (r?.left ?? 0) + (host?.scrollLeft ?? 0),
                y: e.clientY - (r?.top ?? 0) + (host?.scrollTop ?? 0),
              });
            },
            onKeyDown: (e) => {
              if (e.key === "Enter") {
                e.preventDefault();
                go();
              } else if ((e.key === "Delete" || e.key === "Backspace") && target) {
                e.preventDefault();
                setTarget(null);
              }
            },
          }
        : { ref: wheelRefs[view] },
  };

  const trip = target ? travel(pos, target, feed, limit) : null;
  const menuItems: MenuEntry[] = target
    ? [
        {
          id: "go",
          label: t("workspace.menu.go"),
          icon: <IconArrowRight size={15} />,
          hint: "↵",
          disabled: goReason != null || going,
          title: goReason ?? undefined,
          onSelect: () => go(),
        },
        {
          id: "teach",
          label: target.point ? t("workspace.menu.isPoint", { name: target.point }) : t("workspace.menu.teach", { name: nextPointName(vars) }),
          icon: <IconMapPinPlus size={15} />,
          disabled: target.point != null,
          onSelect: () => void teach(target),
        },
        {
          id: "insert",
          label: t("workspace.menu.insert"),
          icon: <IconTextPlus size={15} />,
          title: target.point ? moveLine(target.point) : targetLine(target),
          onSelect: () => void insert(target),
        },
        { id: "copy", label: t("workspace.menu.copy"), icon: <IconCopy size={15} />, onSelect: () => void copy(target) },
        "separator",
        { id: "clear", label: t("workspace.menu.clear"), icon: <IconX size={15} />, hint: "Del", onSelect: () => setTarget(null) },
      ]
    : [];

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
        {ws ? (
          <button
            type="button"
            className={`btn sm wsv-mouse${mouse ? " is-on" : ""}`}
            aria-pressed={mouse}
            title={t("workspace.mouse.hint")}
            onClick={() => {
              setMouse((on) => !on);
              setTarget(null);
              setHover(null);
            }}
          >
            <IconPointer size={15} aria-hidden />
            {t("workspace.mouse")}
          </button>
        ) : null}
      </header>

      {mouse && ws ? (
        <div className="wsv-target" data-out={out} data-empty={target == null} role="status">
          {target ? (
            <>
              <span className="wsv-target-text selectable">
                <strong>
                  {t("workspace.target")} X{formatPlain(target.x)} Y{formatPlain(target.y)} Z{formatPlain(target.z)}
                </strong>
                <span>
                  {[
                    target.point ? t("workspace.target.at", { name: target.point }) : null,
                    trip ? t("workspace.target.travel", { mm: formatPlain(trip.mm, 1), s: formatPlain(trip.s, 1) }) : null,
                    goReason,
                  ]
                    .filter(Boolean)
                    .join(" · ")}
                </span>
              </span>
              <button
                type="button"
                className="btn primary sm"
                disabled={goReason != null || going}
                title={goReason ?? t("workspace.go.hint")}
                onClick={() => go()}
              >
                <IconArrowRight size={15} aria-hidden />
                {t("workspace.go")}
              </button>
              <button type="button" className="btn sm" onClick={() => setTarget(null)} title={t("workspace.clear.hint")}>
                {t("workspace.clear")}
              </button>
            </>
          ) : (
            <span className="wsv-target-text">{t("workspace.help")}</span>
          )}
        </div>
      ) : null}

      {ws ? (
        <>
          <TopView ws={ws} size={width} pos={pos} trusted={robot?.positionTrusted ?? false} points={points} pointer={pointer} />
          <SideView ws={ws} width={width} pos={pos} trusted={robot?.positionTrusted ?? false} points={points} pointer={pointer} />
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

      {menu ? <span ref={setMenuAnchor} className="wsv-menu-anchor" style={{ left: menu.x, top: menu.y }} /> : null}
      <Menu
        items={menuItems}
        open={menu != null && target != null}
        onClose={() => setMenu(null)}
        anchor={menuAnchor}
        label={t("workspace.menu.label")}
      />
    </div>
  );
}

interface ViewProps {
  ws: Workspace;
  pos: { x: number; y: number; z: number } | null;
  trusted: boolean;
  points: TaughtPoint[];
  pointer: Pointer;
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

/** The target, the line to it from the tool, and the crosshair under the pointer. */
function Ghost({ view, box, pos, pointer }: { view: View; box: Box; pos: Xyz | null; pointer: Pointer }) {
  const { target, hover } = pointer;
  let ghost: ReactNode = null;
  if (target) {
    const [tx, ty] = box.at(...viewOf(view, target));
    ghost = (
      <g className="wsv-ghost" data-out={pointer.out}>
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

function TopView({ ws, size, pos, trusted, points, pointer }: ViewProps & { size: number }) {
  const t = useT();
  const box = topBox(ws, size);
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
        <Marks box={box} points={points} pick={(p) => [p.point.x, p.point.y]} />
        {pos ? <Tool box={box} h={pos.x} v={pos.y} out={out} trusted={trusted} /> : null}
        <Ghost view="top" box={box} pos={pos} pointer={pointer} />
      </svg>
    </figure>
  );
}

function SideView({ ws, width, pos, trusted, points, pointer }: ViewProps & { width: number }) {
  const t = useT();
  const box = sideBox(ws, width);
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
        <Marks box={box} points={points} pick={(p) => [p.point.x, p.point.z]} />
        {pos ? <Tool box={box} h={pos.x} v={pos.z} out={out} trusted={trusted} /> : null}
        <Ghost view="side" box={box} pos={pos} pointer={pointer} />
      </svg>
    </figure>
  );
}
