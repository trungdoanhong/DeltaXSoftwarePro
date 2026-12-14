// Workspace view: where the robot's tool is, seen from above and from the side, inside the
// reach the app checks moves against, with the taught points. Follows the device selected in
// the control panel.
//
// With "Use the mouse" on, a click places a target (snapped to taught points, the centre or
// the jog step); the robot moves only when the operator confirms it (Go, Enter or a double
// click). The wheel changes the target's Z, never the robot's. In Follow mode the robot
// goes after the pointer while the left button is held (the core plans a smooth path) and
// slows to a stop on release. Esc stays STOP. With 3D on, the robot model is drawn instead of
// the two views (display only, loaded on demand).
// OWNER: ui-core.
import {
  IconArrowRight,
  IconBox,
  IconCopy,
  IconHandMove,
  IconLayoutGrid,
  IconMapPinPlus,
  IconPointer,
  IconRadar2,
  IconRoute,
  IconSquarePlus,
  IconTextPlus,
  IconEraser,
  IconScribble,
  IconX,
} from "@tabler/icons-react";
import {
  lazy,
  Suspense,
  useEffect,
  useMemo,
  useRef,
  useState,
  type MouseEvent as ReactMouseEvent,
  type PointerEvent as ReactPointerEvent,
  type ReactNode,
  type SVGProps,
} from "react";
import { api } from "../../api";
import type { DeviceInfo, KeepOut, Workspace } from "../../api/types";
import { Segmented } from "../../components/Segmented";
import { formatCoord, formatPlain } from "../../components/format";
import { CellLayer, CellNote } from "../../features/cellmap/CellLayer";
import { cellUi, useCellStore } from "../../features/cellmap/cellStore";
import { useCellMap, type CellView } from "../../features/cellmap/useCellMap";
import { useTracked } from "../../features/cellmap/useTracked";
import { hitsUntil, playbackOf, sampleAt } from "../../features/dryview/model";
import { useDryView } from "../../features/dryview/store";
import { DryRunTimeline } from "../../features/dryview/Timeline";
import type { Cell3D, OtherRobot } from "../../features/robot3d/Robot3DView";
import { PathLayer, PathNote, usePathView, type PathView } from "../../features/paths/PathLayer";
import { modelUrl } from "../../features/robot3d/models";
import { robot3dUi, useRobot3dStore } from "../../features/robot3d/robot3dStore";
import { toolTipOf } from "../../api/armPose";
import { trailUi, useTcpTrail } from "../../features/robot3d/trailStore";
import { pathsUi, usePathsUi } from "../../features/paths/pathsUi";
import { Menu, type MenuEntry } from "../../features/ui/Menu";
import { useT } from "../../i18n";
import { useApp, useDevices, useProfile } from "../../store/app";
import { programInsert } from "../../store/programInsert";
import { ui, useUi } from "../../store/ui";
import type { PanelProps } from "../../workspace/panels";
import { fittedAxes } from "../control/axes";
import { controlBlock, deviceBlock, motionBlock } from "../control/guard";
import { moveLine, nextPointName, taughtPoints, type TaughtPoint } from "../control/points";
import { useDeviceActions } from "../control/useDeviceActions";
import { effectiveWorkspace, inside, placeLabels, rings, sideBox, topBox, type Box } from "./geometry";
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
import { useFollow } from "./useFollow";
import { addedBox, boxesSave, MAX_BOXES, movedBoxes, pointAllowed, pointWrite } from "./cellEdits";
import "./WorkspacePanel.css";

const Robot3DView = lazy(() => import("../../features/robot3d/Robot3DView"));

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

type Mode = "place" | "follow";

/** What a view needs to take part in mouse control. */
interface Pointer {
  on: boolean;
  /** Follow mode and the button is held: the ghost is where the robot is going now. */
  following: boolean;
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
  // A point taught on an arm moves with its tool turn.
  const pointLine = (name: string) => moveLine(name, points.find((p) => p.name === name)?.point);
  const ws = effectiveWorkspace(profile?.workspace ?? null, device.config.options.workspace);
  const robot = device.state.robot;
  const connected = device.connection === "connected";
  const pos = connected ? (robot?.position ?? null) : null;
  const actions = useDeviceActions(id);
  const toolFrameJog = useUi((s) => s.toolFrameJog[id] === true);
  const showPath = usePathsUi((s) => s.show);
  const pathView = usePathView(showPath && ws != null);
  const has3d = modelUrl(device.config.profile) != null;
  const show3d = useRobot3dStore((s) => s.show) && has3d;
  // The trail of the tool's tip, from where the robot reports it. On an arm with a tool the
  // position is the tip's and the arm turns about it: the trail fills in how the tip swings.
  const options = device.config.options;
  const armTip = (profile?.joints?.length ?? 0) === 6 ? toolTipOf(options.toolLength, options.toolOffset) : null;
  const trail = useTcpTrail(id, robot?.positionTrusted ? pos : null, armTip);
  const showCell = useCellStore((s) => s.show);
  const cellView = useCellMap(id, ws, showCell);

  // ── a dry run played back on this robot (the 3D robot follows it instead of the real one) ──
  const dryShown = useDryView((s) => s.shown);
  const dryAt = useDryView((s) => s.at);
  const playback = useMemo(() => (dryShown && show3d ? playbackOf(dryShown.report, id) : null), [dryShown, show3d, id]);
  const sample = playback ? sampleAt(playback, dryAt) : null;
  // The collisions so far change a few times in a run, not every frame: keep the same list
  // until one more has happened, so the view does not redraw its markers at every step.
  const hitsNow = playback ? hitsUntil(playback, dryAt) : [];
  const hitsKey = hitsNow.map((h) => `${h.with}:${h.name ?? ""}:${h.at.tMs ?? 0}`).join("|");
  const hitsRef = useRef({ key: "", hits: hitsNow });
  if (hitsRef.current.key !== hitsKey) hitsRef.current = { key: hitsKey, hits: hitsNow };
  const hitsKept = hitsRef.current.hits;
  const played = useMemo(() => (playback ? { path: playback.points, hits: hitsKept } : null), [playback, hitsKept]);
  const dryScene = dryShown?.scene?.weld && dryShown.device !== id ? null : dryShown?.scene ?? null;
  const load = useMemo(() => (playback && dryScene ? { scene: dryScene, path: playback.points } : null), [playback, dryScene]);

  // ── the cell in 3D, and moving points and boxes there ──
  const [editing, setEditing] = useState(false);
  const [revision, setRevision] = useState(0);
  const tableZ = device.config.options.tableZ ?? null;
  const boxes = device.config.options.keepOut;
  // The machines of the cell: what rides the belts, the conveyors' names, a cabinet for every
  // PLC or I/O module of the project.
  const tracked = useTracked(id, show3d && showCell);
  const allDevices = useApp((s) => s.devices);
  const conveyorNames = useMemo(() => {
    const names: Record<string, string> = {};
    for (const [job, device] of Object.entries(cellView?.conveyors ?? {})) names[job] = allDevices[device]?.config.name ?? device;
    return names;
  }, [cellView?.conveyors, allDevices]);
  const cabinetNames = Object.values(allDevices)
    .filter((d) => d.config.kind === "io")
    .map((d) => d.config.name)
    .join("\n");
  const cell3d = useMemo<Cell3D | null>(
    () =>
      show3d && (showCell || editing || playback)
        ? {
            tableZ,
            boxes: boxes ?? [],
            belts: showCell ? (cellView?.belts ?? []) : [],
            cameras: showCell ? (cellView?.cameras ?? []) : [],
            colours: cellView?.colours,
            conveyors: conveyorNames,
            cabinets: showCell && cabinetNames ? cabinetNames.split("\n") : [],
          }
        : null,
    [show3d, showCell, editing, playback, tableZ, boxes, cellView?.belts, cellView?.cameras, cellView?.colours, conveyorNames, cabinetNames],
  );
  // The other robots of the cell, where a camera both are calibrated with says they stand. The
  // tables' heights, when both are set, say how much higher one stands than the other.
  const profiles = useApp((s) => s.profiles);
  const placements = showCell ? cellView?.placements : undefined;
  const others = useMemo<OtherRobot[]>(() => {
    if (!show3d || !placements) return [];
    return robots.flatMap((other) => {
      const place = placements[other.config.id];
      if (!place || other.config.id === id) return [];
      const otherProfile = profiles.find((p) => p.id === other.config.profile);
      const otherTable = other.config.options.tableZ;
      const z = tableZ != null && otherTable != null ? tableZ - otherTable : 0;
      return [
        {
          id: other.config.id,
          name: other.config.name,
          profile: other.config.profile,
          geometry: otherProfile?.geometry ?? null,
          axes: otherProfile ? fittedAxes(otherProfile, other.config.options) : [],
          pos: other.connection === "connected" ? (other.state.robot?.position ?? null) : null,
          toolOn: other.state.robot?.endEffector?.on === true,
          effector: other.config.options.endEffector ?? null,
          toolLength: other.config.options.toolLength ?? null,
          place: { ...place, z },
        },
      ];
    });
  }, [show3d, placements, robots, id, profiles, tableZ]);
  const fromTo = (x: number, y: number, was: [number, number]) => ({
    x: formatPlain(x, 1),
    y: formatPlain(y, 1),
    fromX: formatPlain(was[0], 1),
    fromY: formatPlain(was[1], 1),
  });
  const movePoint = (name: string, xy: [number, number]) => {
    const write = pointWrite(vars, name, xy);
    const was = points.find((p) => p.name.toLowerCase() === name.toLowerCase());
    if (!write || !was) return;
    api
      .setVar(write.name, write.value, write.persistent)
      .then(() => ui.toast("success", t("workspace.edit.pointMoved", { name: write.name, ...fromTo(xy[0], xy[1], [was.point.x, was.point.y]) })))
      .catch((e: unknown) => {
        ui.toastError(e);
        setRevision((n) => n + 1);
      });
  };
  const saveBoxes = (next: KeepOut[], done: () => void) => {
    api
      .updateDevice(boxesSave(device, next))
      .then(done)
      .catch((e: unknown) => {
        ui.toastError(e);
        setRevision((n) => n + 1);
      });
  };
  const moveBox = (index: number, xy: [number, number], start: [number, number]) => {
    const list = boxes ?? [];
    const box = list[index];
    if (!box) return;
    saveBoxes(movedBoxes(list, index, xy, start), () =>
      ui.toast("success", t("workspace.edit.boxMoved", { name: box.name, ...fromTo(xy[0], xy[1], start) })),
    );
  };
  const addBox = () => {
    const list = boxes ?? [];
    const next = addedBox(list, t("control.cell.boxN", { n: list.length + 1 }), [0, 0], tableZ, ws?.zMin ?? 0);
    if (next.length > list.length) saveBoxes(next, () => undefined);
  };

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
  const [mode, setMode] = useState<Mode>("place");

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

  // ── follow ──
  const follow = useFollow(id, feed);
  const followReason = block ? t(`control.block.${block}`) : !pos ? t("control.positionUnknown") : null;
  /** The view being dragged and where the robot was when the button went down. */
  const drag = useRef<{ view: View; base: Xyz } | null>(null);
  const followTo = useRef<Target | null>(null);
  const aim = (to: Target) => {
    followTo.current = to;
    setTarget(to);
    follow.move({ x: to.x, y: to.y, z: to.z });
  };
  const release = () => {
    if (!drag.current) return;
    drag.current = null;
    followTo.current = null;
    follow.stop();
    setTarget(null);
  };
  const following = drag.current != null && follow.state !== "idle";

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
    const line = to.point ? pointLine(to.point) : targetLine(to);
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
    const dragging = drag.current;
    if (mode === "follow" && dragging && followTo.current && e.deltaY !== 0) {
      // Dragging over the top view: the wheel moves the robot's Z along.
      e.preventDefault();
      if (dragging.view !== "top") return;
      const delta = e.deltaMode === 1 ? e.deltaY * 40 : e.deltaY;
      if (Math.sign(delta) !== Math.sign(wheelSum.current)) wheelSum.current = 0;
      wheelSum.current += delta;
      const notches = Math.trunc(wheelSum.current / WHEEL_NOTCH);
      if (notches === 0) return;
      wheelSum.current -= notches * WHEEL_NOTCH;
      let next = followTo.current;
      for (let i = 0; i < Math.abs(notches); i++) next = nudgeZ(next, -notches, step);
      dragging.base = { ...dragging.base, z: next.z };
      aim(next);
      return;
    }
    if (mode !== "place" || !mouse || !target || e.deltaY === 0) return;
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
    const dragging = drag.current;
    const snapped = snapPointer(e.clientX - r.left, e.clientY - r.top, {
      view,
      box,
      points,
      // Following: a 0.1 mm grid, so the robot moves as finely as the pointer.
      step: mode === "follow" ? 0.1 : step,
      lockAxis: e.shiftKey,
      free: e.altKey,
      from: dragging?.base ?? pos ?? target,
    });
    return { view, ...snapped };
  };
  /** Where a follow goes for a pointer over `view`: the view's two axes, the third as at the press. */
  const followAt = (h: Hover, base: Xyz): Target => {
    const taught = h.point ? points.find((p) => p.name === h.point) : undefined;
    // Dragged onto a taught point: its view coordinates, the third axis stays.
    const next = targetFrom(h.view, h.h, h.v, base, h.point);
    return taught ? { ...next, point: taught.name } : next;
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

  const followBind = (view: View, box: Box) => ({
    ref: wheelRefs[view],
    tabIndex: 0,
    className: `wsv-live wsv-follow${following ? " is-following" : ""}`,
    "aria-disabled": followReason != null,
    onPointerDown: (e: ReactPointerEvent<SVGSVGElement>) => {
      if (e.button !== 0) return;
      e.preventDefault();
      e.currentTarget.focus();
      if (followReason || !pos) {
        ui.toast("warning", followReason ?? t("control.positionUnknown"));
        return;
      }
      e.currentTarget.setPointerCapture(e.pointerId);
      const base: Xyz = { x: pos.x, y: pos.y, z: pos.z };
      drag.current = { view, base };
      wheelSum.current = 0;
      const to = followAt(pointerAt(view, box, e), base);
      followTo.current = to;
      setTarget(to);
      follow.start({ x: to.x, y: to.y, z: to.z });
    },
    onPointerMove: (e: ReactPointerEvent<SVGSVGElement>) => {
      const h = pointerAt(view, box, e);
      setHover(h);
      const dragging = drag.current;
      if (dragging && dragging.view === view) aim(followAt(h, dragging.base));
    },
    onPointerUp: release,
    onPointerCancel: release,
    onLostPointerCapture: release,
    onMouseLeave: () => setHover(null),
    onContextMenu: (e: ReactMouseEvent<SVGSVGElement>) => e.preventDefault(),
  });

  const pointer: Pointer = {
    on: mouse,
    following,
    target: mouse ? target : null,
    hover: mouse ? hover : null,
    out,
    bind: (view, box) =>
      mouse && mode === "follow"
        ? followBind(view, box)
        : mouse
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
          title: target.point ? pointLine(target.point) : targetLine(target),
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
        {has3d ? (
          <button
            type="button"
            className={`btn sm wsv-mouse${show3d ? " is-on" : ""}`}
            aria-pressed={show3d}
            title={t("robot3d.toggle.hint")}
            onClick={() => {
              release();
              setMouse(false);
              setTarget(null);
              setHover(null);
              robot3dUi.setShow(!show3d);
            }}
          >
            <IconBox size={15} aria-hidden />
            {t("robot3d.toggle")}
          </button>
        ) : null}
        {show3d ? (
          <button
            type="button"
            className={`btn sm wsv-mouse${trail ? " is-on" : ""}`}
            aria-pressed={trail != null}
            title={t("workspace.trail.hint")}
            onClick={() => trailUi.setOn(trail == null)}
          >
            <IconScribble size={15} aria-hidden />
            {t("workspace.trail")}
          </button>
        ) : null}
        {show3d && trail ? (
          <button
            type="button"
            className="btn ghost icon sm"
            title={t("workspace.trail.clear")}
            aria-label={t("workspace.trail.clear")}
            disabled={trail.points.length < 2}
            onClick={() => trailUi.clear(id)}
          >
            <IconEraser size={15} aria-hidden />
          </button>
        ) : null}
        {ws && !show3d ? (
          <button
            type="button"
            className={`btn sm wsv-mouse${showPath ? " is-on" : ""}`}
            aria-pressed={showPath}
            title={t("paths.view.toggle.hint")}
            onClick={() => pathsUi.setShow(!showPath)}
          >
            <IconRoute size={15} aria-hidden />
            {t("paths.view.toggle")}
          </button>
        ) : null}
        {ws ? (
          <button
            type="button"
            className={`btn sm wsv-mouse${showCell ? " is-on" : ""}`}
            aria-pressed={showCell}
            title={t("cellmap.toggle.hint")}
            onClick={() => cellUi.setShow(!showCell)}
          >
            <IconLayoutGrid size={15} aria-hidden />
            {t("cellmap.toggle")}
          </button>
        ) : null}
        {show3d ? (
          <button
            type="button"
            className={`btn sm wsv-mouse${editing ? " is-on" : ""}`}
            aria-pressed={editing}
            title={t("workspace.edit.hint")}
            onClick={() => setEditing((on) => !on)}
          >
            <IconHandMove size={15} aria-hidden />
            {t("workspace.edit")}
          </button>
        ) : null}
        {show3d && editing ? (
          <button
            type="button"
            className="btn sm wsv-mouse"
            disabled={(boxes?.length ?? 0) >= MAX_BOXES}
            title={t("workspace.edit.addBox.hint")}
            onClick={addBox}
          >
            <IconSquarePlus size={15} aria-hidden />
            {t("workspace.edit.addBox")}
          </button>
        ) : null}
        {ws && !show3d ? (
          <button
            type="button"
            className={`btn sm wsv-mouse${mouse ? " is-on" : ""}`}
            aria-pressed={mouse}
            title={t("workspace.mouse.hint")}
            onClick={() => {
              release();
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

      {mouse && ws && !show3d ? (
        <Segmented
          label={t("workspace.mode.label")}
          value={mode}
          onChange={(next) => {
            release();
            setTarget(null);
            setMode(next);
          }}
          options={[
            { value: "place", label: t("workspace.mode.place"), title: t("workspace.mode.place.hint") },
            { value: "follow", label: t("workspace.mode.follow"), title: t("workspace.mode.follow.hint") },
          ]}
        />
      ) : null}

      {mouse && ws && !show3d && mode === "follow" ? (
        <div className="wsv-target" data-mode="follow" data-on={following} data-empty={!following} role="status">
          {following && target ? (
            <span className="wsv-target-text selectable">
              <strong>
                {t("workspace.follow.on")} X{formatPlain(target.x, 1)} Y{formatPlain(target.y, 1)} Z{formatPlain(target.z, 1)}
              </strong>
              <span>{t("workspace.follow.speed", { feed: formatPlain(limit != null ? Math.min(feed, limit) : feed) })}</span>
            </span>
          ) : (
            <span className="wsv-target-text">
              {followReason ?? t("workspace.follow.help", { feed: formatPlain(limit != null ? Math.min(feed, limit) : feed) })}
            </span>
          )}
        </div>
      ) : null}

      {mouse && ws && !show3d && mode === "place" ? (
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

      {show3d ? (
        <Suspense fallback={<p className="wsv-note">{t("robot3d.loading")}</p>}>
          <Robot3DView
            profile={device.config.profile}
            profileName={profile?.name ?? device.config.profile}
            geometry={profile?.geometry ?? null}
            pos={sample ? { x: sample.x, y: sample.y, z: sample.z, w: sample.w } : pos}
            joints={sample ? sample.joints : connected ? (robot?.joints ?? null) : null}
            moving={sample || !connected ? undefined : robot?.moving}
            ws={ws}
            points={points}
            axes={profile ? fittedAxes(profile, device.config.options) : []}
            cell={cell3d}
            playback={played}
            load={load}
            loadAt={dryAt}
            editing={editing}
            onMovePoint={movePoint}
            onMoveBox={moveBox}
            allowPoint={(p) => pointAllowed(ws, p)}
            revision={revision}
            below={<DryRunTimeline device={id} />}
            others={others}
            tracked={tracked}
            toolOn={robot?.endEffector?.on === true}
            effector={device.config.options.endEffector ?? null}
            toolLength={device.config.options.toolLength ?? null}
            toolOffset={device.config.options.toolOffset ?? null}
            tcpAxes={toolFrameJog ? "tool" : "robot"}
            trail={trail}
            names={[device.config.id, device.config.name]}
          />
        </Suspense>
      ) : null}
      {ws && !show3d ? (
        <>
          <TopView ws={ws} size={width} pos={pos} trusted={robot?.positionTrusted ?? false} points={points} pointer={pointer} path={showPath ? pathView : null} cell={cellView} />
          <SideView ws={ws} width={width} pos={pos} trusted={robot?.positionTrusted ?? false} points={points} pointer={pointer} path={showPath ? pathView : null} cell={cellView} />
          {cellView ? <CellNote view={cellView} /> : null}
          {showPath ? <PathNote view={pathView} /> : null}
          <p className="wsv-note">
            {t("workspace.note", {
              radius: formatPlain(ws.radius),
              zMin: formatPlain(ws.zMin),
              zMax: formatPlain(ws.zMax),
            })}
          </p>
        </>
      ) : ws ? (
        <p className="wsv-note">
          {t("workspace.note", { radius: formatPlain(ws.radius), zMin: formatPlain(ws.zMin), zMax: formatPlain(ws.zMax) })}
        </p>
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

function TopView({ ws, size, pos, trusted, points, pointer, path, cell }: ViewProps & { size: number }) {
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

function SideView({ ws, width, pos, trusted, points, pointer, path, cell }: ViewProps & { width: number }) {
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
